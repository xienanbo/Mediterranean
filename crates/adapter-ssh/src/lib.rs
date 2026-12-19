//! SSH transport adapter built on russh (pure Rust, cross-platform).

use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use async_trait::async_trait;
use ports::{
    ExecOutput, HostKeyVerifier, PortError, ShellHandle, ShellInput, ShellOutput, SshTarget,
    Transport,
};
use russh::client::{self, Handle};
use russh::keys::{HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate, load_secret_key};
use russh::{ChannelMsg, Disconnect};
use tokio::sync::{Mutex as TokioMutex, mpsc, oneshot};
use uuid::Uuid;

struct ClientHandler {
    verifier: Arc<dyn HostKeyVerifier>,
    host: String,
    port: u16,
    server_key: Arc<StdMutex<Option<String>>>,
    rejection: Arc<StdMutex<Option<String>>>,
}

impl client::Handler for ClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let fingerprint = server_public_key
            .public_key()
            .fingerprint(HashAlg::Sha256)
            .to_string();
        if let Ok(mut slot) = self.server_key.lock() {
            *slot = Some(fingerprint.clone());
        }
        match self.verifier.verify(&self.host, self.port, &fingerprint).await {
            Ok(accepted) => Ok(accepted),
            Err(err) => {
                if let Ok(mut slot) = self.rejection.lock() {
                    *slot = Some(match err {
                        PortError::HostKey(message) => message,
                        other => other.to_string(),
                    });
                }
                Ok(false)
            }
        }
    }
}

pub struct SshClient {
    verifier: Arc<dyn HostKeyVerifier>,
    /// Input channels of currently open interactive sessions, keyed by session id.
    sessions: Arc<StdMutex<HashMap<String, mpsc::Sender<ShellInput>>>>,
}

impl SshClient {
    pub fn new(verifier: Arc<dyn HostKeyVerifier>) -> Self {
        Self {
            verifier,
            sessions: Arc::new(StdMutex::new(HashMap::new())),
        }
    }

    async fn connect(&self, target: &SshTarget) -> Result<(Handle<ClientHandler>, String), PortError> {
        let server_key = Arc::new(StdMutex::new(None));
        let rejection = Arc::new(StdMutex::new(None));
        let handler = ClientHandler {
            verifier: self.verifier.clone(),
            host: target.address.clone(),
            port: target.port,
            server_key: server_key.clone(),
            rejection: rejection.clone(),
        };
        let config = Arc::new(client::Config {
            inactivity_timeout: Some(Duration::from_secs(600)),
            ..Default::default()
        });
        let mut session = client::connect(
            config,
            (target.address.as_str(), target.port),
            handler,
        )
        .await
        .map_err(|err| {
            let reason = rejection.lock().ok().and_then(|slot| slot.clone());
            match reason {
                Some(message) => PortError::HostKey(message),
                None => PortError::Ssh(format!(
                    "connect {}:{}: {err}",
                    target.address, target.port
                )),
            }
        })?;

        let authenticated = if let Some(password) = &target.password {
            let result = session
                .authenticate_password(&target.username, password)
                .await
                .map_err(|err| PortError::Ssh(format!("password authentication: {err}")))?;
            result.success()
        } else if let Some(key_path) = &target.private_key_path {
            let key = load_secret_key(key_path, target.private_key_passphrase.as_deref())
                .map_err(|err| PortError::Ssh(format!("load private key '{key_path}': {err}")))?;
            let hash_alg = session
                .best_supported_rsa_hash()
                .await
                .map_err(|err| PortError::Ssh(format!("query rsa hash: {err}")))?
                .flatten();
            let key_with_alg = PrivateKeyWithHashAlg::new(Arc::new(key), hash_alg);
            let result = session
                .authenticate_publickey(&target.username, key_with_alg)
                .await
                .map_err(|err| PortError::Ssh(format!("publickey authentication: {err}")))?;
            result.success()
        } else {
            return Err(PortError::Ssh(
                "no authentication method available".into(),
            ));
        };

        if !authenticated {
            let _ = session
                .disconnect(Disconnect::ByApplication, "", "en")
                .await;
            return Err(PortError::Ssh(format!(
                "authentication failed for user '{}'",
                target.username
            )));
        }

        let fingerprint = server_key
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
            .unwrap_or_default();
        Ok((session, fingerprint))
    }
}

#[async_trait]
impl Transport for SshClient {
    async fn test(&self, target: &SshTarget) -> Result<String, PortError> {
        let (session, fingerprint) = self.connect(target).await?;
        let _ = session
            .disconnect(Disconnect::ByApplication, "", "en")
            .await;
        Ok(fingerprint)
    }

    async fn exec(&self, target: &SshTarget, command: &str) -> Result<ExecOutput, PortError> {
        let (session, _) = self.connect(target).await?;
        let result = async {
            let mut channel = session
                .channel_open_session()
                .await
                .map_err(|err| PortError::Ssh(format!("open session channel: {err}")))?;
            channel
                .exec(true, command.to_string())
                .await
                .map_err(|err| PortError::Ssh(format!("exec request: {err}")))?;

            let mut stdout = Vec::new();
            let mut stderr = Vec::new();
            let mut exit_code: i32 = 0;
            while let Some(msg) = channel.wait().await {
                match msg {
                    ChannelMsg::Data { data } => stdout.extend_from_slice(&data),
                    ChannelMsg::ExtendedData { data, .. } => stderr.extend_from_slice(&data),
                    ChannelMsg::ExitStatus { exit_status } => exit_code = exit_status as i32,
                    _ => {}
                }
            }
            Ok(ExecOutput {
                stdout: String::from_utf8_lossy(&stdout).into_owned(),
                stderr: String::from_utf8_lossy(&stderr).into_owned(),
                exit_code,
            })
        }
        .await;
        let _ = session
            .disconnect(Disconnect::ByApplication, "", "en")
            .await;
        result
    }

