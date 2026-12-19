"""Copy the release desktop binary to bin/ and create a Desktop shortcut.

Run: python3 test/make_desktop_shortcut.py
Requires: Windows + pywin32 (win32com).
"""

import os
import pathlib
import shutil
import sys
from ctypes import windll

import win32com.client

ROOT = pathlib.Path(__file__).resolve().parent.parent


def desktop_dir():
    buf = windll.shell32.SHGetFolderPathW
    # CSIDL_DESKTOPDIRECTORY = 0x10
    path = windll.shell32.SHGetFolderPathW(None, 0x10, None, 0, None)
    return path


def main():
    if os.name != "nt":
        raise SystemExit("This script only supports Windows")

    src = ROOT / "target" / "release" / "mediterranean-desktop.exe"
    if not src.exists():
        raise SystemExit(f"release binary not found: {src} (run: cd desktop && pnpm tauri build --no-bundle)")
    bin_dir = ROOT / "bin"
    bin_dir.mkdir(exist_ok=True)
    import json

    version = json.loads(
        (ROOT / "desktop" / "src-tauri" / "tauri.conf.json").read_text(encoding="utf-8")
    )["version"]
    dst = bin_dir / f"Mediterranean-{version}.exe"
    shutil.copy2(src, dst)

    icon_src = ROOT / "desktop" / "src-tauri" / "icons" / "icon.ico"
    icon_dst = bin_dir / "Mediterranean.ico"
    shutil.copy2(icon_src, icon_dst)

    # Resolve the real Desktop folder (handles OneDrive redirection).
    import winreg

    key = winreg.OpenKey(
        winreg.HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders",
    )
    desktop, _ = winreg.QueryValueEx(key, "Desktop")
    desktop = os.path.expandvars(desktop)
    lnk_path = pathlib.Path(desktop) / "Mediterranean.lnk"

    shell = win32com.client.Dispatch("WScript.Shell")
    lnk = shell.CreateShortcut(str(lnk_path))
    lnk.TargetPath = str(dst)
    lnk.WorkingDirectory = str(bin_dir)
    lnk.IconLocation = f"{icon_dst},0"
    lnk.Description = "Mediterranean Ops Workbench"
    lnk.Save()

    print("shortcut:", lnk_path)
    print("target:", dst)
    print("exists:", lnk_path.exists())


if __name__ == "__main__":
    sys.exit(main())
