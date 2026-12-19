use std::path::{Path, PathBuf};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use domain::ModuleInfo;
use serde_json::{Value, json};

use super::{module_param, param_opt_str, param_str_req, param_u64, sh_path_expr};
use crate::ssh_config::home_dir;
use crate::{App, AppError};

const DEFAULT_MAX_BYTES: u64 = 5 * 1024 * 1024;
const HARD_MAX_BYTES: u64 = 20 * 1024 * 1024;

pub fn info() -> ModuleInfo {
    ModuleInfo {
        name: "files".to_string(),
        description: "远程文件浏览与下载：action=list 列出目录，action=download 下载文件到本机".to_string(),
        risk: "medium".to_string(),
        params: vec![
            module_param(
                "action",
                "操作类型：list（列目录）或 download（下载文件）",
                true,
                None,
                Some("list"),
            ),
            module_param(
                "path",
                "远程路径：list 时为目录（默认 ~），download 时为文件路径（必填）",
                false,
                Some("~"),
                Some("/var/log/syslog"),
            ),
            module_param(
                "local_path",
                "download 时的本机保存路径（可选；默认保存到本机下载目录，重名自动加序号）",
                false,
                None,
                Some("D:/logs/syslog"),
            ),
            module_param(
                "max_bytes",
                "download 单文件大小上限（字节，默认 5242880 = 5 MiB，最大 20971520）",
                false,
                Some("5242880"),
                Some("5242880"),
            ),
        ],
        notes: vec![
            "list：只读执行 find（不进入子目录）；download：通过 SSH 执行 stat + base64 传输并写入本机".to_string(),
            "下载会写本机文件，风险等级 medium；远程命令仍经过策略门".to_string(),
        ],
    }
}

pub async fn run(
    app: &App,
    host_ref: &str,
    session_id: Option<&str>,
    params: &Value,
) -> Result<Value, AppError> {
    let action = param_str_req(params, "action")?.to_lowercase();
    match action.as_str() {
        "list" => list(app, host_ref, session_id, params).await,
        "download" => download(app, host_ref, session_id, params).await,
        other => Err(AppError::InvalidInput(format!(
            "unknown action '{other}' (expected list or download)"
        ))),
    }
}

async fn list(
    app: &App,
    host_ref: &str,
    session_id: Option<&str>,
    params: &Value,
) -> Result<Value, AppError> {
    let path = param_opt_str(params, "path")?
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| "~".to_string());
    let path_expr = sh_path_expr(&path)?;
    let command = format!(
        "LC_ALL=C find {path_expr} -mindepth 1 -maxdepth 1 -printf '%y\\t%s\\t%T@\\t%f\\n'"
    );
    let output = app
        .exec_command_with_session(host_ref, session_id, &command)
        .await?;
    if output.exit_code != 0 {
        let message = if output.stderr.trim().is_empty() {
            output.stdout.trim().to_string()
        } else {
            output.stderr.trim().to_string()
        };
        return Err(AppError::Internal(format!(
            "files list failed (exit {}): {message}",
            output.exit_code
        )));
    }

    let mut entries: Vec<Value> = Vec::new();
    for line in output.stdout.lines() {
        let mut parts = line.splitn(4, '\t');
        let Some(kind_raw) = parts.next() else { continue };
        let Some(size_raw) = parts.next() else { continue };
        let Some(mtime_raw) = parts.next() else { continue };
        let Some(name) = parts.next() else { continue };
        let kind = match kind_raw {
            "d" => "dir",
            "f" => "file",
            "l" => "link",
            _ => "other",
        };
        entries.push(json!({
            "name": name,
            "kind": kind,
            "size_bytes": size_raw.parse::<u64>().ok(),
            "modified_epoch": mtime_raw.parse::<f64>().ok(),
        }));
        if entries.len() >= 500 {
            break;
        }
    }
    entries.sort_by(|a, b| {
        let ka = a["kind"].as_str().unwrap_or("");
        let kb = b["kind"].as_str().unwrap_or("");
        let da = ka == "dir";
        let db = kb == "dir";
        db.cmp(&da).then_with(|| {
            a["name"]
                .as_str()
                .unwrap_or("")
                .to_lowercase()
                .cmp(&b["name"].as_str().unwrap_or("").to_lowercase())
        })
    });
    Ok(json!({
        "action": "list",
        "path": path,
        "entries": entries,
    }))
}

