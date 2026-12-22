use std::collections::BTreeMap;
use std::time::Instant;

use domain::ModuleInfo;
use serde_json::{Value, json};

use super::module_param;
use crate::{App, AppError};

pub fn info() -> ModuleInfo {
    ModuleInfo {
        name: "runtime-snapshot".to_string(),
        description: "主机实时快照：CPU/内存/磁盘 IO/网络速率、TCP 连接句柄与当前连接对端流量（只读，约 1 秒采样）".to_string(),
        risk: "low".to_string(),
        params: vec![module_param("none", "无需参数", false, None, Some("{}"))],
        notes: vec![
            "只读采集：/proc/stat、/proc/meminfo、/proc/diskstats、/proc/net/*、ss -Htinp；需要主机允许读取 /proc 与 ss"
                .to_string(),
        ],
    }
}

/// Read-only script: sample counters, sleep 1s, sample again. Raw data is
/// parsed in Rust so the remote side only needs cat/sleep/ss.
pub(crate) const SCRIPT: &str = r#"echo '__SEC_stat1__'
cat /proc/stat 2>/dev/null | head -n 1
echo '__SEC_meminfo__'
cat /proc/meminfo 2>/dev/null | head -n 5
echo '__SEC_sockstat__'
cat /proc/net/sockstat 2>/dev/null
echo '__SEC_disk1__'
cat /proc/diskstats 2>/dev/null
echo '__SEC_netdev1__'
cat /proc/net/dev 2>/dev/null
echo '__SEC_ss1__'
ss -Htinp state established 2>/dev/null || ss -Htin state established 2>/dev/null || true
sleep 1
echo '__SEC_stat2__'
cat /proc/stat 2>/dev/null | head -n 1
echo '__SEC_disk2__'
cat /proc/diskstats 2>/dev/null
echo '__SEC_netdev2__'
cat /proc/net/dev 2>/dev/null
echo '__SEC_ss2__'
ss -Htinp state established 2>/dev/null || ss -Htin state established 2>/dev/null || true
echo '__SEC_end__'"#;

pub async fn run(app: &App, host_ref: &str, session_id: Option<&str>) -> Result<Value, AppError> {
    let started = Instant::now();
    let output = app
        .exec_command_with_session(host_ref, session_id, SCRIPT)
        .await?;
    let elapsed = started.elapsed().as_secs_f64().max(0.2);
    if output.exit_code != 0 && output.stdout.trim().is_empty() {
        return Err(AppError::Internal(format!(
            "runtime-snapshot failed (exit {}): {}",
            output.exit_code,
            output.stderr.trim()
        )));
    }
    Ok(parse_runtime(&output.stdout, elapsed))
}

fn split_sections(stdout: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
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

fn parse_cpu_stat(section: &str) -> Option<(u64, u64)> {
    let line = section
        .lines()
        .find(|line| line.trim_start().starts_with("cpu "))?;
    let nums: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .filter_map(|value| value.parse::<u64>().ok())
        .collect();
    if nums.len() < 4 {
        return None;
    }
    let total: u64 = nums.iter().take(8).sum();
    let idle = nums.get(3).copied().unwrap_or(0) + nums.get(4).copied().unwrap_or(0);
    Some((total.saturating_sub(idle), total))
}

fn parse_meminfo(section: &str) -> (Option<u64>, Option<u64>) {
    let mut total = None;
    let mut available = None;
    for line in section.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let kb = rest
            .trim()
            .split_whitespace()
            .next()
            .and_then(|v| v.parse::<u64>().ok());
        match key.trim() {
            "MemTotal" => total = kb,
            "MemAvailable" => available = kb,
            _ => {}
        }
    }
    (total, available)
}

fn parse_sockstat_sockets(section: &str) -> Option<u64> {
    for line in section.lines() {
        if let Some(rest) = line.strip_prefix("sockets:") {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            for pair in parts.windows(2) {
                if pair[0] == "used" {
                    return pair[1].parse::<u64>().ok();
                }
            }
        }
    }
    None
}

