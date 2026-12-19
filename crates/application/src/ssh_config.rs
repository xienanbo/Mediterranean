//! Minimal OpenSSH client config parser for host import.
//!
//! Supported keywords: Host, HostName, User, Port, IdentityFile, Match (blocks
//! are skipped). Wildcard / negated Host patterns are ignored.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshConfigEntry {
    pub alias: String,
    pub hostname: String,
    pub port: u16,
    pub user: String,
    pub identity_file: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct RawEntry {
    patterns: Vec<String>,
    hostname: Option<String>,
    port: Option<u16>,
    user: Option<String>,
    identity_file: Option<String>,
}

pub fn parse_ssh_config(content: &str, default_user: &str) -> Vec<SshConfigEntry> {
    let mut entries = Vec::new();
    let mut current: Option<RawEntry> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key_raw, value_raw) = match line.split_once(char::is_whitespace) {
            Some((k, v)) => (k.trim(), v.trim()),
            None => continue,
        };
        let key = key_raw.to_ascii_lowercase();
        let value = strip_quotes(value_raw);
        match key.as_str() {
            "host" => {
                if let Some(raw) = current.take() {
                    flush(raw, &mut entries, default_user);
                }
                let patterns = value
                    .split_whitespace()
                    .map(|s| s.to_string())
                    .collect::<Vec<_>>();
                current = Some(RawEntry {
                    patterns,
                    ..Default::default()
                });
            }
            "match" => {
                if let Some(raw) = current.take() {
                    flush(raw, &mut entries, default_user);
                }
                current = None;
            }
            "hostname" => {
                if let Some(raw) = current.as_mut() {
                    raw.hostname = Some(value.to_string());
                }
            }
            "port" => {
                if let Some(raw) = current.as_mut() {
                    if let Ok(port) = value.parse::<u16>() {
                        raw.port = Some(port);
                    }
                }
            }
            "user" => {
                if let Some(raw) = current.as_mut() {
                    raw.user = Some(value.to_string());
                }
            }
            "identityfile" => {
                if let Some(raw) = current.as_mut() {
                    if raw.identity_file.is_none() {
                        raw.identity_file = Some(expand_tilde(&value));
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(raw) = current.take() {
        flush(raw, &mut entries, default_user);
    }
    entries
}

fn flush(raw: RawEntry, out: &mut Vec<SshConfigEntry>, default_user: &str) {
    let hostname = raw.hostname.clone();
    let port = raw.port.unwrap_or(22);
    let user = raw.user.clone().unwrap_or_else(|| default_user.to_string());
    for alias in &raw.patterns {
        if alias.contains('*') || alias.contains('?') || alias.starts_with('!') {
            continue;
        }
        out.push(SshConfigEntry {
            alias: alias.clone(),
            hostname: hostname.clone().unwrap_or_else(|| alias.clone()),
            port,
            user: user.clone(),
            identity_file: raw.identity_file.clone(),
        });
    }
}

fn strip_quotes(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.len() >= 2 {
        let bytes = trimmed.as_bytes();
        if (bytes[0] == b'"' && bytes[trimmed.len() - 1] == b'"')
            || (bytes[0] == b'\'' && bytes[trimmed.len() - 1] == b'\'')
        {
            return trimmed[1..trimmed.len() - 1].to_string();
        }
    }
    trimmed.to_string()
}

pub fn home_dir() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|dirs| dirs.home_dir().to_path_buf())
}

pub fn default_ssh_config_path() -> PathBuf {
    match home_dir() {
        Some(home) => home.join(".ssh").join("config"),
        None => PathBuf::from(".ssh").join("config"),
    }
}

/// Expand a leading `~/` (or `~\`) to the user's home directory.
pub fn expand_tilde(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed == "~" {
        if let Some(home) = home_dir() {
            return home.to_string_lossy().into_owned();
        }
        return trimmed.to_string();
    }
    if let Some(rest) = trimmed.strip_prefix("~/").or_else(|| trimmed.strip_prefix("~\\")) {
        if let Some(home) = home_dir() {
            return home.join(rest).to_string_lossy().into_owned();
        }
        return rest.to_string();
    }
    let _ = Path::new(trimmed);
    trimmed.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_basic_entries() {
        let content = r#"
# comment
Host web-1
    HostName 10.0.0.8
    User deploy
    Port 2222
    IdentityFile ~/.ssh/id_web

Host db
    HostName db.internal
"#;
        let entries = parse_ssh_config(content, "localuser");
        assert_eq!(entries.len(), 2);
        assert_eq!(
            entries[0],
            SshConfigEntry {
                alias: "web-1".into(),
                hostname: "10.0.0.8".into(),
                port: 2222,
                user: "deploy".into(),
                identity_file: Some(expand_tilde("~/.ssh/id_web")),
            }
        );
        assert_eq!(entries[1].alias, "db");
        assert_eq!(entries[1].hostname, "db.internal");
        assert_eq!(entries[1].port, 22);
        assert_eq!(entries[1].user, "localuser");
        assert_eq!(entries[1].identity_file, None);
    }

    #[test]
    fn skips_wildcards_and_match_blocks() {
        let content = r#"
Host *
    User admin
    IdentityFile ~/.ssh/global

Host web-*
    HostName 10.0.0.1

Host real
    HostName real.example.com

Match exec "true"
    HostName ignored.example.com
"#;
        let entries = parse_ssh_config(content, "u");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].alias, "real");
        assert_eq!(entries[0].hostname, "real.example.com");
        assert_eq!(entries[0].user, "u");
    }

    #[test]
    fn quotes_and_multiple_aliases() {
        let content = r#"
Host alpha beta
    HostName "10.1.2.3"
    User 'ops'
"#;
        let entries = parse_ssh_config(content, "u");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].alias, "alpha");
        assert_eq!(entries[1].alias, "beta");
        assert!(entries.iter().all(|e| e.hostname == "10.1.2.3" && e.user == "ops"));
    }

    #[test]
    fn expand_tilde_expands_home() {
        let expanded = expand_tilde("~/keys/id_ed25519");
        assert!(!expanded.starts_with('~'));
        assert!(expanded.ends_with("keys/id_ed25519"));
        assert_eq!(expand_tilde("/abs/path"), "/abs/path");
    }
}
