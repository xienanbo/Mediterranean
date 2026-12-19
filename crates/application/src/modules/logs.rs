use domain::ModuleInfo;
use serde_json::{Value, json};

use super::{module_param, param_opt_str, param_str_req, param_u64, sh_path_expr};
use crate::{App, AppError};

pub fn info() -> ModuleInfo {
    ModuleInfo {
        name: "log-view".to_string(),
        description: "查看远程日志文件末尾内容，可按关键字过滤（不区分大小写）".to_string(),
        risk: "low".to_string(),
        params: vec![
            module_param(
                "path",
                "远程日志文件路径（如 /var/log/syslog）",
                true,
                None,
                Some("/var/log/syslog"),
            ),
            module_param(
                "lines",
                "读取末尾行数（1-5000）",
                false,
                Some("200"),
                Some("200"),
            ),
            module_param(
                "keyword",
                "可选关键字，过滤包含该子串的行（不区分大小写）",
                false,
                None,
                Some("error"),
            ),
        ],
        notes: vec!["只读操作：远程执行 tail -n，无需确认".to_string()],
    }
}

pub async fn run(
    app: &App,
    host_ref: &str,
    session_id: Option<&str>,
    params: &Value,
) -> Result<Value, AppError> {
    let path = param_str_req(params, "path")?;
    let lines = param_u64(params, "lines")?.unwrap_or(200);
    if lines == 0 || lines > 5000 {
        return Err(AppError::InvalidInput(
            "lines must be within 1-5000".into(),
        ));
    }
    let keyword = param_opt_str(params, "keyword")?.unwrap_or_default();
    let path_expr = sh_path_expr(&path)?;
    let command = format!(
        "if [ -d {path_expr} ]; then echo 'path is a directory' >&2; exit 2; fi\nif [ ! -f {path_expr} ]; then echo 'no such file' >&2; exit 2; fi\nLC_ALL=C tail -n {lines} -- {path_expr}"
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
            "log-view failed (exit {}): {message}",
            output.exit_code
        )));
    }

    let mut result_lines: Vec<String> = output.stdout.lines().map(|line| line.to_string()).collect();
    if !keyword.is_empty() {
        let needle = keyword.to_lowercase();
        result_lines.retain(|line| line.to_lowercase().contains(&needle));
    }
    Ok(json!({
        "path": path,
        "requested_lines": lines,
        "keyword": if keyword.is_empty() { Value::Null } else { Value::String(keyword) },
        "line_count": result_lines.len(),
        "lines": result_lines,
    }))
}