async fn download(
    app: &App,
    host_ref: &str,
    session_id: Option<&str>,
    params: &Value,
) -> Result<Value, AppError> {
    let remote_path = param_str_req(params, "path")?;
    let max_bytes = match param_u64(params, "max_bytes")? {
        Some(0) => {
            return Err(AppError::InvalidInput(
                "max_bytes must be greater than 0".into(),
            ));
        }
        Some(value) if value > HARD_MAX_BYTES => {
            return Err(AppError::InvalidInput(format!(
                "max_bytes must not exceed {HARD_MAX_BYTES}"
            )));
        }
        Some(value) => value,
        None => DEFAULT_MAX_BYTES,
    };
    let path_expr = sh_path_expr(&remote_path)?;

    let stat_cmd = format!("LC_ALL=C stat -L -c '%F\t%s' -- {path_expr}");
    let stat_out = app
        .exec_command_with_session(host_ref, session_id, &stat_cmd)
        .await?;
    if stat_out.exit_code != 0 {
        let message = stat_out.stderr.trim().to_string();
        return Err(AppError::Internal(format!(
            "cannot stat '{remote_path}': {message}"
        )));
    }
    let stat_text = stat_out.stdout.trim();
    let mut stat_parts = stat_text.splitn(2, '\t');
    let kind = stat_parts.next().unwrap_or("");
    let size: u64 = stat_parts
        .next()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .ok_or_else(|| AppError::Internal(format!("unexpected stat output: {stat_text}")))?;
    if !kind.contains("regular") {
        return Err(AppError::InvalidInput(format!(
            "not a regular file: {remote_path} ({kind})"
        )));
    }
    if size > max_bytes {
        return Err(AppError::InvalidInput(format!(
            "file too large: {size} bytes exceeds limit {max_bytes} bytes (use max_bytes up to {HARD_MAX_BYTES})"
        )));
    }

    let read_cmd = format!("LC_ALL=C base64 -w 0 -- {path_expr}");
    let read_out = app
        .exec_command_with_session(host_ref, session_id, &read_cmd)
        .await?;
    if read_out.exit_code != 0 {
        return Err(AppError::Internal(format!(
            "download failed (exit {}): {}",
            read_out.exit_code,
            read_out.stderr.trim()
        )));
    }
    let cleaned: String = read_out
        .stdout
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let bytes = STANDARD
        .decode(cleaned.as_bytes())
        .map_err(|e| AppError::Internal(format!("decode remote file content: {e}")))?;

    let remote_name = Path::new(&remote_path)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("download.bin")
        .to_string();
    let dest = resolve_local_dest(param_opt_str(params, "local_path")?, &remote_name)?;
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| AppError::Internal(format!("create local directory: {e}")))?;
        }
    }
    std::fs::write(&dest, &bytes)
        .map_err(|e| AppError::Internal(format!("write local file '{}': {e}", dest.display())))?;

    Ok(json!({
        "action": "download",
        "remote_path": remote_path,
        "local_path": dest.to_string_lossy(),
        "size_bytes": size,
        "saved_bytes": bytes.len(),
    }))
}

fn default_download_dir() -> PathBuf {
    directories::UserDirs::new()
        .and_then(|dirs| dirs.download_dir().map(|p| p.to_path_buf()))
        .or_else(|| home_dir().map(|h| h.join("Downloads")))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn unique_path(path: PathBuf) -> PathBuf {
    if !path.exists() {
        return path;
    }
    let parent = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("file")
        .to_string();
    let ext = path.extension().and_then(|s| s.to_str());
    for index in 1..=9999 {
        let name = match ext {
            Some(ext) => format!("{stem}.{index}.{ext}"),
            None => format!("{stem}.{index}"),
        };
        let candidate = parent.join(name);
        if !candidate.exists() {
            return candidate;
        }
    }
    path
}

fn resolve_local_dest(local_path: Option<String>, remote_name: &str) -> Result<PathBuf, AppError> {
    match local_path.filter(|p| !p.trim().is_empty()) {
        Some(raw) => {
            let candidate = PathBuf::from(raw);
            if candidate.is_dir() {
                Ok(unique_path(candidate.join(remote_name)))
            } else {
                Ok(candidate)
            }
        }
        None => Ok(unique_path(default_download_dir().join(remote_name))),
    }
}
