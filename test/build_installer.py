"""Build the Windows NSIS installer and updater artifacts.

Steps:
  1. test/prepare_sidecar.py  -> build release CLI and copy it as Tauri sidecar
  2. pnpm tauri build         -> NSIS installer + .sig (updater artifacts enabled)

The updater signing key is read from TAURI_SIGNING_PRIVATE_KEY (path or
content). When unset, ~/.tauri/mediterranean.key is used if present.

Run: python3 test/build_installer.py
"""

import json
import os
import pathlib
import shutil
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
DESKTOP = ROOT / "desktop"
TAURI_CONF = DESKTOP / "src-tauri" / "tauri.conf.json"
BUNDLE_DIR = ROOT / "target" / "release" / "bundle" / "nsis"
DEFAULT_KEY = pathlib.Path.home() / ".tauri" / "mediterranean.key"


def app_version() -> str:
    return json.loads(TAURI_CONF.read_text(encoding="utf-8"))["version"]


def pnpm_executable() -> str:
    if os.name == "nt":
        found = shutil.which("pnpm.cmd") or shutil.which("pnpm.exe")
        if found:
            return found
    return "pnpm"


def build_env() -> dict:
    env = os.environ.copy()
    if not env.get("TAURI_SIGNING_PRIVATE_KEY"):
        if DEFAULT_KEY.exists():
            env["TAURI_SIGNING_PRIVATE_KEY"] = str(DEFAULT_KEY)
        else:
            raise SystemExit(
                "TAURI_SIGNING_PRIVATE_KEY is not set and "
                f"{DEFAULT_KEY} does not exist.\n"
                "Generate a key first: pnpm tauri signer generate -w ~/.tauri/mediterranean.key"
            )
    env.setdefault("TAURI_SIGNING_PRIVATE_KEY_PASSWORD", "")
    return env


def run(cmd, cwd=None, env=None):
    print(">>", " ".join(str(c) for c in cmd))
    subprocess.run(cmd, cwd=cwd, env=env, check=True)


def find_artifacts(version: str):
    setup = BUNDLE_DIR / f"Mediterranean_{version}_x64-setup.exe"
    if not setup.exists():
        candidates = sorted(BUNDLE_DIR.glob("Mediterranean_*_x64-setup.exe"))
        if not candidates:
            raise SystemExit(f"NSIS installer not found under {BUNDLE_DIR}")
        setup = max(candidates, key=lambda p: p.stat().st_mtime)
    sig = setup.with_name(setup.name + ".sig")
    return setup, sig if sig.exists() else None


def build_installer(skip_sidecar: bool = False):
    version = app_version()
    if not skip_sidecar:
        run([sys.executable, str(ROOT / "test" / "prepare_sidecar.py")], cwd=ROOT)
    run([pnpm_executable(), "tauri", "build"], cwd=DESKTOP, env=build_env())
    setup, sig = find_artifacts(version)
    portable = ROOT / "target" / "release" / "mediterranean-desktop.exe"
    print("version:", version)
    print("setup:", setup)
    print("signature:", sig if sig else "MISSING (.sig)")
    print("portable:", portable if portable.exists() else "MISSING")
    return version, setup, sig, portable


if __name__ == "__main__":
    build_installer()
