"""End-to-end smoke test for the Mediterranean CLI.

Starts a local paramiko SSH mock server, drives the CLI against a temp data
directory and asserts policy, vault, host and SSH behaviors.

Run: python3 test/smoke_cli.py
Requires: paramiko (python), built CLI binary (cargo build -p mediterranean-cli).
"""

import base64
import datetime
import hashlib
import hmac
import json
import os
import pathlib
import shutil
import sqlite3
import stat
import subprocess
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

ROOT = pathlib.Path(__file__).resolve().parent.parent
DATA = ROOT / "test" / "tmp" / "smoke-data"
KEY_DIR = ROOT / "test" / "tmp" / "smoke-key"
KEY_FILE = KEY_DIR / "id_ed25519"
PORT = 2222
MOCK_SERVER = ROOT / "test" / "ssh_mock_server.py"


class Capture:
    def __init__(self):
        self.lock = threading.Lock()
        self.records = []

    def add(self, path, headers, body):
        with self.lock:
            self.records.append({"path": path, "headers": headers, "body": body})

    def requests_for(self, path):
        with self.lock:
            return [r for r in self.records if r["path"] == path]


JENKINS_USER = "ci"
JENKINS_TOKEN = "secret-token"
JENKINS_COMMIT_SHA = ""


class CaptureHandler(BaseHTTPRequestHandler):
    capture = None
    jenkins_requests = []

    def send_json(self, payload, extra_headers=None):
        body = json.dumps(payload).encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        for key, value in (extra_headers or {}).items():
            self.send_header(key, value)
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        parsed = urlparse(self.path)
        if not parsed.path.startswith("/jenkins"):
            self.send_response(404)
            self.end_headers()
            return
        auth = self.headers.get("Authorization", "")
        expected = "Basic " + base64.b64encode(f"{JENKINS_USER}:{JENKINS_TOKEN}".encode()).decode()
        if auth != expected:
            self.send_response(401)
            self.end_headers()
            return
        self.jenkins_requests.append(parsed.path)
        tree = parse_qs(parsed.query).get("tree", [""])[0]
        ts = 1700000000000
        job_base = "http://127.0.0.1:18080/jenkins/job/"
        if parsed.path == "/jenkins/api/json":
            if "mode,nodeName" in tree:
                self.send_json({"mode": "NORMAL", "nodeName": ""}, {"X-Jenkins": "2.440.1"})
                return
            self.send_json({
                "jobs": [
                    {
                        "name": "gateway-dev", "fullName": "gateway-dev",
                        "url": job_base + "gateway-dev/", "color": "blue",
                        "lastBuild": {"number": 78, "result": "SUCCESS", "timestamp": ts, "duration": 72000},
                        "lastSuccessfulBuild": {"number": 78, "result": "SUCCESS", "timestamp": ts, "duration": 72000},
                        "lastFailedBuild": {"number": 77, "result": "FAILURE", "timestamp": ts - 1000, "duration": 60000},
                    },
                    {
                        "name": "gateway-test", "fullName": "gateway-test",
                        "url": job_base + "gateway-test/", "color": "blue",
                        "lastSuccessfulBuild": {"number": 56, "result": "SUCCESS", "timestamp": ts, "duration": 83000},
                    },
                ]
            })
            return
        if parsed.path == "/jenkins/job/gateway-dev/api/json":
            commit = JENKINS_COMMIT_SHA
            self.send_json({
                "builds": [
                    {
                        "number": 78, "result": "SUCCESS", "building": False,
                        "timestamp": ts, "duration": 72000,
                        "url": job_base + "gateway-dev/78/",
                        "actions": [
                            {"parameters": [{"name": "BRANCH", "value": "main"}]},
                            {"lastBuiltRevision": {"SHA1": commit, "branch": [{"name": "refs/remotes/origin/main"}]}},
                            {"causes": [{"userName": "alice"}]},
                        ],
                        "changeSet": {"items": [{"commitId": commit, "author": {"fullName": "Alice"}, "msg": "release"}]},
                    },
                    {
                        "number": 77, "result": "FAILURE", "building": False,
                        "timestamp": ts - 1000, "duration": 60000,
                        "url": job_base + "gateway-dev/77/",
                        "actions": [],
                        "changeSet": {"items": []},
                    },
                ]
            })
            return
        if parsed.path == "/jenkins/job/gateway-dev/78/api/json":
            commit = JENKINS_COMMIT_SHA
            self.send_json({
                "number": 78, "result": "SUCCESS", "building": False,
                "timestamp": ts, "duration": 72000,
                "url": job_base + "gateway-dev/78/",
                "actions": [
                    {"parameters": [{"name": "BRANCH", "value": "main"}]},
                    {"lastBuiltRevision": {"SHA1": commit, "branch": [{"name": "refs/remotes/origin/main"}]}},
                    {"causes": [{"userName": "alice"}]},
                ],
                "changeSet": {"items": [{"commitId": commit, "author": {"fullName": "Alice"}, "msg": "release"}]},
            })
            return
        if parsed.path == "/jenkins/job/gateway-test/56/api/json":
            commit = JENKINS_COMMIT_SHA
            self.send_json({
                "number": 56, "result": "SUCCESS", "building": False,
                "timestamp": ts, "duration": 83000,
                "url": job_base + "gateway-test/56/",
                "actions": [{"lastBuiltRevision": {"SHA1": commit}}],
                "changeSet": {"items": []},
            })
            return
        self.send_response(404)
        self.end_headers()

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        body = self.rfile.read(length).decode("utf-8")
        headers = {k.lower(): v for k, v in self.headers.items()}
        self.capture.add(self.path, headers, body)
        if self.path.startswith("/feishu"):
            payload = b'{"code":0,"msg":"success"}'
        else:
            payload = b'{"ok":true}'
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def log_message(self, format, *args):
        pass


def find_binary():
    env_bin = os.environ.get("MEDITERRANEAN_BIN")
    if env_bin:
        return pathlib.Path(env_bin)
    name = "mediterranean.exe" if os.name == "nt" else "mediterranean"
    for profile in ("debug", "release"):
        candidate = ROOT / "target" / profile / name
        if candidate.exists():
            return candidate
    raise SystemExit("CLI binary not found, run: cargo build -p mediterranean-cli")


def run(binary, *args, data_dir=DATA):
    cmd = [str(binary)]
    if data_dir is not None:
        cmd += ["--data-dir", str(data_dir)]
    cmd += ["--json", *args]
    result = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace")
    try:
        body = json.loads(result.stdout)
    except json.JSONDecodeError as err:
        raise AssertionError(
            f"invalid JSON for {args}: rc={result.returncode} stdout={result.stdout!r} stderr={result.stderr!r}"
        ) from err
    return result.returncode, body


def expect(cond, message):
    if not cond:
        raise AssertionError(message)


def run_stdin(binary, stdin_text, *args, data_dir=DATA):
    cmd = [str(binary)]
    if data_dir is not None:
        cmd += ["--data-dir", str(data_dir)]
    cmd += ["--json", *args]
    result = subprocess.run(
        cmd, input=stdin_text, capture_output=True, text=True, encoding="utf-8", errors="replace"
    )
    try:
        body = json.loads(result.stdout)
    except json.JSONDecodeError as err:
        raise AssertionError(
            f"invalid JSON for {args}: rc={result.returncode} stdout={result.stdout!r} stderr={result.stderr!r}"
        ) from err
    return result.returncode, body


