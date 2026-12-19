//! Encrypted credential vault.
//!
//! Secrets are kept in a single XChaCha20-Poly1305 encrypted file (`vault.bin`).
//! The 32-byte master key is stored in the OS keychain (Windows Credential
//! Manager, macOS Keychain, Linux Secret Service). When no keychain is
//! available, it falls back to a restricted key file in the data directory.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use ports::{CredentialVault, PortError};
use rand::RngCore;
use rand::rngs::OsRng;
use tokio::sync::Mutex;

const KEYRING_SERVICE: &str = "Mediterranean";
const KEYRING_USER: &str = "vault-master-key";
const VAULT_FILE: &str = "vault.bin";
const KEY_FILE: &str = "master.key";
const NONCE_LEN: usize = 24;

pub struct FileVault {
    path: PathBuf,
    master_key: [u8; 32],
    entries: Mutex<BTreeMap<String, String>>,
}

impl FileVault {
    /// Open (or create) the vault in `data_dir`.
    pub fn open(data_dir: &Path) -> Result<Self, PortError> {
        std::fs::create_dir_all(data_dir)
            .map_err(|e| PortError::Vault(format!("create data dir: {e}")))?;
        let master_key = load_or_create_master_key(data_dir)?;
        let path = data_dir.join(VAULT_FILE);
        let entries = if path.exists() {
            let raw = std::fs::read(&path)
                .map_err(|e| PortError::Vault(format!("read vault file: {e}")))?;
            let plaintext = unseal(&master_key, &raw)?;
            serde_json::from_slice::<BTreeMap<String, String>>(&plaintext)
                .map_err(|e| PortError::Vault(format!("decode vault contents: {e}")))?
        } else {
            BTreeMap::new()
        };
        Ok(Self {
            path,
            master_key,
            entries: Mutex::new(entries),
        })
    }

    fn persist(&self, entries: &BTreeMap<String, String>) -> Result<(), PortError> {
        let plaintext = serde_json::to_vec(entries)
            .map_err(|e| PortError::Vault(format!("encode vault contents: {e}")))?;
        let sealed = seal(&self.master_key, &plaintext)?;
        let tmp = self.path.with_extension("bin.tmp");
        std::fs::write(&tmp, &sealed)
            .map_err(|e| PortError::Vault(format!("write vault file: {e}")))?;
        if self.path.exists() {
            let _ = std::fs::remove_file(&self.path);
        }
        std::fs::rename(&tmp, &self.path)
            .map_err(|e| PortError::Vault(format!("replace vault file: {e}")))?;
        Ok(())
    }
}

#[async_trait]
impl CredentialVault for FileVault {
    async fn set(&self, key: &str, value: &str) -> Result<(), PortError> {
        let mut entries = self.entries.lock().await;
        entries.insert(key.to_string(), value.to_string());
        self.persist(&entries)
    }

    async fn get(&self, key: &str) -> Result<Option<String>, PortError> {
        let entries = self.entries.lock().await;
        Ok(entries.get(key).cloned())
    }

    async fn delete(&self, key: &str) -> Result<bool, PortError> {
        let mut entries = self.entries.lock().await;
        let removed = entries.remove(key).is_some();
        if removed {
            self.persist(&entries)?;
        }
        Ok(removed)
    }

    async fn list_keys(&self) -> Result<Vec<String>, PortError> {
        let entries = self.entries.lock().await;
        Ok(entries.keys().cloned().collect())
    }
}

fn random_key() -> [u8; 32] {
    let mut key = [0u8; 32];
    OsRng.fill_bytes(&mut key);
    key
}

fn decode_key(b64: &str) -> Result<[u8; 32], PortError> {
    let bytes = STANDARD
        .decode(b64.trim())
        .map_err(|e| PortError::Vault(format!("decode master key: {e}")))?;
    if bytes.len() != 32 {
        return Err(PortError::Vault(format!(
            "master key has invalid length {}",
            bytes.len()
        )));
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(&bytes);
    Ok(key)
}

fn load_or_create_master_key(data_dir: &Path) -> Result<[u8; 32], PortError> {
    match keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER) {
        Ok(entry) => match entry.get_password() {
            Ok(b64) => return decode_key(&b64),
            Err(keyring::Error::NoEntry) => {
                let key = random_key();
                let b64 = STANDARD.encode(key);
                match entry.set_password(&b64) {
                    Ok(()) => {
                        tracing::info!("vault master key created in OS keychain");
                        return Ok(key);
                    }
                    Err(e) => {
                        tracing::warn!("failed to store vault key in OS keychain: {e}");
                    }
                }
            }
            Err(e) => {
                tracing::warn!("failed to read vault key from OS keychain: {e}");
            }
        },
        Err(e) => {
            tracing::warn!("OS keychain unavailable: {e}");
        }
    }

    // Fallback: restricted key file in the data directory.
    let key_path = data_dir.join(KEY_FILE);
    if key_path.exists() {
        let raw = std::fs::read_to_string(&key_path)
            .map_err(|e| PortError::Vault(format!("read key file: {e}")))?;
        return decode_key(&raw);
    }
    let key = random_key();
    std::fs::write(&key_path, STANDARD.encode(key))
        .map_err(|e| PortError::Vault(format!("write key file: {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600));
    }
    tracing::warn!(
        "vault master key stored in fallback key file {}",
        key_path.display()
    );
    Ok(key)
}

fn seal(key: &[u8; 32], plaintext: &[u8]) -> Result<Vec<u8>, PortError> {
    let cipher = XChaCha20Poly1305::new_from_slice(key)
        .map_err(|_| PortError::Vault("invalid master key length".into()))?;
    let mut nonce_bytes = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = XNonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, plaintext)
        .map_err(|e| PortError::Vault(format!("encrypt failed: {e}")))?;
    let mut out = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

fn unseal(key: &[u8; 32], raw: &[u8]) -> Result<Vec<u8>, PortError> {
    if raw.len() < NONCE_LEN {
        return Err(PortError::Vault("vault file is truncated".into()));
    }
    let (nonce_bytes, ciphertext) = raw.split_at(NONCE_LEN);
    let cipher = XChaCha20Poly1305::new_from_slice(key)
        .map_err(|_| PortError::Vault("invalid master key length".into()))?;
    let nonce = XNonce::from_slice(nonce_bytes);
    cipher
        .decrypt(nonce, ciphertext)
        .map_err(|_| PortError::Vault("decrypt failed: wrong key or corrupted vault".into()))
}
