use std::sync::Arc;

use async_trait::async_trait;
use ports::{HostKeyApprover, HostKeyVerifier, KnownHostsStore, PortError};

/// Host key verification policy:
/// - known and matching fingerprint -> trust;
/// - known but different fingerprint -> hard error (possible MITM), never overwritten;
/// - unknown fingerprint -> ask the approver; persist only when approved.
pub struct KnownHostsVerifier {
    store: Arc<dyn KnownHostsStore>,
    approver: Arc<dyn HostKeyApprover>,
}

impl KnownHostsVerifier {
    pub fn new(store: Arc<dyn KnownHostsStore>, approver: Arc<dyn HostKeyApprover>) -> Self {
        Self { store, approver }
    }
}

#[async_trait]
impl HostKeyVerifier for KnownHostsVerifier {
    async fn verify(&self, host: &str, port: u16, fingerprint: &str) -> Result<bool, PortError> {
        match self.store.get_fingerprint(host, port).await? {
            Some(expected) if expected == fingerprint => Ok(true),
            Some(expected) => Err(PortError::HostKey(format!(
                "host key mismatch for {host}:{port}: expected {expected}, got {fingerprint}"
            ))),
            None => {
                if self.approver.approve_new_key(host, port, fingerprint).await? {
                    self.store.save_fingerprint(host, port, fingerprint).await?;
                    Ok(true)
                } else {
                    Err(PortError::HostKey(format!(
                        "unknown host key {fingerprint} for {host}:{port} was not trusted"
                    )))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex as StdMutex;
    use tokio::runtime::Runtime;

    #[derive(Default)]
    struct MemoryKnownHosts {
        entries: StdMutex<HashMap<(String, u16), String>>,
        save_count: StdMutex<usize>,
    }

    #[async_trait]
    impl KnownHostsStore for MemoryKnownHosts {
        async fn get_fingerprint(
            &self,
            host: &str,
            port: u16,
        ) -> Result<Option<String>, PortError> {
            Ok(self
                .entries
                .lock()
                .unwrap()
                .get(&(host.to_string(), port))
                .cloned())
        }

        async fn save_fingerprint(
            &self,
            host: &str,
            port: u16,
            fingerprint: &str,
        ) -> Result<(), PortError> {
            *self.save_count.lock().unwrap() += 1;
            self.entries
                .lock()
                .unwrap()
                .insert((host.to_string(), port), fingerprint.to_string());
            Ok(())
        }

        async fn list(&self) -> Result<Vec<domain::KnownHost>, PortError> {
            Ok(self
                .entries
                .lock()
                .unwrap()
                .iter()
                .map(|((host, port), fingerprint)| domain::KnownHost {
                    host: host.clone(),
                    port: *port,
                    fingerprint: fingerprint.clone(),
                    updated_at: chrono::Utc::now(),
                })
                .collect())
        }

        async fn delete(&self, host: &str, port: u16) -> Result<bool, PortError> {
            Ok(self
                .entries
                .lock()
                .unwrap()
                .remove(&(host.to_string(), port))
                .is_some())
        }
    }

    struct FixedApprover {
        approve: bool,
    }

    #[async_trait]
    impl HostKeyApprover for FixedApprover {
        async fn approve_new_key(
            &self,
            _host: &str,
            _port: u16,
            _fingerprint: &str,
        ) -> Result<bool, PortError> {
            Ok(self.approve)
        }
    }

    #[test]
    fn first_connection_requires_approval_then_persists() {
        let rt = Runtime::new().unwrap();
        rt.block_on(async {
            let store = Arc::new(MemoryKnownHosts::default());
            let verifier = KnownHostsVerifier::new(store.clone(), Arc::new(FixedApprover { approve: true }));
            assert!(verifier.verify("10.0.0.1", 22, "SHA256:abc").await.unwrap());
            assert_eq!(*store.save_count.lock().unwrap(), 1);
            // Second verification with same key works without asking again (match).
            assert!(verifier.verify("10.0.0.1", 22, "SHA256:abc").await.unwrap());
            assert_eq!(*store.save_count.lock().unwrap(), 1);
        });
    }

    #[test]
    fn rejected_new_key_is_not_persisted() {
        let rt = Runtime::new().unwrap();
        rt.block_on(async {
            let store = Arc::new(MemoryKnownHosts::default());
            let verifier = KnownHostsVerifier::new(store.clone(), Arc::new(FixedApprover { approve: false }));
            let err = verifier.verify("10.0.0.1", 22, "SHA256:abc").await.unwrap_err();
            assert!(err.to_string().contains("unknown host key"));
            assert_eq!(*store.save_count.lock().unwrap(), 0);
        });
    }

    #[test]
    fn changed_key_is_hard_error_and_not_overwritten() {
        let rt = Runtime::new().unwrap();
        rt.block_on(async {
            let store = Arc::new(MemoryKnownHosts::default());
            store
                .save_fingerprint("10.0.0.1", 22, "SHA256:old")
                .await
                .unwrap();
            let verifier = KnownHostsVerifier::new(store.clone(), Arc::new(FixedApprover { approve: true }));
            let err = verifier.verify("10.0.0.1", 22, "SHA256:new").await.unwrap_err();
            assert!(err.to_string().contains("mismatch"));
            assert_eq!(
                store.get_fingerprint("10.0.0.1", 22).await.unwrap().as_deref(),
                Some("SHA256:old")
            );
        });
    }
}