def main():
    binary = find_binary()
    if DATA.exists():
        shutil.rmtree(DATA)
    if KEY_DIR.exists():
        shutil.rmtree(KEY_DIR)
    KEY_DIR.mkdir(parents=True, exist_ok=True)
    ssh_keygen = shutil.which("ssh-keygen") or r"C:\Windows\System32\OpenSSH\ssh-keygen.exe"
    subprocess.run(
        [ssh_keygen, "-q", "-t", "ed25519", "-N", "", "-f", str(KEY_FILE), "-C", "smoke"],
        check=True,
        capture_output=True,
    )

    # Local git repository + bare remote used by the Jenkins/Git integration tests.
    global JENKINS_COMMIT_SHA
    git_exe = shutil.which("git")
    expect(git_exe, "git executable not found")
    git_repo = ROOT / "test" / "tmp" / "smoke-git-repo"
    git_remote = ROOT / "test" / "tmp" / "smoke-git-remote.git"
    for path in (git_repo, git_remote):
        if path.exists():
            for root_dir, _dirs, files in os.walk(path):
                for name in files:
                    try:
                        os.chmod(os.path.join(root_dir, name), stat.S_IWRITE)
                    except OSError:
                        pass
            shutil.rmtree(path)

    def git_run(cwd, *args):
        result = subprocess.run(
            [git_exe, "-C", str(cwd), *args],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
        expect(result.returncode == 0, f"git {' '.join(args)} failed: {result.stderr}")
        return result.stdout.strip()

    git_remote.mkdir(parents=True)
    git_run(git_remote, "init", "--bare", "-b", "main")
    git_repo.mkdir(parents=True)
    git_run(git_repo, "init", "-b", "main")
    git_run(git_repo, "config", "user.email", "smoke@example.com")
    git_run(git_repo, "config", "user.name", "Smoke")
    (git_repo / "a.txt").write_text("one\n", encoding="utf-8")
    git_run(git_repo, "add", "a.txt")
    git_run(git_repo, "commit", "-m", "release 1")
    GIT_SHA_A = git_run(git_repo, "rev-parse", "HEAD")
    git_run(git_repo, "remote", "add", "origin", str(git_remote))
    git_run(git_repo, "push", "-u", "origin", "main")
    (git_repo / "b.txt").write_text("two\n", encoding="utf-8")
    git_run(git_repo, "add", "b.txt")
    git_run(git_repo, "commit", "-m", "latest dev")
    GIT_SHA_B = git_run(git_repo, "rev-parse", "HEAD")
    git_run(git_repo, "push")
    JENKINS_COMMIT_SHA = GIT_SHA_A

    capture = Capture()
    CaptureHandler.capture = capture
    httpd = ThreadingHTTPServer(("127.0.0.1", 18080), CaptureHandler)
    threading.Thread(target=httpd.serve_forever, daemon=True).start()

    env = os.environ.copy()
    env["MOCK_ALLOWED_KEY"] = str(KEY_FILE) + ".pub"
    server = subprocess.Popen(
        [sys.executable, str(MOCK_SERVER), str(PORT)],
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        env=env,
    )
    try:
        ready = server.stdout.readline().strip()
        expect(ready.startswith("READY "), f"mock server failed to start: {ready!r}")
        fingerprint = ready.split(" ", 2)[2]

        # 1. self-description manifest
        manifest_raw = subprocess.run(
            [str(binary), "manifest"], capture_output=True, text=True, encoding="utf-8"
        )
        expect(manifest_raw.returncode == 0, "manifest command failed")
        manifest = json.loads(manifest_raw.stdout)
        expect(manifest["name"] == "mediterranean", "manifest name")
        paths = [c["path"] for c in manifest["commands"]]
        expect("exec" in paths and "host" in paths, f"manifest commands: {paths}")
        expect(
            {"guide", "context", "agent", "approval", "activity", "jenkins", "git"} <= set(paths),
            f"manifest AI/approval commands: {paths}",
        )
        agent_node = next(c for c in manifest["commands"] if c["path"] == "agent")
        agent_subs = [c["path"] for c in agent_node["subcommands"]]
        expect("agent install" in agent_subs, f"manifest agent install missing: {agent_subs}")
        expect(manifest.get("agent_doc_version"), "manifest agent_doc_version")
        expect(
            manifest.get("guides")
            and any(g["topic"] == "exec" for g in manifest["guides"])
            and any(g["topic"] == "jenkins" for g in manifest["guides"])
            and any(g["topic"] == "git" for g in manifest["guides"]),
            manifest.get("guides"),
        )
        exec_node = next(c for c in manifest["commands"] if c["path"] == "exec")
        expect(exec_node.get("requires_policy_gate") is True, exec_node)
        expect(exec_node.get("side_effect") == "executes_remote_command", exec_node.get("side_effect"))
        expect(exec_node.get("idempotent") is False, exec_node.get("idempotent"))
        expect(exec_node.get("examples"), "exec examples in manifest")
        approval_arg = next(a for a in exec_node["args"] if a["name"] == "approval")
        expect(approval_arg["long"] == "approval", approval_arg)
        host_node = next(c for c in manifest["commands"] if c["path"] == "host")
        add_node = next(c for c in host_node["subcommands"] if c["path"] == "host add")
        expect(
            any(a["name"] == "password" and a["sensitive"] is True for a in add_node["args"]),
            "password arg must be marked sensitive",
        )
        expect(
            any(a["name"] == "password_stdin" for a in add_node["args"]),
            "host add must expose --password-stdin",
        )
        expect(
            manifest["output_envelope"]["error"].get("hint"),
            "error envelope documents hint",
        )

        # 2. policy checks
        rc, body = run(binary, "policy", "check", "--cmd", "ls -la")
        expect(rc == 0 and body["data"]["decision"]["decision"] == "allow", "allow safe command")
        rc, body = run(binary, "policy", "check", "--cmd", "rm -rf /")
        expect(rc == 0 and body["data"]["decision"]["decision"] == "deny", "deny rm -rf /")
        rc, body = run(binary, "policy", "check", "--cmd", "systemctl restart nginx")
        expect(
            rc == 0 and body["data"]["decision"]["decision"] == "require_confirm",
            "confirm systemctl restart",
        )

        # 3. vault
        rc, body = run(binary, "vault", "set", "demo:secret", "top-secret-value")
        expect(rc == 0 and body["ok"], "vault set")
        rc, body = run(binary, "vault", "get", "demo:secret")
        expect(rc == 0 and body["data"]["value"] == "top-secret-value", "vault get")
        rc, body = run(binary, "vault", "list")
        expect("demo:secret" in body["data"]["keys"], "vault list")
        vault_file = DATA / "vault.bin"
        expect(b"top-secret-value" not in vault_file.read_bytes(), "vault file must not contain plaintext")

        # 4. hosts
        rc, body = run(
            binary,
            "host", "add",
            "--name", "mock",
            "--address", "127.0.0.1",
            "--port", str(PORT),
            "--username", "root",
            "--password", "s3cret",
            "--tags", "prod,web",
        )
        expect(rc == 0 and body["ok"], f"host add: {body}")
        host_id = body["data"]["id"]
        rc, body = run(binary, "host", "add", "--name", "mock", "--address", "127.0.0.1", "--username", "root", "--password", "x")
        expect(rc == 2 and body["error"]["code"] == "invalid_input", "duplicate host name rejected")

        rc, body = run(binary, "host", "list")
        expect(rc == 0 and len(body["data"]["hosts"]) == 1, "host list")

        # 5. first connection is rejected non-interactively (host key not trusted yet)
        rc, body = run(binary, "host", "test", "mock")
        expect(rc == 1 and body["error"]["code"] == "host_key_error", f"unknown host key: {body}")
        expect("unknown host key" in body["error"]["message"], body["error"]["message"])

        # seed known_hosts as if a human approved the fingerprint
        con = sqlite3.connect(DATA / "mediterranean.db")
        con.execute(
            "INSERT OR REPLACE INTO known_hosts (host, port, fingerprint, updated_at) VALUES (?,?,?,?)",
            ("127.0.0.1", PORT, fingerprint, datetime.datetime.now(datetime.timezone.utc).isoformat()),
        )
        con.commit()
        con.close()

        rc, body = run(binary, "host", "test", "mock")
        expect(rc == 0 and body["data"]["fingerprint"] == fingerprint, f"host test ok: {body}")

        # 6. exec through SSH
        rc, body = run(binary, "exec", "--host", "mock", "--cmd", "echo hello")
        expect(rc == 0 and body["data"]["stdout"] == "hello\n" and body["data"]["exit_code"] == 0, body)
        rc, body = run(binary, "exec", "--host", "mock", "--cmd", "fail")
        expect(rc == 0 and body["data"]["stderr"] == "boom\n" and body["data"]["exit_code"] == 2, body)

        # 6a. exec dry-run, output truncation, side-effect-safe stdin secret
        rc, body = run(binary, "exec", "--host", "mock", "--cmd", "rm -f /tmp/a.log", "--dry-run")
        expect(
            rc == 0
            and body["data"]["decision"]["decision"] == "require_confirm"
            and body["data"]["would_execute"] is False
            and body["data"]["requires_approval"] is True,
            f"exec dry-run: {rc} {body}",
        )
        rc, body = run(binary, "exec", "--host", "mock", "--cmd", "echo " + "x" * 2000, "--max-output-bytes", "100")
        expect(
            rc == 0
            and body["data"]["stdout_truncated"] is True
            and body["data"]["stderr_truncated"] is False
            and len(body["data"]["stdout"]) == 100
            and body["data"]["stdout_total_bytes"] == 2001,
            f"output truncation: {body}",
        )
        rc, body = run(binary, "exec", "--host", "mock", "--cmd", "sleep 5", "--timeout", "1")
        expect(
            rc == 1
            and body["error"]["code"] == "timeout"
            and body["error"].get("retryable") is True
            and body["meta"]["elapsed_ms"] < 4000,
            f"exec timeout: {rc} {body}",
        )
        rc, body = run_stdin(
            binary,
            "s3cret\n",
            "host", "add",
            "--name", "stdinmock",
            "--address", "127.0.0.1",
            "--port", str(PORT),
            "--username", "root",
            "--password-stdin",
        )
        expect(rc == 0 and body["ok"], f"host add --password-stdin: {rc} {body}")
        expect("s3cret" not in json.dumps(body), "stdin password leaked in response")
        rc, body = run(binary, "exec", "--host", "stdinmock", "--cmd", "echo via-stdin")
        expect(rc == 0 and body["data"]["stdout"] == "via-stdin\n", f"stdin host exec: {rc} {body}")
        rc, body = run(binary, "host", "remove", "stdinmock")
        expect(rc == 0 and body["ok"], f"remove stdin host: {body}")

        # 6b. AI onboarding artifacts: guide / context / agent setup+check
        rc, body = run(binary, "guide")
        expect(
            rc == 0 and any(t["topic"] == "exec" for t in body["data"]["topics"]),
            f"guide list: {rc} {body}",
        )
        rc, body = run(binary, "guide", "exec")
        expect(
            rc == 0 and "--approval" in body["data"]["content"] and "--max-output-bytes" in body["data"]["content"],
            f"guide exec: {rc} {body}",
        )
        rc, body = run(binary, "guide", "approvals")
        expect(rc == 0 and "approval_id" in body["data"]["content"], f"guide approvals: {body}")
        rc, body = run(binary, "context")
        expect(
            rc == 0
            and any(h["name"] == "mock" for h in body["data"]["hosts"])
            and body["data"]["counts"]["hosts"] >= 1
            and "hosts" in body["data"]["counts"],
            f"context: {rc} {body}",
        )
        agent_root = ROOT / "test" / "tmp" / "smoke-agent"
        if agent_root.exists():
            shutil.rmtree(agent_root)
        rc, body = run(
            binary, "agent", "setup",
            "--target", "claude", "--scope", "project", "--root", str(agent_root), "--dry-run",
        )
        expect(
            rc == 0 and body["data"]["dry_run"] is True
            and body["data"]["files"]
            and all(f["action"] == "create" for f in body["data"]["files"]),
            f"agent setup dry-run: {rc} {body}",
        )
        expect(not agent_root.exists(), "dry-run must not write files")
        rc, body = run(
            binary, "agent", "setup",
            "--target", "claude", "--scope", "project", "--root", str(agent_root),
        )
        expect(
            rc == 0 and body["ok"] and all(f["action"] == "create" for f in body["data"]["files"]),
            f"agent setup: {rc} {body}",
        )
        written = [pathlib.Path(f["path"]) for f in body["data"]["files"]]
        expect(all(p.exists() for p in written), f"agent files missing: {written}")
        expect(any(p.name == "SKILL.md" for p in written), written)
        expect(any(p.name == "CLAUDE.md" for p in written), written)
        rc, body = run(
            binary, "agent", "check", "--target", "claude", "--scope", "project", "--root", str(agent_root)
        )
        expect(
            rc == 0 and body["data"]["installed"] is True and body["data"]["stale"] is False
            and isinstance(body["data"]["on_path"], bool)
            and "on_path_binary" in body["data"],
            f"agent check fresh: {rc} {body}",
        )
        rc, body = run(
            binary, "agent", "setup",
            "--target", "claude", "--scope", "project", "--root", str(agent_root),
        )
        expect(
            rc == 0 and all(f["action"] == "unchanged" for f in body["data"]["files"]),
            f"agent setup idempotent: {body}",
        )
        rc, body = run(binary, "agent", "print", "--kind", "rules")
        expect(rc == 0 and "confirmation_required" in body["data"]["content"], body)
        rc, body = run(binary, "agent", "bootstrap")
        expect(
            rc == 0
            and "install.ps1" in body["data"]["content"]
            and "mediterranean-cli-x64-windows.zip" in body["data"]["content"]
            and "{{" not in body["data"]["content"],
            body,
        )
        # 6c. CLI self-install (used by the GUI installer and desktop startup)
        install_dir = ROOT / "test" / "tmp" / "smoke-cli-install"
        install_root = ROOT / "test" / "tmp" / "smoke-install-agent"
        for path in (install_dir, install_root):
            if path.exists():
                shutil.rmtree(path)
        rc, body = run(
            binary, "agent", "install",
            "--install-dir", str(install_dir), "--skip-path",
            "--target", "claude", "--scope", "project", "--root", str(install_root),
        )
        expect(
            rc == 0 and body["data"]["binary_action"] == "copied"
            and body["data"]["path_updated"] is False
            and body["data"]["setup_action"] == "performed",
            f"agent install: {rc} {body}",
        )
        installed_exe = pathlib.Path(body["data"]["installed_path"])
        expect(installed_exe.exists(), f"installed CLI missing: {installed_exe}")
        installed_version = subprocess.run(
            [str(installed_exe), "--version"], capture_output=True, text=True, check=True
        ).stdout
        expect("mediterranean" in installed_version.lower(), installed_version)
        expect(
            all(pathlib.Path(f["path"]).exists() for f in body["data"]["setup"]["files"]),
            "agent install setup files missing",
        )
        rc, body = run(
            binary, "agent", "install",
            "--install-dir", str(install_dir), "--skip-path",
            "--target", "claude", "--scope", "project", "--root", str(install_root),
        )
        expect(
            rc == 0 and body["data"]["binary_action"] == "up_to_date"
            and all(f["action"] == "unchanged" for f in body["data"]["setup"]["files"]),
            f"agent install idempotent: {rc} {body}",
        )
        rc, body = run(
            binary, "agent", "install",
            "--install-dir", str(install_dir), "--skip-path",
            "--scope", "project", "--root", str(install_root),
        )
        expect(
            rc == 0 and body["data"]["binary_action"] == "up_to_date"
            and body["data"]["setup_action"] == "up_to_date",
            f"agent install auto setup skip: {rc} {body}",
        )
        # Replacing an existing damaged/old binary must work atomically.
        installed_exe.write_bytes(b"broken")
        rc, body = run(
            binary, "agent", "install",
            "--install-dir", str(install_dir), "--skip-path",
            "--scope", "project", "--root", str(install_root),
        )
        expect(
            rc == 0 and body["data"]["binary_action"] == "copied"
            and "mediterranean" in subprocess.run(
                [str(installed_exe), "--version"], capture_output=True, text=True, check=True
            ).stdout.lower(),
            f"agent install replace: {rc} {body}",
        )

        # 6b. alert channels & rules (delivered to a local capture HTTP server)
        rc, body = run(
            binary, "alert", "channel", "add",
            "--name", "hook-test", "--kind", "webhook",
            "--url", "http://127.0.0.1:18080/hook", "--secret", "hook-secret",
        )
        expect(rc == 0 and body["ok"], f"channel add webhook: {rc} {body}")
        hook_channel = body["data"]
        expect("hook-secret" not in json.dumps(body), "webhook secret leaked")
        expect(hook_channel["has_secret"] is True, hook_channel)
        rc, body = run(
            binary, "alert", "channel", "add",
            "--name", "feishu-test", "--kind", "feishu",
            "--url", "http://127.0.0.1:18080/feishu", "--secret", "feishu-secret",
        )
        expect(rc == 0 and body["ok"], f"channel add feishu: {rc} {body}")
        feishu_channel = body["data"]
        rc, body = run(binary, "vault", "list")
        expect(f"notify:{hook_channel['id']}:secret" in body["data"]["keys"], "webhook secret in vault")
        expect(f"notify:{feishu_channel['id']}:secret" in body["data"]["keys"], "feishu secret in vault")
        rc, body = run(binary, "alert", "channel", "add", "--name", "bad-kind", "--kind", "email", "--url", "http://x")
        expect(rc == 2 and body["error"]["code"] == "invalid_input", f"bad channel kind: {body}")
        rc, body = run(
            binary, "alert", "rule", "add",
            "--name", "rule-policy", "--event-types", "policy_denied,test",
            "--channels", "hook-test", "--cooldown", "60",
        )
        expect(rc == 0 and body["ok"], f"rule add: {rc} {body}")
        expect(body["data"]["event_types"] == ["policy_denied", "test"], body["data"])
        rc, body = run(binary, "alert", "rule", "add", "--name", "rule-bad-channel", "--channels", "nope")
        expect(rc == 1 and body["error"]["code"] == "not_found", f"unknown rule channel: {body}")

        # 7. policy gate on exec
        rc, body = run(binary, "exec", "--host", "mock", "--cmd", "rm -rf /")
        expect(rc == 4 and body["error"]["code"] == "policy_denied", f"policy denied: {rc} {body}")
        rc, body = run(binary, "exec", "--host", "mock", "--cmd", "rm -f /tmp/a.log")
        expect(rc == 3 and body["error"]["code"] == "confirmation_required", f"needs confirm: {rc} {body}")
        details = body["error"].get("details") or {}
        approval_id = details.get("approval_id")
        expect(
            approval_id
            and details.get("host") == "mock"
            and details.get("command") == "rm -f /tmp/a.log"
            and details.get("rule_id") == "confirm-rm"
            and body["error"].get("hint"),
            f"confirmation_required details: {body}",
        )
        expect(body["error"].get("retryable") is False, body["error"])

        # 7.1 approval broker: list, human channel required, approval binding, single use
        rc, body = run(binary, "approval", "list", "--pending")
        expect(
            rc == 0 and any(a["id"] == approval_id and a["status"] == "pending" for a in body["data"]["approvals"]),
            f"approval list pending: {rc} {body}",
        )
        rc, body = run(binary, "approval", "approve", approval_id)
        expect(
            rc == 2 and body["error"]["code"] == "human_channel_required",
            f"approval approve must require a human TTY: {rc} {body}",
        )
        # A human decided in the desktop app (recorded as decided_via=desktop).
        con = sqlite3.connect(DATA / "mediterranean.db")
        now_ms = int(datetime.datetime.now().timestamp() * 1000)
        con.execute(
            "UPDATE approvals SET status = 'approved', decided_at = ?, decided_via = 'desktop' WHERE id = ?",
            (now_ms, approval_id),
        )
        con.commit()
        con.close()
        rc, body = run(binary, "exec", "--host", "mock", "--cmd", "rm -f /tmp/a.log", "--approval", approval_id)
        expect(rc == 0 and body["data"]["stdout"] == "mock: rm -f /tmp/a.log\n", f"approved exec: {rc} {body}")
        # Approvals are single-use.
        rc, body = run(binary, "exec", "--host", "mock", "--cmd", "rm -f /tmp/a.log", "--approval", approval_id)
        expect(rc == 3 and body["error"]["code"] == "approval_invalid", f"approval single-use: {rc} {body}")
        # Approvals are bound to the exact host/command/rule.
        rc, body = run(binary, "exec", "--host", "mock", "--cmd", "rm -f /tmp/b.log")
        second_id = body["error"]["details"]["approval_id"]
        con = sqlite3.connect(DATA / "mediterranean.db")
        con.execute(
            "UPDATE approvals SET status = 'approved', decided_at = ?, decided_via = 'desktop' WHERE id = ?",
            (now_ms, second_id),
        )
        con.commit()
        con.close()
        rc, body = run(binary, "exec", "--host", "mock", "--cmd", "rm -f /tmp/c.log", "--approval", second_id)
        expect(rc == 3 and body["error"]["code"] == "approval_invalid", f"approval binding: {rc} {body}")
        # Activity log records both the pending confirmation and successful execution.
        rc, body = run(binary, "activity", "list", "--limit", "50")
        kinds = [item["kind"] for item in body["data"]["activity"]]
        expect(
            rc == 0
            and "confirmation_required" in kinds
            and "policy_denied" in kinds
            and "exec" in kinds
            and all(item["actor"] == "cli" for item in body["data"]["activity"]),
            f"activity list: {rc} {body}",
        )

        # 7a. automatic policy_denied alert delivered with valid signature
        rc, body = run(binary, "alert", "history", "--limit", "10")
        expect(rc == 0 and body["ok"], f"alert history: {body}")
        expect("hook-secret" not in json.dumps(body), "secret leaked in alert history")
        policy_alerts = [a for a in body["data"]["alerts"] if a["event_type"] == "policy_denied"]
        expect(len(policy_alerts) >= 1, body["data"]["alerts"])
        delivery = policy_alerts[0]["deliveries"][0]
        expect(delivery["channel_name"] == "hook-test" and delivery["ok"] is True, delivery)
        hook_requests = capture.requests_for("/hook")
        expect(len(hook_requests) == 1, f"hook requests: {hook_requests}")
        hook_req = hook_requests[0]
        expect(hook_req["headers"].get("x-mediterranean-event") == "policy_denied", hook_req["headers"])
        expected_sig = "sha256=" + hmac.new(b"hook-secret", hook_req["body"].encode(), hashlib.sha256).hexdigest()
        expect(hook_req["headers"].get("x-mediterranean-signature") == expected_sig, hook_req["headers"])
        hook_payload = json.loads(hook_req["body"])
        expect(hook_payload["event_type"] == "policy_denied" and hook_payload["severity"] == "warning", hook_payload)

        # 7a2. rule-based test alert + cooldown suppression
        rc, body = run(binary, "alert", "test", "--message", "smoke test")
        expect(
            rc == 0 and body["data"]["matched_rules"] == 1 and body["data"]["suppressed"] == 0
            and len(body["data"]["alerts"]) == 1,
            f"alert test first: {body}",
        )
        rc, body = run(binary, "alert", "test", "--message", "smoke test again")
        expect(
            rc == 0 and body["data"]["matched_rules"] == 1 and body["data"]["suppressed"] == 1
            and body["data"]["alerts"] == [],
            f"alert test suppressed: {body}",
        )
        expect(len(capture.requests_for("/hook")) == 2, "cooldown should suppress second delivery")

        # 7a3. direct channel test for feishu (signature) and webhook
        rc, body = run(binary, "alert", "test", "--channel", "feishu-test", "--message", "fei hello")
        expect(rc == 0 and body["ok"] and body["data"]["deliveries"][0]["ok"] is True, f"feishu test: {body}")
        fei_requests = capture.requests_for("/feishu")
        expect(len(fei_requests) == 1, f"feishu requests: {fei_requests}")
        fei_body = json.loads(fei_requests[0]["body"])
        expect(fei_body["msg_type"] == "text" and "fei hello" in fei_body["content"]["text"], fei_body)
        ts = fei_body["timestamp"]
        expected_fei = base64.b64encode(
            hmac.new(f"{ts}\nfeishu-secret".encode(), b"", hashlib.sha256).digest()
        ).decode()
        expect(fei_body["sign"] == expected_fei, fei_body)
        rc, body = run(binary, "alert", "test", "--channel", "hook-test", "--message", "direct hook")
        expect(rc == 0 and body["data"]["deliveries"][0]["ok"] is True, f"direct hook test: {body}")

        # cleanup alert config
        rc, body = run(binary, "alert", "rule", "remove", "rule-policy")
        expect(rc == 0 and body["ok"], f"rule remove: {body}")
        rc, body = run(binary, "alert", "channel", "remove", "hook-test")
        expect(rc == 0 and body["ok"], f"hook remove: {body}")
        rc, body = run(binary, "alert", "channel", "remove", "feishu-test")
        expect(rc == 0 and body["ok"], f"feishu remove: {body}")
        rc, body = run(binary, "vault", "list")
        expect(not any(k.startswith("notify:") for k in body["data"]["keys"]), "notify secrets removed")
        rc, body = run(binary, "alert", "history", "--limit", "10")
        expect(rc == 0 and len(body["data"]["alerts"]) >= 4, f"history retained: {body}")

        # 7b. known hosts management CLI
        rc, body = run(binary, "known-hosts", "list")
        expect(rc == 0 and len(body["data"]["known_hosts"]) == 1, body)
        expect(body["data"]["known_hosts"][0]["fingerprint"] == fingerprint, "known host fingerprint")

        # 7c. private key authentication
        rc, body = run(
            binary,
            "host", "add",
            "--name", "keymock",
            "--address", "127.0.0.1",
            "--port", str(PORT),
            "--username", "root",
            "--identity-file", str(KEY_FILE),
        )
        expect(rc == 0 and body["ok"], f"key host add: {body}")
        rc, body = run(binary, "exec", "--host", "keymock", "--cmd", "echo keyauth")
        expect(rc == 0 and body["data"]["stdout"] == "keyauth\n", f"key auth exec: {rc} {body}")

        # 7c2. host edit + unsaved connection test (credentials switch + cleanup)
        rc, body = run(
            binary, "host", "test",
            "--address", "127.0.0.1",
            "--port", str(PORT),
            "--username", "root",
            "--password", "s3cret",
        )
        expect(
            rc == 0
            and body["data"]["fingerprint"] == fingerprint
            and body["data"]["saved"] is False,
            f"draft test password: {rc} {body}",
        )
        rc, body = run(
            binary, "host", "test",
            "--address", "127.0.0.1",
            "--port", str(PORT),
            "--username", "root",
            "--identity-file", str(KEY_FILE),
        )
        expect(
            rc == 0 and body["data"]["fingerprint"] == fingerprint,
            f"draft test private key: {rc} {body}",
        )
        rc, body = run(
            binary, "host", "test",
            "--address", "127.0.0.1",
            "--port", str(PORT),
            "--username", "root",
            "--password", "wrong-password",
        )
        expect(rc == 1 and body["ok"] is False, f"draft test bad password: {rc} {body}")
        rc, body = run(
            binary, "host", "test",
            "--address", "127.0.0.1",
            "--port", str(PORT),
            "--username", "root",
        )
        expect(rc == 2 and body["error"]["code"] == "invalid_input", f"draft test no credential: {body}")

        rc, body = run(
            binary, "host", "add",
            "--name", "editable",
            "--address", "127.0.0.1",
            "--port", str(PORT),
            "--username", "root",
            "--password", "wrong",
        )
        expect(rc == 0 and body["ok"], f"editable host add: {body}")
        editable_id = body["data"]["id"]
        rc, body = run(
            binary, "host", "edit", "editable",
            "--name", "edited",
            "--password", "s3cret",
            "--tags", "ops,local",
        )
        expect(
            rc == 0
            and body["data"]["name"] == "edited"
            and body["data"]["tags"] == ["ops", "local"]
            and body["data"]["id"] == editable_id,
            f"host edit fields/password: {rc} {body}",
        )
        rc, body = run(binary, "host", "test", "edited")
        expect(rc == 0 and body["data"]["fingerprint"] == fingerprint, f"edited host test: {body}")
        rc, body = run(binary, "vault", "list")
        expect(f"host:{editable_id}:password" in body["data"]["keys"], "edited password stored")
        # editing non-credential fields keeps the stored credential
        rc, body = run(binary, "host", "edit", "edited", "--username", "root", "--tags", "ops")
        expect(rc == 0 and body["data"]["tags"] == ["ops"], f"host edit tags: {body}")
        rc, body = run(binary, "exec", "--host", "edited", "--cmd", "echo kept")
        expect(rc == 0 and body["data"]["stdout"] == "kept\n", f"credential kept after edit: {body}")
        # switching to private key auth removes the stale password secret
        rc, body = run(binary, "host", "edit", "edited", "--identity-file", str(KEY_FILE))
        expect(
            rc == 0 and body["data"]["auth"]["type"] == "private_key",
            f"host edit switch to key: {rc} {body}",
        )
        rc, body = run(binary, "exec", "--host", "edited", "--cmd", "echo switched")
        expect(rc == 0 and body["data"]["stdout"] == "switched\n", f"key auth after switch: {body}")
        rc, body = run(binary, "vault", "list")
        expect(f"host:{editable_id}:password" not in body["data"]["keys"], "stale password removed")
        # duplicate rename is rejected; original host untouched
        rc, body = run(binary, "host", "edit", "edited", "--name", "mock")
        expect(rc == 2 and body["error"]["code"] == "invalid_input", f"duplicate rename: {body}")
        # editing a saved host while reusing its stored credential for an unsaved test
        rc, body = run(binary, "host", "test", "edited", "--address", "127.0.0.1", "--port", str(PORT), "--username", "root")
        expect(rc == 0 and body["data"]["fingerprint"] == fingerprint, f"draft test reuses stored key: {body}")
        rc, body = run(binary, "host", "remove", "edited")
        expect(rc == 0 and body["ok"], f"edited host remove: {body}")

        # 9b. modules
        rc, body = run(binary, "module", "list")
        expect(rc == 0 and body["ok"], f"module list: {body}")
        names = [m["name"] for m in body["data"]["modules"]]
        expect(
            {"system-overview", "log-view", "files", "arthas"} <= set(names),
            f"module names: {names}",
        )
        rc, body = run(
            binary,
            "module", "run", "log-view",
            "--host", "mock",
            "--params", '{"path":"/var/log/app.log","lines":5}',
        )
        expect(rc == 0 and body["ok"], f"module log-view: {rc} {body}")
        expect(body["data"]["path"] == "/var/log/app.log", body["data"])
        expect(len(body["data"]["lines"]) >= 1, body["data"])
        rc, body = run(
            binary,
            "module", "run", "files",
            "--host", "mock",
            "--params", '{"action":"list","path":"/"}',
        )
        expect(rc == 0 and body["ok"], f"module files list: {rc} {body}")
        rc, body = run(binary, "policy", "check", "--cmd", "exec java -jar \"$arthas_boot_jar\" -c 'dashboard -n 1' 1234")
        expect(
            rc == 0 and body["data"]["decision"]["decision"] == "require_confirm",
            f"arthas confirm rule: {body}",
        )
        rc, body = run(binary, "policy", "check", "--cmd", "java -jar /opt/app.jar")
        expect(rc == 0 and body["data"]["decision"]["decision"] == "allow", "plain java allowed")

        # 7d. cloud accounts + instance-host auto linking (local storage, no external API)
        rc, body = run(
            binary,
            "cloud", "account", "add",
            "--name", "test-ali",
            "--provider", "aliyun",
            "--access-key-id", "AKID-SMOKE",
            "--secret-access-key", "SUPER-SECRET-SMOKE",
            "--regions", "cn-hangzhou",
        )
        expect(rc == 0 and body["ok"], f"cloud account add: {rc} {body}")
        cloud_account = body["data"]
        expect("SUPER-SECRET-SMOKE" not in json.dumps(body), "secret leaked in add response")
        rc, body = run(binary, "cloud", "account", "list")
        expect(rc == 0 and "SUPER-SECRET-SMOKE" not in json.dumps(body), "secret leaked in list")
        expect(any(a["name"] == "test-ali" for a in body["data"]["accounts"]), body)
        rc, body = run(binary, "vault", "list")
        expect(f"cloud:{cloud_account['id']}:secret" in body["data"]["keys"], "cloud secret in vault")
        rc, body = run(
            binary, "cloud", "account", "add",
            "--name", "bad", "--provider", "oracle", "--access-key-id", "a", "--secret-access-key", "b",
        )
        expect(rc == 2 and body["error"]["code"] == "invalid_input", f"bad provider: {body}")
        rc, body = run(
            binary, "cloud", "account", "test",
            "--provider", "oracle", "--access-key-id", "a", "--secret-access-key", "b",
        )
        expect(rc == 2 and body["error"]["code"] == "invalid_input", f"cloud test bad provider: {body}")

        # seed instances directly (sync requires real cloud credentials)
        con = sqlite3.connect(DATA / "mediterranean.db")
        now_iso = datetime.datetime.now(datetime.timezone.utc).isoformat()
        rows = [
            (cloud_account["id"], "aliyun", "i-pub", "pub-inst", "cn-hangzhou", "Running", "127.0.0.1", None),
            (cloud_account["id"], "aliyun", "i-priv", "priv-inst", "cn-hangzhou", "Running", None, "127.0.0.1"),
            (cloud_account["id"], "aliyun", "i-orphan", "orphan-inst", "cn-hangzhou", "Stopped", "8.8.8.8", "10.9.9.9"),
        ]
        for row in rows:
            con.execute(
                "INSERT OR REPLACE INTO cloud_instances (account_id, provider, instance_id, name, region, zone, instance_type, status, public_ip, private_ip, os_name, tags_json, fetched_at) VALUES (?, ?, ?, ?, ?, NULL, NULL, ?, ?, ?, NULL, '{}', ?)",
                (row[0], row[1], row[2], row[3], row[4], row[5], row[6], row[7], now_iso),
            )
        con.commit()
        con.close()
        rc, body = run(binary, "cloud", "instances", "--account", "test-ali")
        expect(rc == 0 and len(body["data"]["instances"]) == 3, f"cloud instances: {body}")
        by_id = {item["instance_id"]: item for item in body["data"]["instances"]}
        mock_hosts = {"mock", "keymock"}
        expect(by_id["i-pub"]["linked_host_name"] in mock_hosts and by_id["i-pub"]["link_reason"] == "public_ip", by_id["i-pub"])
        expect(by_id["i-priv"]["linked_host_name"] in mock_hosts and by_id["i-priv"]["link_reason"] == "private_ip", by_id["i-priv"])
        # cloud sync auto-creates a workbench host for every instance (one-to-one)
        expect(by_id["i-orphan"]["linked_host_name"] == "orphan-inst" and by_id["i-orphan"]["link_reason"] == "public_ip", by_id["i-orphan"])
        rc, body = run(binary, "host", "list")
        hosts_now = {h["name"]: h for h in body["data"]["hosts"]}
        for auto_name in ("pub-inst", "priv-inst", "orphan-inst"):
            expect(auto_name in hosts_now, f"auto host missing: {auto_name}")
            expect(hosts_now[auto_name].get("managed_by") == "cloud", hosts_now.get(auto_name))
            expect(hosts_now[auto_name]["auth"]["type"] == "none", hosts_now.get(auto_name))
        rc, body = run(binary, "host", "remove", "orphan-inst")
        expect(rc == 2 and body["error"]["code"] == "invalid_input", f"managed host delete blocked: {body}")

        rc, body = run(
            binary, "cloud", "account", "edit", "test-ali",
            "--name", "test-ali-renamed", "--access-key-id", "AKID-SMOKE-2",
            "--regions", "cn-hangzhou,cn-shanghai",
        )
        expect(rc == 0 and body["ok"], f"cloud account edit: {rc} {body}")
        expect(
            body["data"]["name"] == "test-ali-renamed"
            and body["data"]["access_key_id"] == "AKID-SMOKE-2"
            and body["data"]["regions"] == ["cn-hangzhou", "cn-shanghai"],
            f"cloud edit result: {body}",
        )
        expect("SUPER-SECRET-SMOKE" not in json.dumps(body), "secret leaked in edit response")
        rc, body = run(binary, "vault", "list")
        expect(f"cloud:{cloud_account['id']}:secret" in body["data"]["keys"], "cloud secret kept after edit")
        rc, body = run(
            binary, "cloud", "account", "edit", "test-ali-renamed",
            "--name", "test-ali", "--access-key-id", "AKID-SMOKE", "--regions", "cn-hangzhou",
        )
        expect(rc == 0 and body["ok"], f"cloud account restore: {body}")

        rc, body = run(binary, "cloud", "cost", "--account", "test-ali", "--period", "2026-13")
        expect(rc == 2 and body["error"]["code"] == "invalid_input", f"bad period: {body}")
        rc, body = run(binary, "cloud", "sync", "--account", "no-such-account")
        expect(rc == 1 and body["error"]["code"] == "not_found", f"sync unknown account: {body}")
        rc, body = run(binary, "cloud", "account", "remove", "test-ali")
        expect(rc == 0 and body["ok"], f"cloud account remove: {body}")
        rc, body = run(binary, "cloud", "instances")
        expect(rc == 0 and body["data"]["instances"] == [], "instances removed with account")
        rc, body = run(binary, "host", "list")
        remaining_names = {h["name"] for h in body["data"]["hosts"]}
        expect(not ({"pub-inst", "priv-inst", "orphan-inst"} & remaining_names), f"auto hosts removed with account: {remaining_names}")
        rc, body = run(binary, "vault", "list")
        expect(f"cloud:{cloud_account['id']}:secret" not in body["data"]["keys"], "cloud secret removed")

        # 7e. registry source + service instances + architecture graph (local storage, no Nacos server)
        rc, body = run(
            binary,
            "registry", "source", "add",
            "--name", "nacos-test",
            "--provider", "nacos",
            "--server-url", "http://127.0.0.1:8848/nacos/",
            "--username", "nacos",
            "--password", "NacosPass123",
        )
        expect(rc == 0 and body["ok"], f"registry source add: {rc} {body}")
        reg = body["data"]
        expect(reg["server_url"] == "http://127.0.0.1:8848", f"url normalized: {reg}")
        expect("namespace" not in reg and "group" not in reg, f"source is a pure connection: {reg}")
        expect(reg["username"] == "nacos", reg)
        expect("NacosPass123" not in json.dumps(body), "registry password leaked")
        rc, body = run(binary, "vault", "list")
        expect(f"registry:{reg['id']}:password" in body["data"]["keys"], "registry password in vault")
        # edit registry source: rename + url, password omitted keeps vault entry
        rc, body = run(
            binary, "registry", "source", "edit", "nacos-test",
            "--name", "nacos-test-renamed",
            "--server-url", "http://127.0.0.1:8849/nacos",
        )
        expect(rc == 0 and body["ok"], f"registry source edit: {rc} {body}")
        expect(
            body["data"]["name"] == "nacos-test-renamed"
            and body["data"]["server_url"] == "http://127.0.0.1:8849"
            and body["data"]["username"] == "nacos",
            f"registry edit result: {body}",
        )
        rc, body = run(
            binary, "registry", "source", "edit", "nacos-test-renamed",
            "--server-url", "http://127.0.0.1:8848",
        )
        expect(rc == 0 and body["ok"], f"registry source restore url: {body}")
        rc, body = run(
            binary, "registry", "source", "add",
            "--name", "bad-url", "--provider", "nacos", "--server-url", "127.0.0.1:8848",
        )
        expect(rc == 2 and body["error"]["code"] == "invalid_input", f"bad url: {body}")
        rc, body = run(
            binary, "registry", "source", "test", "--server-url", "127.0.0.1:8848",
        )
        expect(rc == 2 and body["error"]["code"] == "invalid_input", f"registry test bad url: {body}")
        rc, body = run(
            binary, "registry", "source", "add",
            "--name", "no-pass", "--provider", "nacos",
            "--server-url", "http://127.0.0.1:8848", "--username", "nacos",
        )
        expect(rc == 2 and body["error"]["code"] == "invalid_input", f"username without password: {body}")

        con = sqlite3.connect(DATA / "mediterranean.db")
        now_iso = datetime.datetime.now(datetime.timezone.utc).isoformat()
        reg_rows = [
            (reg["id"], "dev", "DEFAULT_GROUP", "order-service", "127.0.0.1", 8080, 1, 1, 1.0, "DEFAULT", "{}", now_iso),
            (reg["id"], "dev", "DEFAULT_GROUP", "order-service", "10.9.9.9", 8080, 0, 1, None, "DEFAULT", "{}", now_iso),
            (reg["id"], "dev", "DEFAULT_GROUP", "payment-service", "10.0.0.77", 9090, 1, 1, None, "DEFAULT", "{}", now_iso),
        ]
        con.executemany(
            "INSERT OR REPLACE INTO registry_service_instances (registry_id, namespace, group_name, service, ip, port, healthy, enabled, weight, cluster, metadata_json, fetched_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?)",
            reg_rows,
        )
        con.execute(
            "INSERT OR REPLACE INTO registry_configs (registry_id, namespace, group_name, data_id, config_type, app_name, description, content, md5, fetched_at) VALUES (?,?,?,?,?,?,?,?,?,?)",
            (reg["id"], "dev", "DEFAULT_GROUP", "order-service.yaml", "yaml", "order", "order config", "server:\n  port: 8080\n", "md5-1", now_iso),
        )
        con.commit()
        con.close()

        rc, body = run(binary, "registry", "services", "--source", "nacos-test-renamed")
        expect(rc == 0 and len(body["data"]["services"]) == 2, f"registry services: {body}")
        order_svc = [x for x in body["data"]["services"] if x["service"] == "order-service"][0]
        expect(order_svc["instance_count"] == 2 and order_svc["healthy_count"] == 1, order_svc)
        rc, body = run(binary, "registry", "instances", "--source", "nacos-test-renamed")
        expect(rc == 0 and len(body["data"]["instances"]) == 3, f"registry instances: {body}")
        linked = [x for x in body["data"]["instances"] if x["ip"] == "127.0.0.1"][0]
        expect(linked["linked_host_name"] in mock_hosts and linked["link_reason"] == "ip", linked)
        unlinked = [x for x in body["data"]["instances"] if x["ip"] == "10.0.0.77"][0]
        expect(unlinked["linked_host_name"] is None, unlinked)
        rc, body = run(binary, "registry", "configs", "--source", "nacos-test-renamed")
        expect(rc == 0 and len(body["data"]["configs"]) == 1, f"registry configs: {body}")
        cfg = body["data"]["configs"][0]
        expect(cfg["data_id"] == "order-service.yaml" and "port: 8080" in cfg["content"], cfg)
        rc, body = run(binary, "registry", "configs", "--source", "nacos-test-renamed", "--namespace", "prod")
        expect(rc == 0 and body["data"]["configs"] == [], f"registry configs namespace filter: {body}")
        rc, body = run(binary, "registry", "sync", "--source", "no-such-source")
        expect(rc == 1 and body["error"]["code"] == "not_found", f"sync unknown registry: {body}")

        # architecture graph: add a cloud account (no instances) + verify nodes/edges
        rc, body = run(
            binary, "cloud", "account", "add", "--name", "arch-cloud",
            "--provider", "tencent", "--access-key-id", "TCAK-ARCH", "--secret-access-key", "arch-secret",
        )
        expect(rc == 0 and body["ok"], f"arch cloud account: {body}")
        arch_account_id = body["data"]["id"]
        con = sqlite3.connect(DATA / "mediterranean.db")
        now_iso = datetime.datetime.now(datetime.timezone.utc).isoformat()
        con.execute(
            "INSERT OR REPLACE INTO cloud_resources (account_id, provider, resource_type, resource_id, name, region, status, data_json, fetched_at) VALUES (?,?,?,?,?,?,?,?,?)",
            (arch_account_id, "tencent", "obs_bucket", "bucket-1", "bucket-1", "ap-guangzhou", None, '{"location":"ap-guangzhou"}', now_iso),
        )
        con.commit()
        con.close()
        rc, body = run(binary, "architecture", "graph")
        expect(rc == 0 and body["ok"], f"architecture graph: {rc} {body}")
        expect("arch-secret" not in json.dumps(body) and "NacosPass123" not in json.dumps(body), "secret leaked in graph")
        graph = body["data"]
        kinds = {}
        for node in graph["nodes"]:
            kinds[node["kind"]] = kinds.get(node["kind"], 0) + 1
        # cloud account is a filter attribute, never a graph node
        expect(kinds.get("cloud_account", 0) == 0, kinds)
        expect(kinds.get("cloud_obs_bucket", 0) == 1, kinds)
        obs_node = next(n for n in graph["nodes"] if n["kind"] == "cloud_obs_bucket")
        expect(obs_node["meta"].get("account_id") == arch_account_id, obs_node)
        expect(obs_node["meta"].get("account_name") == "arch-cloud", obs_node)
        expect(kinds.get("host", 0) >= 1, kinds)
        expect(kinds.get("registry", 0) == 1 and kinds.get("service", 0) == 2, kinds)
        expect(kinds.get("service_instance", 0) == 3, kinds)
        reg_node = next(n for n in graph["nodes"] if n["kind"] == "registry")
        expect(reg_node["meta"].get("config_count") == "1", reg_node)
        edge_kinds = {}
        for edge in graph["edges"]:
            edge_kinds[edge["kind"]] = edge_kinds.get(edge["kind"], 0) + 1
        expect(edge_kinds.get("belongs_to", 0) == 0, edge_kinds)
        expect(edge_kinds.get("registered_in", 0) == 2, edge_kinds)
        expect(edge_kinds.get("instance_of", 0) == 3, edge_kinds)
        expect(edge_kinds.get("runs_on", 0) == 1, edge_kinds)

        rc, body = run(binary, "registry", "source", "remove", "nacos-test-renamed")
        expect(rc == 0 and body["ok"], f"registry remove: {body}")
        rc, body = run(binary, "vault", "list")
        expect(f"registry:{reg['id']}:password" not in body["data"]["keys"], "registry secret removed")
        rc, body = run(binary, "registry", "instances")
        expect(rc == 0 and body["data"]["instances"] == [], "registry instances removed")
        rc, body = run(binary, "registry", "configs")
        expect(rc == 0 and body["data"]["configs"] == [], "registry configs removed")
        rc, body = run(binary, "cloud", "account", "remove", "arch-cloud")
        expect(rc == 0 and body["ok"], "remove arch cloud account")

        # 8. host key mismatch is a hard error and stored fingerprint is not overwritten
        con = sqlite3.connect(DATA / "mediterranean.db")
        con.execute(
            "UPDATE known_hosts SET fingerprint = ? WHERE host = ? AND port = ?",
            ("SHA256:WRONG", "127.0.0.1", PORT),
        )
        con.commit()
        con.close()
        rc, body = run(binary, "host", "test", "mock")
        expect(rc == 1 and "mismatch" in body["error"]["message"], f"mismatch error: {body}")
        con = sqlite3.connect(DATA / "mediterranean.db")
        stored = con.execute(
            "SELECT fingerprint FROM known_hosts WHERE host = ? AND port = ?", ("127.0.0.1", PORT)
        ).fetchone()[0]
        con.close()
        expect(stored == "SHA256:WRONG", "mismatched fingerprint must not be overwritten")

        # 9. remove host also removes its vault credential
        rc, body = run(binary, "host", "remove", "mock")
        expect(rc == 0 and body["ok"], "host remove")
        rc, body = run(binary, "vault", "list")
        expect(f"host:{host_id}:password" not in body["data"]["keys"], "host secret cleaned up")
        expect("demo:secret" in body["data"]["keys"], "unrelated secret kept")

        # 10. known-hosts remove
        rc, body = run(binary, "known-hosts", "remove", "127.0.0.1", "--port", str(PORT))
        expect(rc == 0 and body["data"]["removed"] is True, f"known-hosts remove: {body}")
        rc, body = run(binary, "known-hosts", "list")
        expect(rc == 0 and body["data"]["known_hosts"] == [], f"known-hosts empty: {body}")

        # 11. ssh config import
        import_dir = ROOT / "test" / "tmp" / "smoke-import"
        import_dir.mkdir(parents=True, exist_ok=True)
        key_file = import_dir / "id_test"
        key_file.write_text("dummy-key-material", encoding="utf-8")
        missing_key = import_dir / "id_missing"
        config_file = import_dir / "config"
        config_file.write_text(
            f"""
Host imported-mock
    HostName 127.0.0.1
    Port {PORT}
    User root
    IdentityFile {key_file}

Host no-key
    HostName 10.9.9.9
    IdentityFile {missing_key}

Host wildcard-*
    HostName 10.0.0.1
""",
            encoding="utf-8",
        )
        rc, body = run(binary, "host", "import", "--file", str(config_file))
        expect(rc == 0 and body["ok"], f"host import: {body}")
        summary = body["data"]
        expect(summary["added"] == ["imported-mock"], f"import added: {summary}")
        expect(
            len(summary["skipped"]) == 1 and summary["skipped"][0]["name"] == "no-key",
            f"import skipped: {summary}",
        )
        rc, body = run(binary, "host", "list")
        names = {h["name"]: h for h in body["data"]["hosts"]}
        expect(
            "imported-mock" in names and "ssh-config" in names["imported-mock"]["tags"],
            names.get("imported-mock"),
        )
        # importing again skips the already-existing host
        rc, body = run(binary, "host", "import", "--file", str(config_file))
        expect(
            rc == 0
            and body["data"]["added"] == []
            and any(s["reason"] == "host name already exists" for s in body["data"]["skipped"]),
            f"second import: {body}",
        )

        # 8. Jenkins + Git integration (mock Jenkins HTTP API + temp local git repo)
        rc, body = run_stdin(
            binary,
            JENKINS_TOKEN + "\n",
            "jenkins", "server", "add",
            "--name", "default",
            "--url", "http://127.0.0.1:18080/jenkins",
            "--username", JENKINS_USER,
            "--token-stdin",
        )
        expect(
            rc == 0 and body["ok"] and JENKINS_TOKEN not in json.dumps(body),
            f"jenkins server add: {rc} {body}",
        )
        rc, body = run(binary, "jenkins", "server", "list")
        expect(
            rc == 0 and len(body["data"]["servers"]) == 1
            and body["data"]["servers"][0]["name"] == "default"
            and JENKINS_TOKEN not in json.dumps(body),
            f"jenkins server list: {body}",
        )
        rc, body = run(binary, "jenkins", "server", "test", "default")
        expect(
            rc == 0 and "Jenkins 2.440.1" in body["data"]["result"],
            f"jenkins server test: {rc} {body}",
        )
        rc, body = run(binary, "jenkins", "sync")
        expect(
            rc == 0 and body["data"]["total_jobs"] == 2,
            f"jenkins sync: {rc} {body}",
        )
        rc, body = run(binary, "jenkins", "jobs", "--env", "dev")
        jobs = body["data"]["jobs"]
        expect(
            rc == 0 and len(jobs) == 1
            and jobs[0]["name"] == "gateway-dev"
            and jobs[0]["service"] == "gateway"
            and jobs[0]["environment"] == "dev"
            and jobs[0]["last_success_number"] == 78,
            f"jenkins jobs env filter: {body}",
        )
        rc, body = run(binary, "jenkins", "jobs", "--service", "gateway")
        expect(rc == 0 and len(body["data"]["jobs"]) == 2, f"jenkins jobs service filter: {body}")
        rc, body = run(binary, "jenkins", "builds", "gateway-dev", "--limit", "5")
        builds = body["data"]["builds"]
        expect(
            rc == 0 and len(builds) == 2
            and builds[0]["number"] == 78
            and builds[0]["commit_sha"] == GIT_SHA_A
            and builds[0]["parameters"].get("BRANCH") == "main"
            and builds[0]["triggered_by"] == "alice"
            and builds[1]["result"] == "FAILURE",
            f"jenkins builds: {rc} {body}",
        )
        rc, body = run(binary, "jenkins", "last-success", "--service", "gateway", "--env", "dev")
        expect(
            rc == 0 and body["data"]["commit_sha"] == GIT_SHA_A
            and body["data"]["job"]["name"] == "gateway-dev"
            and body["data"]["build"]["number"] == 78,
            f"jenkins last-success: {rc} {body}",
        )
        rc, body = run(binary, "jenkins", "last-success", "--job", "gateway-test")
        expect(rc == 0 and body["data"]["build"]["number"] == 56, f"jenkins last-success job: {body}")
        rc, body = run(binary, "policy", "list")
        op_ids = {rule["id"] for rule in body["data"].get("operation_rules", [])}
        expect(
            rc == 0 and {"confirm-git-switch", "confirm-git-discard"} <= op_ids
            and any(rule["id"] == "confirm-rm" for rule in body["data"]["rules"]),
            f"policy list operation rules: {rc} {body}",
        )

        rc, body = run(
            binary, "git", "repo", "add",
            "--name", "gateway", "--path", str(git_repo), "--service", "gateway",
        )
        expect(rc == 0 and body["ok"] and body["data"]["name"] == "gateway", f"git repo add: {rc} {body}")
        rc, body = run(binary, "git", "status", "--repo", "gateway")
        status = body["data"]["status"]
        expect(
            rc == 0 and status["branch"] == "main" and status["head"] == GIT_SHA_B
            and status["dirty"] is False,
            f"git status: {rc} {body}",
        )
        rc, body = run(binary, "git", "log", "--repo", "gateway", "--limit", "2")
        expect(
            rc == 0 and len(body["data"]["commits"]) == 2
            and body["data"]["commits"][0]["hash"] == GIT_SHA_B,
            f"git log: {rc} {body}",
        )
        rc, body = run(binary, "git", "fetch", "--repo", "gateway")
        expect(rc == 0 and body["data"]["reports"][0]["ok"] is True, f"git fetch: {rc} {body}")

        # Dry-run resolves the Jenkins last-success commit without switching.
        rc, body = run(binary, "git", "switch", "--repo", "gateway", "--env", "dev", "--dry-run")
        expect(
            rc == 0 and body["data"]["new_head"] == GIT_SHA_A
            and body["data"]["source"] == "jenkins"
            and body["data"]["job_name"] == "gateway-dev"
            and body["data"]["build_number"] == 78
            and body["data"]["dry_run"] is True,
            f"git switch dry-run: {rc} {body}",
        )
        expect(git_run(git_repo, "rev-parse", "HEAD") == GIT_SHA_B, "dry-run must not move HEAD")

        # Non-interactive switch requires human approval (exit 3).
        rc, body = run(binary, "git", "switch", "--repo", "gateway", "--env", "dev")
        expect(
            rc == 3 and body["error"]["code"] == "confirmation_required",
            f"git switch needs approval: {rc} {body}",
        )
        switch_details = body["error"]["details"]
        switch_approval = switch_details["approval_id"]
        expect(
            switch_details["rule_id"] == "confirm-git-switch"
            and switch_details["target"] == "gateway"
            and GIT_SHA_A in switch_details["command"],
            f"git switch approval details: {body}",
        )
        con = sqlite3.connect(DATA / "mediterranean.db")
        con.execute(
            "UPDATE approvals SET status = 'approved', decided_at = ?, decided_via = 'desktop' WHERE id = ?",
            (now_ms, switch_approval),
        )
        con.commit()
        con.close()
        rc, body = run(
            binary, "git", "switch", "--repo", "gateway", "--env", "dev", "--approval", switch_approval
        )
        expect(
            rc == 0 and body["data"]["new_head"] == GIT_SHA_A
            and body["data"]["detached"] is True
            and body["data"]["previous_head"] == GIT_SHA_B,
            f"git switch approved: {rc} {body}",
        )
        expect(git_run(git_repo, "rev-parse", "HEAD") == GIT_SHA_A, "HEAD must be at release commit")
        # Approval is single-use and bound to the resolved commit.
        rc, body = run(
            binary, "git", "switch", "--repo", "gateway", "--env", "dev", "--approval", switch_approval
        )
        expect(rc == 3 and body["error"]["code"] == "approval_invalid", f"git approval single-use: {rc} {body}")

        # Dirty tracked changes + --discard triggers its own rule and approval.
        (git_repo / "a.txt").write_text("dirty\n", encoding="utf-8")
        rc, body = run(binary, "git", "switch", "--repo", "gateway", "--rev", GIT_SHA_B, "--discard")
        expect(
            rc == 3 and body["error"]["details"]["rule_id"] == "confirm-git-discard",
            f"git discard approval: {rc} {body}",
        )
        discard_approval = body["error"]["details"]["approval_id"]
        con = sqlite3.connect(DATA / "mediterranean.db")
        con.execute(
            "UPDATE approvals SET status = 'approved', decided_at = ?, decided_via = 'desktop' WHERE id = ?",
            (now_ms, discard_approval),
        )
        con.commit()
        con.close()
        rc, body = run(
            binary, "git", "switch", "--repo", "gateway", "--rev", GIT_SHA_B,
            "--discard", "--approval", discard_approval,
        )
        expect(
            rc == 0 and body["data"]["new_head"] == GIT_SHA_B,
            f"git switch discard approved: {rc} {body}",
        )
        expect(git_run(git_repo, "status", "--porcelain") == "", "discard must clean tracked changes")
        rc, body = run(binary, "activity", "list", "--limit", "80")
        kinds = [item["kind"] for item in body["data"]["activity"]]
        expect(
            "git_switch" in kinds and "git_fetch" in kinds,
            f"git activity kinds: {kinds[:20]}",
        )

        print("ALL SMOKE TESTS PASSED")
    finally:
        try:
            httpd.shutdown()
            httpd.server_close()
        except Exception:
            pass
        server.terminate()
        try:
            server.wait(timeout=5)
        except subprocess.TimeoutExpired:
            server.kill()


if __name__ == "__main__":
    main()
