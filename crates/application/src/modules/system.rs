use std::collections::HashMap;

use domain::ModuleInfo;
use serde_json::{Value, json};

use super::{module_param, split_fields};
use crate::{App, AppError};

pub fn info() -> ModuleInfo {
    ModuleInfo {
        name: "system-overview".to_string(),
        description: "主机系统概览：主机名、内核、运行时间、负载、CPU 核数、内存、磁盘、CPU 占用前 10 进程、监听端口".to_string(),
        risk: "low".to_string(),
        params: vec![module_param(
            "none",
            "无需参数",
            false,
            None,
            Some("{}"),
        )],
        notes: vec!["只读采集：/proc、df、ps、ss（或 netstat）；无需确认".to_string()],
    }
}

const SCRIPT: &str = r#"echo '__SEC_hostname__'
hostname 2>/dev/null || cat /etc/hostname 2>/dev/null
echo '__SEC_uname__'
uname -srm 2>/dev/null
echo '__SEC_uptime__'
cat /proc/uptime 2>/dev/null
echo '__SEC_loadavg__'
cat /proc/loadavg 2>/dev/null
echo '__SEC_cpu__'
nproc 2>/dev/null || grep -c '^processor' /proc/cpuinfo 2>/dev/null
echo '__SEC_meminfo__'
head -n 5 /proc/meminfo 2>/dev/null
echo '__SEC_df__'
df -Pk 2>/dev/null
echo '__SEC_ps__'
ps -eo user,pid,pcpu,pmem,args --sort=-pcpu --no-headers 2>/dev/null | head -n 10
echo '__SEC_ports__'
(ss -lntp 2>/dev/null || netstat -lntp 2>/dev/null) | head -n 40
echo '__SEC_end__'"#;

pub async fn run(app: &App, host_ref: &str, session_id: Option<&str>) -> Result<Value, AppError> {
    let output = app
        .exec_command_with_session(host_ref, session_id, SCRIPT)
        .await?;
    if output.exit_code != 0 && output.stdout.trim().is_empty() {
        return Err(AppError::Internal(format!(
            "system-overview failed (exit {}): {}",
            output.exit_code,
            output.stderr.trim()
        )));
    }
    Ok(parse_overview(&output.stdout))
}

fn split_sections(stdout: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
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

fn parse_kb_line(line: &str) -> Option<(String, u64)> {
    let (key, rest) = line.split_once(':')?;
    let value = rest.trim().split_whitespace().next()?.parse::<u64>().ok()?;
    Some((key.trim().to_string(), value))
}

pub(crate) fn parse_overview(stdout: &str) -> Value {
    let sections = split_sections(stdout);

    let hostname = sections.get("hostname").cloned().unwrap_or_default().trim().to_string();
    let kernel = sections.get("uname").cloned().unwrap_or_default().trim().to_string();
    let uptime_seconds = sections
        .get("uptime")
        .and_then(|s| s.split_whitespace().next())
        .and_then(|s| s.parse::<f64>().ok());
    let loadavg = sections.get("loadavg").cloned().unwrap_or_default().trim().to_string();
    let cpu_count = sections
        .get("cpu")
        .and_then(|s| s.trim().parse::<u64>().ok());

    let mut memory = serde_json::Map::new();
    if let Some(meminfo) = sections.get("meminfo") {
        for line in meminfo.lines() {
            if let Some((key, kb)) = parse_kb_line(line) {
                let field = match key.as_str() {
                    "MemTotal" => Some("total_kb"),
                    "MemFree" => Some("free_kb"),
                    "MemAvailable" => Some("available_kb"),
                    "Buffers" => Some("buffers_kb"),
                    "Cached" => Some("cached_kb"),
                    _ => None,
                };
                if let Some(name) = field {
                    memory.insert(name.to_string(), json!(kb));
                }
            }
        }
    }

    let mut disks = Vec::new();
    if let Some(df) = sections.get("df") {
        for line in df.lines().skip(1) {
            if let Some((fields, mount)) = split_fields(line, 5) {
                let size_kb = fields[1].parse::<u64>().ok();
                let used_kb = fields[2].parse::<u64>().ok();
                let avail_kb = fields[3].parse::<u64>().ok();
                disks.push(json!({
                    "filesystem": fields[0],
                    "size_kb": size_kb,
                    "used_kb": used_kb,
                    "available_kb": avail_kb,
                    "use_percent": fields[4],
                    "mount": mount,
                }));
            }
        }
    }

    let mut top_processes = Vec::new();
    if let Some(ps) = sections.get("ps") {
        for line in ps.lines() {
            if let Some((fields, command)) = split_fields(line, 4) {
                top_processes.push(json!({
                    "user": fields[0],
                    "pid": fields[1],
                    "cpu_percent": fields[2],
                    "mem_percent": fields[3],
                    "command": command,
                }));
            }
        }
    }

    let listening_ports: Vec<String> = sections
        .get("ports")
        .map(|s| {
            s.lines()
                .map(|l| l.trim().to_string())
                .filter(|l| {
                    !l.is_empty()
                        && !l.starts_with("State")
                        && !l.starts_with("Netid")
                        && !l.starts_with("Active")
                        && !l.starts_with("Proto")
                })
                .collect()
        })
        .unwrap_or_default();

    json!({
        "hostname": hostname,
        "kernel": kernel,
        "uptime_seconds": uptime_seconds,
        "loadavg": loadavg,
        "cpu_count": cpu_count,
        "memory": Value::Object(memory),
        "disks": disks,
        "top_processes": top_processes,
        "listening_ports": listening_ports,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_overview_sections() {
        let sample = r#"__SEC_hostname__
web-1
__SEC_uname__
Linux 6.6.0 x86_64
__SEC_uptime__
12345.67 999.00
__SEC_loadavg__
0.10 0.20 0.30 1/200 1234
__SEC_cpu__
4
__SEC_meminfo__
MemTotal:        8000000 kB
MemFree:         2000000 kB
MemAvailable:    5000000 kB
Buffers:          100000 kB
Cached:          1200000 kB
__SEC_df__
Filesystem     1024-blocks    Used Available Capacity Mounted on
/dev/sda1        100000000 20000000  80000000      20% /
tmpfs              1000000        0   1000000       0% /run
__SEC_ps__
root         1234  5.0  2.5 /usr/bin/java -jar app.jar
ubuntu       5678  1.0  0.5 /usr/bin/bash
__SEC_ports__
LISTEN 0 4096 0.0.0.0:22 0.0.0.0:*
LISTEN 0 4096 127.0.0.1:8080 0.0.0.0:*
__SEC_end__"#;
        let parsed = parse_overview(sample);
        assert_eq!(parsed["hostname"], "web-1");
        assert_eq!(parsed["kernel"], "Linux 6.6.0 x86_64");
        assert_eq!(parsed["uptime_seconds"], 12345.67);
        assert_eq!(parsed["cpu_count"], 4);
        assert_eq!(parsed["memory"]["total_kb"], 8000000);
        assert_eq!(parsed["memory"]["available_kb"], 5000000);
        assert_eq!(parsed["disks"][0]["mount"], "/");
        assert_eq!(parsed["disks"][0]["use_percent"], "20%");
        assert_eq!(parsed["top_processes"][0]["command"], "/usr/bin/java -jar app.jar");
        assert_eq!(parsed["listening_ports"].as_array().unwrap().len(), 2);
    }
}