fn is_whole_disk(name: &str) -> bool {
    if name.starts_with("sd") || name.starts_with("vd") || name.starts_with("xvd") {
        return !name
            .chars()
            .last()
            .map(|c| c.is_ascii_digit())
            .unwrap_or(false);
    }
    if name.starts_with("nvme") || name.starts_with("mmcblk") {
        return !name.contains('p');
    }
    false
}

fn parse_disk_sectors(section: &str) -> (u64, u64) {
    let mut read = 0u64;
    let mut written = 0u64;
    for line in section.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 10 {
            continue;
        }
        let name = fields[2];
        if !is_whole_disk(name) {
            continue;
        }
        read += fields[5].parse::<u64>().unwrap_or(0);
        written += fields[9].parse::<u64>().unwrap_or(0);
    }
    (read, written)
}

fn parse_netdev(section: &str) -> (u64, u64) {
    let mut rx = 0u64;
    let mut tx = 0u64;
    for line in section.lines() {
        let Some((iface, rest)) = line.split_once(':') else {
            continue;
        };
        let iface = iface.trim();
        if iface.is_empty() || iface == "lo" || iface == "Inter-|" || iface == "face" {
            continue;
        }
        let fields: Vec<&str> = rest.split_whitespace().collect();
        if fields.len() >= 9 {
            rx += fields[0].parse::<u64>().unwrap_or(0);
            tx += fields[8].parse::<u64>().unwrap_or(0);
        }
    }
    (rx, tx)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SsSocket {
    local: String,
    peer: String,
    process: Option<String>,
    pid: Option<u32>,
    bytes_sent: u64,
    bytes_received: u64,
}

fn value_after<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let idx = text.find(key)?;
    Some(&text[idx + key.len()..])
}

fn parse_u64_after(text: &str, key: &str) -> Option<u64> {
    let rest = value_after(text, key)?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse().ok()
    }
}

fn parse_users(detail: &str) -> (Option<String>, Option<u32>) {
    let Some(idx) = detail.find("users:((") else {
        return (None, None);
    };
    let rest = &detail[idx + "users:((".len()..];
    let process = rest
        .strip_prefix('"')
        .and_then(|r| r.find('"').map(|end| r[..end].to_string()))
        .filter(|name| !name.is_empty());
    let pid = parse_u64_after(rest, "pid=").map(|value| value as u32);
    (process, pid)
}

fn parse_ss(text: &str) -> Vec<SsSocket> {
    let mut out = Vec::new();
    let mut current: Option<(String, String, String)> = None;
    let flush = |current: &mut Option<(String, String, String)>, out: &mut Vec<SsSocket>| {
        if let Some((local, peer, detail)) = current.take() {
            let (process, pid) = parse_users(&detail);
            out.push(SsSocket {
                local,
                peer,
                process,
                pid,
                bytes_sent: parse_u64_after(&detail, "bytes_sent:").unwrap_or(0),
                bytes_received: parse_u64_after(&detail, "bytes_received:").unwrap_or(0),
            });
        }
    };
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let continuation = raw.starts_with(char::is_whitespace);
        let fields: Vec<&str> = line.split_whitespace().collect();
        let mut socket_line: Option<(String, String, String)> = None;
        if !continuation {
            if fields.len() >= 5
                && fields[0].chars().all(|c| c.is_ascii_uppercase())
                && fields[1].parse::<u64>().is_ok()
                && fields[2].parse::<u64>().is_ok()
            {
                // `ss -Htn` (without state filter) keeps the leading state column.
                socket_line = Some((
                    fields[3].to_string(),
                    fields[4].to_string(),
                    fields[5..].join(" "),
                ));
            } else if fields.len() >= 4
                && fields[0].parse::<u64>().is_ok()
                && fields[1].parse::<u64>().is_ok()
            {
                // `ss -Htn state established` omits the state column: Recv-Q Send-Q Local Peer.
                socket_line = Some((
                    fields[2].to_string(),
                    fields[3].to_string(),
                    fields[4..].join(" "),
                ));
            }
        }
        if let Some((local, peer, detail)) = socket_line {
            flush(&mut current, &mut out);
            current = Some((local, peer, detail));
        } else if let Some((_, _, detail)) = current.as_mut() {
            if !detail.is_empty() {
                detail.push(' ');
            }
            detail.push_str(line);
        }
    }
    flush(&mut current, &mut out);
    out
}

