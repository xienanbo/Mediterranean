use domain::ModuleInfo;
use serde_json::{Value, json};

use super::{
    module_param, param_opt_str, param_str_req, param_u64, sh_path_expr, sh_quote, strip_ansi,
};
use crate::{App, AppError};

pub fn info() -> ModuleInfo {
    ModuleInfo {
        name: "arthas".to_string(),
        description: "Arthas 助手：检测 Java/Arthas 环境与 Java 进程；通过 arthas-boot.jar -c 批量执行诊断命令".to_string(),
        risk: "high".to_string(),
        params: vec![
            module_param(
                "action",
                "操作类型：status（环境检测，默认）或 command（批量执行 Arthas 命令）",
                false,
                Some("status"),
                Some("status"),
            ),
            module_param(
                "pid",
                "目标 Java 进程 PID（action=command 时必填，可从 status 的 java_processes 获取）",
                false,
                None,
                Some("1234"),
            ),
            module_param(
                "command",
                "Arthas 命令，多个用分号分隔；dashboard/watch/trace/tt/monitor/stack 等请加 -n 指定执行次数避免阻塞",
                false,
                None,
                Some("dashboard -n 1; thread -n 5"),
            ),
            module_param(
                "jar",
                "arthas-boot.jar 路径（可选；默认自动探测 $HOME/arthas-boot.jar、/opt/arthas/arthas-boot.jar 等）",
                false,
                None,
                Some("/opt/arthas/arthas-boot.jar"),
            ),
        ],
        notes: vec![
            "action=status 只读检测 java/jps/进程/jar 路径".to_string(),
            "action=command 会执行 java -jar arthas-boot.jar -c，受内置策略规则 confirm-arthas 约束，需要人工确认".to_string(),
        ],
    }
}

const STATUS_SCRIPT: &str = r#"echo '__SEC_java__'
if command -v java >/dev/null 2>&1; then java -version 2>&1 | head -n 3; else echo 'JAVA_NOT_FOUND'; fi
echo '__SEC_jps__'
if command -v jps >/dev/null 2>&1; then jps -l 2>/dev/null; else echo 'JPS_NOT_FOUND'; fi
echo '__SEC_java_procs__'
ps -eo pid,comm,args --no-headers 2>/dev/null | awk '$2 == "java" { pid=$1; $1=""; $2=""; sub(/^  */, ""); print pid "\t" $0 }' | head -n 30
echo '__SEC_arthas_jars__'
for p in "$HOME/arthas-boot.jar" "/opt/arthas/arthas-boot.jar" "/usr/local/arthas/arthas-boot.jar" "./arthas-boot.jar" "/tmp/arthas-boot.jar"; do [ -f "$p" ] && echo "$p"; done
echo '__SEC_end__'"#;

pub async fn run(
    app: &App,
    host_ref: &str,
    session_id: Option<&str>,
    params: &Value,
) -> Result<Value, AppError> {
    let action = param_opt_str(params, "action")?
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "status".to_string())
        .to_lowercase();
    match action.as_str() {
        "status" => status(app, host_ref, session_id).await,
        "command" => run_command(app, host_ref, session_id, params).await,
        other => Err(AppError::InvalidInput(format!(
            "unknown action '{other}' (expected status or command)"
        ))),
    }
}

async fn status(app: &App, host_ref: &str, session_id: Option<&str>) -> Result<Value, AppError> {
    let output = app
        .exec_command_with_session(host_ref, session_id, STATUS_SCRIPT)
        .await?;
    if output.exit_code != 0 && output.stdout.trim().is_empty() {
        return Err(AppError::Internal(format!(
            "arthas status failed (exit {}): {}",
            output.exit_code,
            output.stderr.trim()
        )));
    }
    Ok(parse_status(&output.stdout))
}

fn split_sections(stdout: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    let mut current: Option<String> = None;
    let mut buf = String::new();
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("__SEC_") {
            if let Some(key) = rest.strip_suffix("__") {
                if let Some(prev) = current.take() {
                    map.insert(prev, buf.trim_end().to_string());
                }
                buf.clear();
                if key == "end" {
                    current = None;
                } else {
                    current = Some(key.to_string());
                }
                continue;
            }
        }
        if current.is_some() {
            buf.push_str(line);
            buf.push('\n');
        }
    }
    if let Some(prev) = current.take() {
        map.insert(prev, buf.trim_end().to_string());
    }
    map
}

