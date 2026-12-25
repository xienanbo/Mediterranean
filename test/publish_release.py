"""Publish a GitHub Release with the NSIS installer and updater manifest.

Generates `latest.json` (Tauri updater static manifest) and creates/updates the
GitHub release `v<version>` with:
  - Mediterranean_<version>_x64-setup.exe       (installer, bundles GUI + CLI)
  - Mediterranean_<version>_x64-setup.exe.sig   (updater signature)
  - Mediterranean_x64-setup.exe                 (stable alias for /releases/latest/download/)
  - latest.json                                 (updater endpoint payload)
  - mediterranean-cli-<version>-x64-windows.zip (standalone CLI binary)
  - mediterranean-cli-x64-windows.zip           (stable alias for /releases/latest/download/)
  - SHA256SUMS.txt                              (checksums for CLI zips + installers)

Usage:
  python3 test/publish_release.py                 # build + publish v<version>
  python3 test/publish_release.py --skip-build    # reuse existing bundle artifacts
  python3 test/publish_release.py --notes-file release-notes/v1.0.0.md
  python3 test/publish_release.py --draft

Requires: gh CLI logged in with repo permission.
"""

import argparse
import datetime
import json
import pathlib
import shutil
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "test"))
import build_installer  # noqa: E402
import package_cli  # noqa: E402

DEFAULT_REPO = "xienanbo/Mediterranean"
BUNDLE_DIR = build_installer.BUNDLE_DIR
BIN_DIR = ROOT / "bin"


def gh(*args, check=True, capture=False):
    cmd = ["gh", *args]
    print(">>", " ".join(cmd))
    return subprocess.run(cmd, check=check, text=True, capture_output=capture)


def release_exists(repo: str, tag: str) -> bool:
    proc = subprocess.run(
        ["gh", "release", "view", tag, "-R", repo, "--json", "tagName"],
        text=True,
        capture_output=True,
    )
    return proc.returncode == 0


def build_latest_json(repo: str, version: str, setup: pathlib.Path, sig: pathlib.Path, notes: str) -> pathlib.Path:
    signature = sig.read_text(encoding="utf-8").strip()
    tag = f"v{version}"
    url = f"https://github.com/{repo}/releases/download/{tag}/{setup.name}"
    manifest = {
        "version": version,
        "notes": notes,
        "pub_date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "platforms": {
            "windows-x86_64": {
                "signature": signature,
                "url": url,
            }
        },
    }
    out = BUNDLE_DIR / "latest.json"
    out.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    return out


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--version", default=None)
    parser.add_argument("--repo", default=DEFAULT_REPO)
    parser.add_argument("--skip-build", action="store_true")
    parser.add_argument("--notes", default=None)
    parser.add_argument("--notes-file", default=None)
    parser.add_argument("--draft", action="store_true")
    parser.add_argument("--allow-missing-sidecar", action="store_true")
    args = parser.parse_args()

    version = args.version or build_installer.app_version()
    if args.skip_build:
        setup, sig = build_installer.find_artifacts(version)
        portable = ROOT / "target" / "release" / "mediterranean-desktop.exe"
    else:
        version, setup, sig, portable = build_installer.build_installer(
            skip_sidecar=args.allow_missing_sidecar
        )
    if sig is None:
        raise SystemExit("missing updater signature (.sig); rebuild with TAURI_SIGNING_PRIVATE_KEY set")

    if args.notes_file:
        notes = pathlib.Path(args.notes_file).read_text(encoding="utf-8").strip()
    elif args.notes:
        notes = args.notes
    else:
        notes = (
            f"Mediterranean v{version}\n\n"
            "- 中文安装向导；默认安装到 D:\\Program Files\\Mediterranean（无 D 盘时 C:\\Program Files\\Mediterranean）\n"
            "- 启动时自动检测并更新到最新版本\n"
            "- 消息中心消息改为 SQLite 持久化并支持分页\n"
            "- 界面文档拆分：README / 产品理念 / 技术架构"
            if version == "1.0.0"
            else f"Mediterranean v{version}"
        )

    latest_json = build_latest_json(args.repo, version, setup, sig, notes)
    tag = f"v{version}"

    # Local deployment copy (bin/ is gitignored for exe files).
    if portable.exists():
        BIN_DIR.mkdir(exist_ok=True)
        dst = BIN_DIR / f"Mediterranean-{version}.exe"
        shutil.copy2(portable, dst)
        print("bin copy:", dst)

    notes_file = BUNDLE_DIR / f"release-notes-{tag}.md"
    notes_file.write_text(notes + "\n", encoding="utf-8")

    cli_pkg = package_cli.package(version, include_setup=True)

    assets = [
        str(setup),
        str(sig),
        str(latest_json),
        str(cli_pkg["zip"]),
        str(cli_pkg["stable_zip"]),
        str(cli_pkg["sums"]),
    ]
    if cli_pkg.get("stable_setup"):
        assets.append(str(cli_pkg["stable_setup"]))
    if release_exists(args.repo, tag):
        print(f"release {tag} exists, uploading assets with --clobber")
        gh("release", "upload", tag, *assets, "--clobber", "-R", args.repo)
    else:
        cmd = [
            "release", "create", tag, *assets,
            "-R", args.repo,
            "--title", f"Mediterranean {tag}",
            "--notes-file", str(notes_file),
            "--latest",
        ]
        if args.draft:
            cmd.append("--draft")
        gh(*cmd)

    print(f"published: https://github.com/{args.repo}/releases/tag/{tag}")
    print("updater manifest:", latest_json)


if __name__ == "__main__":
    main()
