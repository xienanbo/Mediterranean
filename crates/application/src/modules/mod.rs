//! Built-in shell program modules (M2).
//!
//! Every module executes remote commands through `App::exec_command`, so the
//! command policy gate and human confirmation apply identically to CLI/AI and
//! desktop invocations.

mod arthas;
mod files;
mod logs;
mod runtime;
mod system;

use domain::{ModuleInfo, ModuleParam};
use serde_json::{Value, json};

use crate::{App, AppError};

pub(crate) fn module_param(
    name: &str,
    description: &str,
    required: bool,
    default: Option<&str>,
    example: Option<&str>,
) -> ModuleParam {
    ModuleParam {
        name: name.to_string(),
        description: description.to_string(),
        required,
        default: default.map(|s| s.to_string()),
        example: example.map(|s| s.to_string()),
    }
}

/// Self-describing list of built-in modules.
pub fn builtin_modules() -> Vec<ModuleInfo> {
    vec![
        system::info(),
        logs::info(),
        files::info(),
        arthas::info(),
        runtime::info(),
    ]
}

impl App {
    /// Self-describing list of built-in modules.
    pub fn list_modules(&self) -> Vec<ModuleInfo> {
        builtin_modules()
    }

    /// Run a module on a host. `params` must be a JSON object (or null/empty).
    pub async fn run_module(
        &self,
        host_ref: &str,
        name: &str,
        params: Value,
    ) -> Result<Value, AppError> {
        self.run_module_with_session(host_ref, None, name, params).await
    }

    /// Run a module, optionally reusing the SSH connection of an existing
    /// interactive session (desktop toolbox executes in the current session).
    pub async fn run_module_with_session(
        &self,
        host_ref: &str,
        session_id: Option<&str>,
        name: &str,
        params: Value,
    ) -> Result<Value, AppError> {
        self.run_module_impl(host_ref, session_id, name, params).await
    }

    /// Run a module with explicit execution options (approval id, timeout,
    /// actor) applied to every remote command the module executes.
    pub async fn run_module_with_options(
        &self,
        host_ref: &str,
        session_id: Option<&str>,
        name: &str,
        params: Value,
        options: crate::ExecOptions,
    ) -> Result<Value, AppError> {
        crate::exec::with_exec_options(
            options,
            self.run_module_impl(host_ref, session_id, name, params),
        )
        .await
    }

    async fn run_module_impl(
        &self,
        host_ref: &str,
        session_id: Option<&str>,
        name: &str,
        params: Value,
    ) -> Result<Value, AppError> {
        let params = if params.is_null() { json!({}) } else { params };
        if !params.is_object() {
            return Err(AppError::InvalidInput(
                "params must be a JSON object".into(),
            ));
        }
        match name {
            "system-overview" => system::run(self, host_ref, session_id).await,
            "log-view" => logs::run(self, host_ref, session_id, &params).await,
            "files" => files::run(self, host_ref, session_id, &params).await,
            "arthas" => arthas::run(self, host_ref, session_id, &params).await,
            "runtime-snapshot" => runtime::run(self, host_ref, session_id).await,
            other => Err(AppError::NotFound(format!("module '{other}'"))),
        }
    }
}

/// Command text used by the architecture runtime collector to pre-check policy.
pub(crate) fn runtime_snapshot_script() -> &'static str {
    runtime::SCRIPT
}

/// Quote a value as a single POSIX shell word.
pub(crate) fn sh_quote(value: &str) -> Result<String, AppError> {
    if value.contains('\0') {
        return Err(AppError::InvalidInput("value must not contain NUL".into()));
    }
    Ok(format!("'{}'", value.replace('\'', "'\\''")))
}

/// Quote a remote path; expands a leading `~` / `~/` to `$HOME`.
pub(crate) fn sh_path_expr(path: &str) -> Result<String, AppError> {
    if path.contains('\0') {
        return Err(AppError::InvalidInput("path must not contain NUL".into()));
    }
    if path == "~" {
        return Ok("\"$HOME\"".to_string());
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return Ok(format!("\"$HOME\"/{}", sh_quote(rest)?));
    }
    sh_quote(path)
}

pub(crate) fn param_opt_str(params: &Value, key: &str) -> Result<Option<String>, AppError> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(AppError::InvalidInput(format!(
            "parameter '{key}' must be a string"
        ))),
    }
}

pub(crate) fn param_str_req(params: &Value, key: &str) -> Result<String, AppError> {
    match param_opt_str(params, key)? {
        Some(s) if !s.trim().is_empty() => Ok(s),
        Some(_) => Err(AppError::InvalidInput(format!(
            "parameter '{key}' must not be empty"
        ))),
        None => Err(AppError::InvalidInput(format!(
            "missing required parameter '{key}'"
        ))),
    }
}

pub(crate) fn param_u64(params: &Value, key: &str) -> Result<Option<u64>, AppError> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n.as_u64().map(Some).ok_or_else(|| {
            AppError::InvalidInput(format!("parameter '{key}' must be a non-negative integer"))
        }),
        Some(Value::String(s)) => s.trim().parse::<u64>().map(Some).map_err(|_| {
            AppError::InvalidInput(format!("parameter '{key}' must be a non-negative integer"))
        }),
        Some(_) => Err(AppError::InvalidInput(format!(
            "parameter '{key}' must be a non-negative integer"
        ))),
    }
}

/// Split the first `n` whitespace-separated fields off a line; the remainder is returned raw.
pub(crate) fn split_fields<'a>(line: &'a str, n: usize) -> Option<(Vec<&'a str>, &'a str)> {
    let mut rest = line.trim();
    if rest.is_empty() {
        return None;
    }
    let mut fields = Vec::with_capacity(n);
    for _ in 0..n {
        let idx = rest.find(char::is_whitespace)?;
        fields.push(&rest[..idx]);
        rest = rest[idx..].trim_start();
    }
    if rest.is_empty() {
        return None;
    }
    Some((fields, rest))
}

/// Remove ANSI escape sequences (colors etc.) from terminal-style output.
pub(crate) fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' {
            if matches!(chars.peek(), Some('[')) {
                chars.next();
                for next in chars.by_ref() {
                    if next.is_ascii_alphabetic() || next == '~' {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_quoting_is_safe() {
        assert_eq!(sh_quote("abc").unwrap(), "'abc'");
        assert_eq!(sh_quote("a'b").unwrap(), "'a'\\''b'");
        assert!(sh_quote("a\0b").is_err());
        assert_eq!(sh_path_expr("~").unwrap(), "\"$HOME\"");
        assert_eq!(sh_path_expr("~/logs").unwrap(), "\"$HOME\"/'logs'");
        assert_eq!(sh_path_expr("/var/log").unwrap(), "'/var/log'");
    }

    #[test]
    fn split_fields_keeps_command_spaces() {
        let (fields, rest) = split_fields("root 123 1.5 2.0 /usr/bin/java -jar app.jar", 4).unwrap();
        assert_eq!(fields, vec!["root", "123", "1.5", "2.0"]);
        assert_eq!(rest, "/usr/bin/java -jar app.jar");
        assert!(split_fields("only two", 4).is_none());
    }

    #[test]
    fn strip_ansi_removes_color_codes() {
        assert_eq!(strip_ansi("\x1b[32mhello\x1b[0m world"), "hello world");
    }
}