pub(crate) fn parse_status(stdout: &str) -> Value {
    let sections = split_sections(stdout);

    let java_raw = sections.get("java").cloned().unwrap_or_default();
    let java_installed = !java_raw.trim().is_empty() && !java_raw.contains("JAVA_NOT_FOUND");
    let java_version = if java_installed {
        strip_ansi(java_raw.trim())
    } else {
        String::new()
    };

    let jps_raw = sections.get("jps").cloned().unwrap_or_default();
    let jps_available = !jps_raw.contains("JPS_NOT_FOUND");
    let jps_output: Vec<String> = if jps_available {
        jps_raw
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect()
    } else {
        Vec::new()
    };

    let mut java_processes = Vec::new();
    if let Some(procs) = sections.get("java_procs") {
        for line in procs.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let (pid, command) = match trimmed.split_once('\t') {
                Some((p, c)) => (p.trim(), c.trim()),
                None => match trimmed.split_once(char::is_whitespace) {
                    Some((p, c)) => (p.trim(), c.trim()),
                    None => continue,
                },
            };
            if pid.is_empty() {
                continue;
            }
            java_processes.push(json!({
                "pid": pid.parse::<u64>().ok().map(|n| json!(n)).unwrap_or_else(|| json!(pid)),
                "command": command,
            }));
        }
    }
    let arthas_running = java_processes.iter().any(|proc| {
        proc["command"]
            .as_str()
            .map(|c| c.to_lowercase().contains("arthas"))
            .unwrap_or(false)
    });

    let mut arthas_jars = Vec::new();
    if let Some(jars) = sections.get("arthas_jars") {
        for line in jars.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() && !arthas_jars.iter().any(|j| j == trimmed) {
                arthas_jars.push(trimmed.to_string());
            }
        }
    }

    json!({
        "action": "status",
        "java_installed": java_installed,
        "java_version": java_version,
        "jps_available": jps_available,
        "jps_output": jps_output,
        "java_processes": java_processes,
        "arthas_running": arthas_running,
        "arthas_jars": arthas_jars,
    })
}

async fn run_command(
    app: &App,
    host_ref: &str,
    session_id: Option<&str>,
    params: &Value,
) -> Result<Value, AppError> {
    let pid = param_u64(params, "pid")?.ok_or_else(|| {
        AppError::InvalidInput("missing required parameter 'pid' for action=command".into())
    })?;
    if pid == 0 {
        return Err(AppError::InvalidInput("pid must be greater than 0".into()));
    }
    let command = param_str_req(params, "command")?;
    let jar_param = param_opt_str(params, "jar")?.filter(|s| !s.trim().is_empty());

    let jar_init = match jar_param {
        Some(jar) => {
            let expr = sh_path_expr(&jar)?;
            format!(
                "arthas_boot_jar={expr}\nif [ ! -f \"$arthas_boot_jar\" ]; then echo \"arthas-boot.jar not found: $arthas_boot_jar\" >&2; exit 127; fi"
            )
        }
        None => "arthas_boot_jar=\"\"\nfor p in \"$HOME/arthas-boot.jar\" \"/opt/arthas/arthas-boot.jar\" \"/usr/local/arthas/arthas-boot.jar\" \"./arthas-boot.jar\" \"/tmp/arthas-boot.jar\"; do if [ -f \"$p\" ]; then arthas_boot_jar=\"$p\"; break; fi; done\nif [ -z \"$arthas_boot_jar\" ]; then echo 'arthas-boot.jar not found (upload it to ~/arthas-boot.jar or pass jar parameter)' >&2; exit 127; fi".to_string(),
    };
    let command_expr = sh_quote(&command)?;
    let script = format!(
        "{jar_init}\nexec java -jar \"$arthas_boot_jar\" -c {command_expr} {pid}"
    );
    let output = app
        .exec_command_with_session(host_ref, session_id, &script)
        .await?;
    Ok(json!({
        "action": "command",
        "pid": pid,
        "command": command,
        "exit_code": output.exit_code,
        // Keep ANSI escape sequences so the desktop can render Arthas colors.
        "stdout": output.stdout,
        "stderr": output.stderr,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_arthas_status() {
        let sample = r#"__SEC_java__
openjdk version "17.0.10" 2024-01-16
OpenJDK Runtime Environment (build 17.0.10+7-Ubuntu)
__SEC_jps__
1234 app.jar
__SEC_java_procs__
1234	/usr/bin/java -jar /opt/app.jar
__SEC_arthas_jars__
/home/ubuntu/arthas-boot.jar
__SEC_end__"#;
        let parsed = parse_status(sample);
        assert_eq!(parsed["java_installed"], true);
        assert_eq!(parsed["jps_available"], true);
        assert_eq!(parsed["java_processes"].as_array().unwrap().len(), 1);
        assert_eq!(parsed["java_processes"][0]["pid"], 1234);
        assert_eq!(parsed["java_processes"][0]["command"], "/usr/bin/java -jar /opt/app.jar");
        assert_eq!(parsed["arthas_running"], false);
        assert_eq!(parsed["arthas_jars"][0], "/home/ubuntu/arthas-boot.jar");
    }

    #[test]
    fn reports_missing_java() {
        let sample = r#"__SEC_java__
JAVA_NOT_FOUND
__SEC_jps__
JPS_NOT_FOUND
__SEC_java_procs__
__SEC_arthas_jars__
__SEC_end__"#;
        let parsed = parse_status(sample);
        assert_eq!(parsed["java_installed"], false);
        assert_eq!(parsed["jps_available"], false);
        assert_eq!(parsed["java_processes"].as_array().unwrap().len(), 0);
        assert_eq!(parsed["arthas_jars"].as_array().unwrap().len(), 0);
    }
}