    async fn open_shell(
        &self,
        target: &SshTarget,
        cols: u32,
        rows: u32,
    ) -> Result<ShellHandle, PortError> {
        let (session, _) = self.connect(target).await?;
        let channel = session
            .channel_open_session()
            .await
            .map_err(|err| PortError::Ssh(format!("open session channel: {err}")))?;
        channel
            .request_pty(
                false,
                "xterm-256color",
                cols.max(20),
                rows.max(5),
                0,
                0,
                &[],
            )
            .await
            .map_err(|err| PortError::Ssh(format!("request pty: {err}")))?;
        channel
            .request_shell(false)
            .await
            .map_err(|err| PortError::Ssh(format!("request shell: {err}")))?;

        let (mut read_half, write_half) = channel.split();
        let (input_tx, mut input_rx) = mpsc::channel::<ShellInput>(64);
        let (output_tx, output_rx) = mpsc::channel::<ShellOutput>(64);
        let session_id = Uuid::new_v4().to_string();
        let session_handle = Arc::new(TokioMutex::new(session));
        if let Ok(mut map) = self.sessions.lock() {
            map.insert(session_id.clone(), input_tx.clone());
        }
        let sessions = self.sessions.clone();
        let cleanup_id = session_id.clone();

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    msg = read_half.wait() => {
                        match msg {
                            Some(ChannelMsg::Data { data }) => {
                                if output_tx.send(ShellOutput::Data(data.to_vec())).await.is_err() {
                                    break;
                                }
                            }
                            Some(ChannelMsg::ExtendedData { data, .. }) => {
                                if output_tx.send(ShellOutput::Data(data.to_vec())).await.is_err() {
                                    break;
                                }
                            }
                            Some(ChannelMsg::Eof) | Some(ChannelMsg::Close) | None => {
                                let _ = output_tx
                                    .send(ShellOutput::Closed { reason: "remote closed".into() })
                                    .await;
                                break;
                            }
                            _ => {}
                        }
                    }
                    input = input_rx.recv() => {
                        match input {
                            Some(ShellInput::Data(bytes)) => {
                                if let Err(err) = write_half.data_bytes(bytes).await {
                                    let _ = output_tx
                                        .send(ShellOutput::Closed { reason: format!("write failed: {err}") })
                                        .await;
                                    break;
                                }
                            }
                            Some(ShellInput::Resize { cols, rows }) => {
                                let _ = write_half
                                    .window_change(cols.max(20), rows.max(5), 0, 0)
                                    .await;
                            }
                            Some(ShellInput::Exec { command, reply }) => {
                                let session_for_exec = session_handle.clone();
                                tokio::spawn(async move {
                                    let result = exec_on_session(&session_for_exec, &command).await;
                                    let _ = reply.send(result);
                                });
                            }
                            Some(ShellInput::Close) | None => {
                                let _ = write_half.eof().await;
                                let _ = write_half.close().await;
                                let _ = output_tx
                                    .send(ShellOutput::Closed { reason: "closed by client".into() })
                                    .await;
                                break;
                            }
                        }
                    }
                }
            }
            {
                let guard = session_handle.lock().await;
                let _ = guard
                    .disconnect(Disconnect::ByApplication, "", "en")
                    .await;
            }
            if let Ok(mut map) = sessions.lock() {
                map.remove(&cleanup_id);
            }
        });

        Ok(ShellHandle {
            session_id,
            output: output_rx,
            input: input_tx,
        })
    }

    async fn exec_in_session(
        &self,
        session_id: &str,
        command: &str,
    ) -> Result<ExecOutput, PortError> {
        let sender = {
            let map = self
                .sessions
                .lock()
                .map_err(|_| PortError::Ssh("session registry lock poisoned".into()))?;
            map.get(session_id).cloned()
        }
        .ok_or_else(|| PortError::Ssh(format!("session '{session_id}' not found or closed")))?;
        let (reply_tx, reply_rx) = oneshot::channel();
        sender
            .send(ShellInput::Exec {
                command: command.to_string(),
                reply: reply_tx,
            })
            .await
            .map_err(|_| PortError::Ssh(format!("session '{session_id}' is closed")))?;
        match tokio::time::timeout(Duration::from_secs(300), reply_rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(PortError::Ssh(format!(
                "session '{session_id}' closed while executing command"
            ))),
            Err(_) => Err(PortError::Ssh(format!(
                "session '{session_id}' command timed out"
            ))),
        }
    }
}

/// Run a one-shot exec channel over the SSH connection owned by a shell session.
async fn exec_on_session(
    session: &Arc<TokioMutex<Handle<ClientHandler>>>,
    command: &str,
) -> Result<ExecOutput, PortError> {
    let mut channel = {
        let guard = session.lock().await;
        guard
            .channel_open_session()
            .await
            .map_err(|err| PortError::Ssh(format!("open session channel: {err}")))?
    };
    channel
        .exec(true, command.to_string())
        .await
        .map_err(|err| PortError::Ssh(format!("exec request: {err}")))?;

    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut exit_code: i32 = 0;
    while let Some(msg) = channel.wait().await {
        match msg {
            ChannelMsg::Data { data } => stdout.extend_from_slice(&data),
            ChannelMsg::ExtendedData { data, .. } => stderr.extend_from_slice(&data),
            ChannelMsg::ExitStatus { exit_status } => exit_code = exit_status as i32,
            _ => {}
        }
    }
    Ok(ExecOutput {
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        exit_code,
    })
}