pub fn parse_runtime(stdout: &str, elapsed: f64) -> Value {
    let sections = split_sections(stdout);
    let elapsed = if elapsed > 0.05 { elapsed } else { 1.0 };

    let cpu_percent = match (
        sections.get("stat1").and_then(|s| parse_cpu_stat(s)),
        sections.get("stat2").and_then(|s| parse_cpu_stat(s)),
    ) {
        (Some((busy1, total1)), Some((busy2, total2))) if total2 > total1 => {
            let busy = busy2.saturating_sub(busy1) as f64;
            let total = (total2 - total1) as f64;
            Some(((busy / total) * 100.0 * 100.0).round() / 100.0)
        }
        _ => None,
    };

    let (mem_total, mem_available) = sections
        .get("meminfo")
        .map(|s| parse_meminfo(s))
        .unwrap_or((None, None));
    let mem_used = match (mem_total, mem_available) {
        (Some(total), Some(available)) => Some(total.saturating_sub(available)),
        _ => None,
    };
    let mem_percent = match (mem_total, mem_available) {
        (Some(total), Some(available)) if total > 0 => {
            Some((((total - available) as f64 / total as f64) * 100.0 * 100.0).round() / 100.0)
        }
        _ => None,
    };

    let (read_sectors1, write_sectors1) = sections
        .get("disk1")
        .map(|s| parse_disk_sectors(s))
        .unwrap_or((0, 0));
    let (read_sectors2, write_sectors2) = sections
        .get("disk2")
        .map(|s| parse_disk_sectors(s))
        .unwrap_or((0, 0));
    let disk_read_bps = read_sectors2.saturating_sub(read_sectors1) as f64 * 512.0 / elapsed;
    let disk_write_bps = write_sectors2.saturating_sub(write_sectors1) as f64 * 512.0 / elapsed;

    let (rx1, tx1) = sections
        .get("netdev1")
        .map(|s| parse_netdev(s))
        .unwrap_or((0, 0));
    let (rx2, tx2) = sections
        .get("netdev2")
        .map(|s| parse_netdev(s))
        .unwrap_or((0, 0));
    let net_rx_bps = rx2.saturating_sub(rx1) as f64 / elapsed;
    let net_tx_bps = tx2.saturating_sub(tx1) as f64 / elapsed;

    let ss1 = sections.get("ss1").map(|s| parse_ss(s)).unwrap_or_default();
    let ss2 = sections.get("ss2").map(|s| parse_ss(s)).unwrap_or_default();
    let previous: BTreeMap<(String, String), (u64, u64)> = ss1
        .iter()
        .map(|s| {
            (
                (s.local.clone(), s.peer.clone()),
                (s.bytes_sent, s.bytes_received),
            )
        })
        .collect();
    let mut sockets: Vec<SsSocket> = ss2;
    sockets.sort_by(|a, b| a.peer.cmp(&b.peer).then_with(|| a.local.cmp(&b.local)));
    let sockets_json: Vec<Value> = sockets
        .iter()
        .map(|sock| {
            let (tx_bps, rx_bps) = match previous.get(&(sock.local.clone(), sock.peer.clone())) {
                Some((prev_sent, prev_recv))
                    if sock.bytes_sent >= *prev_sent && sock.bytes_received >= *prev_recv =>
                {
                    (
                        (sock.bytes_sent - *prev_sent) as f64 / elapsed,
                        (sock.bytes_received - *prev_recv) as f64 / elapsed,
                    )
                }
                _ => (0.0, 0.0),
            };
            json!({
                "local": sock.local,
                "peer": sock.peer,
                "process": sock.process,
                "pid": sock.pid,
                "bytes_sent": sock.bytes_sent,
                "bytes_received": sock.bytes_received,
                "tx_bps": tx_bps.round(),
                "rx_bps": rx_bps.round(),
            })
        })
        .collect();
    let connections = sockets.len() as u64;
    let sockets_used = sections
        .get("sockstat")
        .and_then(|s| parse_sockstat_sockets(s));

    json!({
        "cpu_percent": cpu_percent,
        "memory": {
            "total_kb": mem_total,
            "available_kb": mem_available,
            "used_kb": mem_used,
            "used_percent": mem_percent,
        },
        "connections": connections,
        "sockets_used": sockets_used,
        "disk_read_bytes_per_sec": disk_read_bps.round(),
        "disk_write_bytes_per_sec": disk_write_bps.round(),
        "net_rx_bytes_per_sec": net_rx_bps.round(),
        "net_tx_bytes_per_sec": net_tx_bps.round(),
        "sockets": sockets_json,
        "elapsed_seconds": elapsed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_runtime_snapshot_and_socket_rates() {
        let sample = r#"__SEC_stat1__
cpu  100 0 100 800 100 0 0 0 0 0
__SEC_meminfo__
MemTotal:        8000000 kB
MemFree:         2000000 kB
MemAvailable:    5000000 kB
__SEC_sockstat__
sockets: used 42
TCP: inuse 5 orphan 0 tw 0 alloc 8 mem 1
__SEC_disk1__
 8 0 sda 10 0 1000 0 20 0 2000 0 0 0 0
 8 1 sda1 10 0 1000 0 20 0 2000 0 0 0 0
__SEC_netdev1__
Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo: 1000 0 0 0 0 0 0 0 1000 0 0 0 0 0 0 0
  eth0: 10000 0 0 0 0 0 0 0 20000 0 0 0 0 0 0 0
__SEC_ss1__
0 0 10.0.0.5:40000 10.0.0.6:8080 users:(("java",pid=123,fd=7))
	 cubic bytes_sent:1000 bytes_acked:1000 bytes_received:2000 segs_out:10
ESTAB 0 0 10.0.0.5:22 10.0.0.9:50000
	 cubic bytes_sent:50 bytes_received:60
__SEC_stat2__
cpu  200 0 200 1300 100 0 0 0 0 0
__SEC_disk2__
 8 0 sda 12 0 1200 0 20 0 2600 0 0 0 0
 8 1 sda1 12 0 1200 0 20 0 2600 0 0 0 0
__SEC_netdev2__
Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo: 1000 0 0 0 0 0 0 0 1000 0 0 0 0 0 0 0
  eth0: 12000 0 0 0 0 0 0 0 25000 0 0 0 0 0 0 0
__SEC_ss2__
0 0 10.0.0.5:40000 10.0.0.6:8080 users:(("java",pid=123,fd=7))
	 cubic bytes_sent:3000 bytes_acked:3000 bytes_received:4000 segs_out:20
ESTAB 0 0 10.0.0.5:22 10.0.0.9:50000
	 cubic bytes_sent:50 bytes_received:60
__SEC_end__"#;
        let parsed = parse_runtime(sample, 1.0);
        assert_eq!(parsed["cpu_percent"], 28.57);
        assert_eq!(parsed["memory"]["used_percent"], 37.5);
        assert_eq!(parsed["connections"], 2);
        assert_eq!(parsed["sockets_used"], 42);
        // whole disk only (sda1 ignored): 200 sectors * 512
        assert_eq!(parsed["disk_read_bytes_per_sec"], 102400.0);
        assert_eq!(parsed["disk_write_bytes_per_sec"], 307200.0);
        assert_eq!(parsed["net_rx_bytes_per_sec"], 2000.0);
        assert_eq!(parsed["net_tx_bytes_per_sec"], 5000.0);
        let sockets = parsed["sockets"].as_array().unwrap();
        let app = sockets
            .iter()
            .find(|s| s["peer"] == "10.0.0.6:8080")
            .unwrap();
        assert_eq!(app["process"], "java");
        assert_eq!(app["pid"], 123);
        assert_eq!(app["tx_bps"], 2000.0);
        assert_eq!(app["rx_bps"], 2000.0);
    }
}
