"""Package the standalone Windows CLI binary for GitHub Releases.

Creates:
  dist/mediterranean-cli-<version>-x64-windows.zip   (contains mediterranean.exe)
  dist/mediterranean-cli-x64-windows.zip             (stable alias for /releases/latest/download/)
  dist/Mediterranean_x64-setup.exe                   (stable installer alias, with --include-setup)
  dist/SHA256SUMS.txt                                (sha256 of the zips and installer aliases)
"""

import argparse
import hashlib
import json
import pathlib
import sys
import zipfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
TAURI_CONF = ROOT / "desktop" / "src-tauri" / "tauri.conf.json"
BUNDLE_DIR = ROOT / "target" / "release" / "bundle" / "nsis"


def app_version() -> str:
    return json.loads(TAURI_CONF.read_text(encoding="utf-8"))["version"]


def sha256(path: pathlib.Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def package(version: str, include_setup: bool = False, out_dir: pathlib.Path | None = None) -> dict:
    out = pathlib.Path(out_dir) if out_dir else ROOT / "dist"
    out.mkdir(parents=True, exist_ok=True)
    exe_name = "mediterranean.exe" if sys.platform == "win32" else "mediterranean"
    exe = ROOT / "target" / "release" / exe_name
    if not exe.exists():
        raise SystemExit(f"release CLI binary not found: {exe} (run `cargo build --release -p mediterranean-cli`)")

    zip_name = f"mediterranean-cli-{version}-x64-windows.zip"
    zip_path = out / zip_name
    with zipfile.ZipFile(zip_path, "w", zipfile.ZIP_DEFLATED) as zf:
        zf.write(exe, arcname="mediterranean.exe")

    stable_name = "mediterranean-cli-x64-windows.zip"
    stable_path = out / stable_name
    if stable_path != zip_path:
        stable_path.write_bytes(zip_path.read_bytes())

    zip_digest = sha256(zip_path)
    entries = [(zip_digest, zip_name)]
    if stable_name != zip_name:
        entries.append((sha256(stable_path), stable_name))
    stable_setup = None
    if include_setup:
        setup = BUNDLE_DIR / f"Mediterranean_{version}_x64-setup.exe"
        if setup.exists():
            entries.append((sha256(setup), setup.name))
            stable_setup = out / "Mediterranean_x64-setup.exe"
            stable_setup.write_bytes(setup.read_bytes())
            entries.append((sha256(stable_setup), stable_setup.name))
        else:
            print(f"warning: installer not found, skipping checksum entry: {setup}")

    sums = out / "SHA256SUMS.txt"
    sums.write_text(
        "".join(f"{digest}  {name}\n" for digest, name in entries),
        encoding="utf-8",
        newline="\n",
    )
    print("cli package:", zip_path)
    print("stable zip: ", stable_path)
    if stable_setup:
        print("stable setup:", stable_setup)
    print("checksums:  ", sums)
    return {
        "zip": zip_path,
        "stable_zip": stable_path,
        "stable_setup": stable_setup,
        "sums": sums,
        "entries": entries,
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--version", default=None)
    parser.add_argument("--out-dir", default=None)
    parser.add_argument("--include-setup", action="store_true")
    args = parser.parse_args()
    package(args.version or app_version(), args.include_setup, args.out_dir)


if __name__ == "__main__":
    main()
