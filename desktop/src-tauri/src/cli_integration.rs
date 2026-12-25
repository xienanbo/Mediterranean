//! Keep the standalone `mediterranean` CLI in sync with the desktop app.
//!
//! The NSIS installer bundles the CLI sidecar next to the desktop executable
//! and runs the same command once at install time. Running it again on every
//! desktop start covers self-updates, manually installed copies, and the case
//! where the installer ran under a different admin account. The CLI command is
//! idempotent: it only copies when the binary changed, keeps an already newer
//! standalone CLI, ensures `%LOCALAPPDATA%\Mediterranean\bin` is on the user
//! PATH, and refreshes the generated AI skill/rules when needed.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn sidecar_candidates(exe_dir: &Path) -> Vec<PathBuf> {
    if cfg!(windows) {
        vec![
            exe_dir.join("mediterranean.exe"),
            exe_dir.join("mediterranean-x86_64-pc-windows-msvc.exe"),
            exe_dir.join("mediterranean-aarch64-pc-windows-msvc.exe"),
        ]
    } else {
        vec![exe_dir.join("mediterranean")]
    }
}

/// Locate the CLI packaged alongside the desktop executable.
pub fn find_sidecar() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("resolve current executable: {e}"))?;
    let dir = exe
        .parent()
        .ok_or_else(|| "executable has no parent directory".to_string())?;
    sidecar_candidates(dir)
        .into_iter()
        .find(|candidate| candidate.is_file())
        .ok_or_else(|| format!("bundled CLI not found next to {}", exe.display()))
}

pub fn ensure_cli_installed() -> Result<(), String> {
    let sidecar = find_sidecar()?;
    let mut cmd = Command::new(&sidecar);
    cmd.args(["--json", "agent", "install", "--scope", "user"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: never flash a console window during GUI startup.
        cmd.creation_flags(0x0800_0000);
    }
    let output = cmd
        .output()
        .map_err(|e| format!("run {}: {e}", sidecar.display()))?;
    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "CLI install failed ({}): {}{}",
            output.status,
            stdout.trim(),
            stderr.trim()
        ));
    }
    Ok(())
}
