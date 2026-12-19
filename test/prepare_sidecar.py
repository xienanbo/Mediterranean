"""Build the release CLI and place it as Tauri sidecar with target triple suffix.

Run before `pnpm tauri build`:
    python3 test/prepare_sidecar.py
"""

import pathlib
import shutil
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent


def host_triple():
    out = subprocess.run(
        ["rustc", "-vV"], capture_output=True, text=True, check=True
    ).stdout
    for line in out.splitlines():
        if line.startswith("host:"):
            return line.split(":", 1)[1].strip()
    raise SystemExit("cannot determine rustc host triple")


def main():
    print("building CLI (release)...")
    subprocess.run(
        ["cargo", "build", "--release", "-p", "mediterranean-cli"],
        cwd=ROOT,
        check=True,
    )
    triple = host_triple()
    exe_suffix = ".exe" if sys.platform == "win32" else ""
    built = ROOT / "target" / "release" / f"mediterranean{exe_suffix}"
    if not built.exists():
        raise SystemExit(f"built CLI not found: {built}")

    sidecar_dir = ROOT / "desktop" / "src-tauri" / "binaries"
    sidecar_dir.mkdir(parents=True, exist_ok=True)
    sidecar = sidecar_dir / f"mediterranean-{triple}{exe_suffix}"
    shutil.copy2(built, sidecar)

    print("sidecar:", sidecar)


if __name__ == "__main__":
    main()
