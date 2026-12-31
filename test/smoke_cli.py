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


def expect(cond, message):
    if not cond:
        raise AssertionError(message)


def run_text(binary, *args, data_dir=DATA, stdin_text=None):
    """Run without any JSON mode; returns (returncode, stdout, stderr)."""
    cmd = [str(binary)]
    if data_dir is not None:
        cmd += ["--data-dir", str(data_dir)]
    cmd += [*args]
    result = subprocess.run(
        cmd,
        input=stdin_text,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    return result.returncode, result.stdout, result.stderr


def expect_ok(result, label):
    rc, out, err = result
    expect(rc == 0, f"{label}: rc={rc} stdout={out!r} stderr={err!r}")
    return result


def expect_err(result, code, label):
    rc, out, err = result
    expect(rc != 0 and code in err, f"{label}: rc={rc} stdout={out!r} stderr={err!r}")
    return result


def approval_id_from_stderr(stderr):
    for line in stderr.splitlines():
        if line.startswith("approval_id:"):
            return line.split(":", 1)[1].strip()
    raise AssertionError(f"no approval_id in stderr: {stderr!r}")


def latest_pending_approval_id():
    con = sqlite3.connect(DATA / "mediterranean.db")
    row = con.execute(
        "SELECT id FROM approvals WHERE status = 'pending' ORDER BY created_at DESC LIMIT 1"
    ).fetchone()
    con.close()
    expect(row is not None, "no pending approval in database")
    return row[0]


def approve_in_db(approval_id):
    con = sqlite3.connect(DATA / "mediterranean.db")
    now_ms = int(datetime.datetime.now().timestamp() * 1000)
    con.execute(
        "UPDATE approvals SET status = 'approved', decided_at = ?, decided_via = 'desktop' WHERE id = ?",
        (now_ms, approval_id),
    )
    con.commit()
    con.close()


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

        # 1. manifest stays JSON; --json flag and module command are gone
        manifest_raw = subprocess.run(
            [str(binary), "manifest"], capture_output=True, text=True, encoding="utf-8"
        )
        expect(manifest_raw.returncode == 0, "manifest command failed")
        manifest = json.loads(manifest_raw.stdout)
        paths = [c["path"] for c in manifest["commands"]]
        expect(
            {"host", "hosts", "exec", "policy", "cloud", "registry", "jenkins", "git", "alert", "manifest", "guide", "context", "agent", "approval", "activity"} <= set(paths),
            f"manifest commands: {paths}",
        )
        expect("module" not in paths and "module run" not in paths and "modules" not in manifest, "module surface should be gone")
        expect("--json" not in json.dumps(manifest), "manifest must not advertise --json")
        expect(manifest.get("agent_doc_version") == "6", manifest.get("agent_doc_version"))
        exec_node = next(c for c in manifest["commands"] if c["path"] == "exec")
        expect(exec_node.get("requires_policy_gate") is True, exec_node)
        expect(any(a["name"] == "approval" for a in exec_node["args"]), exec_node)
        expect(not any(a["name"] == "max_output_bytes" for a in exec_node["args"]), exec_node)
        rc, out, err = run_text(binary, "--json", "hosts")
        expect(rc == 2, f"--json flag must be rejected: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "module", "list")
        expect(rc == 2, f"module command must be rejected: {rc} {out!r} {err!r}")

        # 2. policy plain output
        rc, out, err = run_text(binary, "policy", "check", "--cmd", "ls -la")
        expect(rc == 0 and "decision: allow" in out, f"policy allow: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "policy", "check", "--cmd", "rm -rf /")
        expect(rc == 0 and "decision: deny" in out and "deny-delete-root" in out, out)
        rc, out, err = run_text(binary, "policy", "check", "--cmd", "systemctl restart nginx")
        expect(rc == 0 and "require_confirm" in out and "confirm-systemctl" in out, out)
        rc, out, err = run_text(binary, "policy", "list")
        expect(rc == 0 and "[deny] deny-delete-root" in out and "confirm-git-switch" in out, out[:200])
        rc, out, err = run_text(binary, "policy", "check", "--cmd", 'for p in $(pgrep java); do echo "PID=$p"; done')
        expect(rc == 0 and "decision: allow" in out, f"read-only substitution allow: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "policy", "check", "--cmd", "echo $(rm -rf /)")
        expect(rc == 0 and "decision: deny" in out, f"dangerous substitution deny: {out!r}")
        rc, out, err = run_text(binary, "policy", "check", "--cmd", "echo $(systemctl restart nginx)")
        expect(rc == 0 and "require_confirm" in out and "confirm-systemctl" in out, out)

        # 3. vault plain output + encrypted storage
        rc, out, err = expect_ok(run_text(binary, "vault", "set", "demo:secret", "top-secret-value"), "vault set")
        expect("stored" in out, out)
        rc, out, err = run_text(binary, "vault", "get", "demo:secret")
        expect(rc == 0 and out == "top-secret-value\n", f"vault get: {out!r}")
        rc, out, err = run_text(binary, "vault", "list")
        expect(rc == 0 and "demo:secret" in out, out)
        expect(b"top-secret-value" not in (DATA / "vault.bin").read_bytes(), "vault plaintext")

        # 4. hosts, minimal hosts list, host test + known_hosts
        rc, out, err = run_text(binary, "host", "list")
        expect(rc == 0 and "no hosts registered" in out, out)
        rc, out, err = expect_ok(
            run_text(
                binary, "host", "add",
                "--name", "mock", "--address", "127.0.0.1", "--port", str(PORT),
                "--username", "root", "--password", "s3cret", "--tags", "prod,web",
            ),
            "host add mock",
        )
        expect("added host 'mock'" in out, out)
        con = sqlite3.connect(DATA / "mediterranean.db")
        host_id = con.execute("SELECT id FROM hosts WHERE name = 'mock'").fetchone()[0]
        con.close()
        rc, out, err = run_text(binary, "host", "add", "--name", "mock", "--address", "127.0.0.1", "--username", "root", "--password", "x")
        expect_err((rc, out, err), "invalid_input", "duplicate host rejected")
        rc, out, err = run_text(binary, "hosts")
        expect(rc == 0 and out.strip().splitlines() == ["mock"], f"hosts: {out!r}")
        rc, out, err = run_text(binary, "host", "test", "mock")
        expect_err((rc, out, err), "host_key_error", "unknown host key")
        expect("unknown host key" in err, err)
        con = sqlite3.connect(DATA / "mediterranean.db")
        con.execute(
            "INSERT OR REPLACE INTO known_hosts (host, port, fingerprint, updated_at) VALUES (?,?,?,?)",
            ("127.0.0.1", PORT, fingerprint, datetime.datetime.now(datetime.timezone.utc).isoformat()),
        )
        con.commit()
        con.close()
        rc, out, err = run_text(binary, "host", "test", "mock")
        expect(rc == 0 and "connection OK" in out and fingerprint in out, f"host test ok: {rc} {out!r} {err!r}")

        # 5. native exec single host (no JSON wrapper)
        rc, out, err = run_text(binary, "exec", "mock", "echo hello")
        expect(rc == 0 and out == "hello\n" and err == "", f"native exec: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "exec", "mock", "fail")
        expect(rc == 2 and out == "" and err == "boom\n", f"native exit code: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "exec", "--host", "mock", "--cmd", "whoami")
        expect(rc == 0 and out == "root\n" and err == "", f"legacy flags native: {rc} {out!r} {err!r}")
        # pipeline failures: default stays native (last command wins); --pipefail propagates
        rc, out, err = run_text(binary, "exec", "mock", "missingcmd | head -n 5")
        expect(rc == 0 and out == "mock: missingcmd | head -n 5\n", f"pipeline default: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "exec", "mock", "missingcmd | head -n 5", "--pipefail")
        expect(
            rc == 127 and out == "" and "missingcmd: command not found" in err
            and "--pipefail requires bash" not in err,
            f"pipefail missing command: {rc} {out!r} {err!r}",
        )
        rc, out, err = run_text(binary, "exec", "mock", "failpipeline", "--pipefail")
        expect(rc == 2 and out == "ok\n" and err == "pipeline-error\n", f"pipefail exit: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "exec", "mock", "wantmissingbash", "--pipefail")
        expect(
            rc == 127 and "bash: not found" in err
            and "--pipefail requires bash on the remote host" in err,
            f"pipefail missing bash hint: {rc} {out!r} {err!r}",
        )
        rc, out, err = run_text(binary, "exec", "no-such-host", "uptime")
        expect(rc == 255 and out == "" and "not found" in err and "mediterranean hosts" in err, f"native host not found: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "exec", "mock", "rm -rf /")
        expect(rc == 4 and "denied by policy" in err and "deny-delete-root" in err, f"native policy deny: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "exec", "mock", "systemctl restart nginx", "--dry-run")
        expect(rc == 0 and "decision: require_confirm" in out and "confirm-systemctl" in out and not out.lstrip().startswith("{"), f"native dry-run: {out!r}")

        # 5a. batch exec: comma, glob, failure aggregation, dry-run
        rc, out, err = expect_ok(
            run_text(binary, "host", "add", "--name", "mock2", "--address", "127.0.0.1", "--port", str(PORT), "--username", "root", "--password", "s3cret"),
            "host add mock2",
        )
        rc, out, err = run_text(binary, "hosts")
        expect(rc == 0 and sorted(out.strip().splitlines()) == ["mock", "mock2"], out)
        rc, out, err = run_text(binary, "exec", "mock,mock2", "echo hi")
        expect(rc == 0 and out == "==> mock <==\nhi\n==> mock2 <==\nhi\n" and err == "", f"batch comma: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "exec", "mock,mock2", "failpipeline", "--pipefail")
        expect(
            rc == 2
            and out == "==> mock <==\nok\n==> mock2 <==\nok\n"
            and err == "==> mock (stderr) <==\npipeline-error\n==> mock2 (stderr) <==\npipeline-error\n",
            f"batch pipefail: {rc} {out!r} {err!r}",
        )
        rc, out, err = run_text(binary, "exec", "mock*", "whoami")
        expect(rc == 0 and out == "==> mock <==\nroot\n==> mock2 <==\nroot\n" and err == "", f"batch glob: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "exec", "mock,mock2", "fail")
        expect(
            rc == 2
            and out == "==> mock <==\n==> mock2 <==\n"
            and err == "==> mock (stderr) <==\nboom\n==> mock2 (stderr) <==\nboom\n",
            f"batch remote failure: {rc} {out!r} {err!r}",
        )
        rc, out, err = run_text(binary, "exec", "mock,mock2", "rm -f /tmp/a.log", "--dry-run")
        expect(rc == 0 and "mock: require_confirm" in out and "mock2: require_confirm" in out, out)
        rc, out, err = run_text(binary, "exec", "mock,mock2", "rm -f /tmp/a.log")
        expect(rc == 3 and "confirmation required" in err and "hosts: mock,mock2" in err, f"batch confirmation: {rc} {out!r} {err!r}")
        batch_approval_id = approval_id_from_stderr(err)
        con = sqlite3.connect(DATA / "mediterranean.db")
        row = con.execute("SELECT target, rule_id, command FROM approvals WHERE id = ?", (batch_approval_id,)).fetchone()
        con.close()
        expect(row == ("mock,mock2", "confirm-rm", "rm -f /tmp/a.log"), f"batch approval record: {row}")
        approve_in_db(batch_approval_id)
        rc, out, err = run_text(binary, "exec", "mock,mock2", "rm -f /tmp/a.log", "--approval", batch_approval_id)
        expect(
            rc == 0 and out == "==> mock <==\nmock: rm -f /tmp/a.log\n==> mock2 <==\nmock: rm -f /tmp/a.log\n" and err == "",
            f"batch approved exec: {rc} {out!r} {err!r}",
        )
        rc, out, err = run_text(binary, "exec", "mock,mock2", "rm -f /tmp/a.log", "--approval", batch_approval_id)
        expect(rc == 3 and "approval is invalid" in err, f"batch approval single-use: {rc} {out!r} {err!r}")
        rc, out, err = expect_ok(run_text(binary, "host", "remove", "mock2"), "remove mock2")
        expect("removed host 'mock2'" in out, out)

        # 5b. single approval flow + binding + activity log
        rc, out, err = run_text(binary, "exec", "mock", "rm -f /tmp/a.log")
        expect(rc == 3 and "confirmation required" in err and "host: mock" in err and "approval_id:" in err, f"single confirmation: {rc} {out!r} {err!r}")
        approval_id = approval_id_from_stderr(err)
        rc, out, err = run_text(binary, "approval", "list", "--pending")
        expect(rc == 0 and approval_id in out and "[pending]" in out and "confirm-rm" in out and "rm -f /tmp/a.log" in out, out)
        rc, out, err = run_text(binary, "approval", "approve", approval_id)
        expect_err((rc, out, err), "human_channel_required", "approval approve requires TTY")
        approve_in_db(approval_id)
        rc, out, err = run_text(binary, "exec", "mock", "rm -f /tmp/a.log", "--approval", approval_id)
        expect(rc == 0 and out == "mock: rm -f /tmp/a.log\n", f"approved exec: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "exec", "mock", "rm -f /tmp/a.log", "--approval", approval_id)
        expect_err((rc, out, err), "approval is invalid", "approval single-use")
        rc, out, err = run_text(binary, "exec", "mock", "rm -f /tmp/b.log")
        second_id = approval_id_from_stderr(err)
        approve_in_db(second_id)
        rc, out, err = run_text(binary, "exec", "mock", "rm -f /tmp/c.log", "--approval", second_id)
        expect_err((rc, out, err), "approval is invalid", "approval bound to command")
        rc, out, err = run_text(binary, "activity", "list", "--limit", "80")
        expect(
            rc == 0 and "confirmation_required" in out and "policy_denied" in out and "  exec " in out and "[cli]" in out,
            out[:400],
        )

        # 5c. alerts plain output + delivery captures
        rc, out, err = run_text(
            binary, "alert", "channel", "add", "--name", "hook-test", "--kind", "webhook",
            "--url", "http://127.0.0.1:18080/hook", "--secret", "hook-secret",
        )
        expect(rc == 0 and "added channel 'hook-test'" in out and "has_secret=true" in out and "hook-secret" not in out + err, f"hook add: {rc} {out!r} {err!r}")
        rc, out, err = run_text(
            binary, "alert", "channel", "add", "--name", "feishu-test", "--kind", "feishu",
            "--url", "http://127.0.0.1:18080/feishu", "--secret", "feishu-secret",
        )
        expect(rc == 0 and "added channel 'feishu-test'" in out and "feishu-secret" not in out + err, f"feishu add: {rc} {out!r} {err!r}")
        con = sqlite3.connect(DATA / "mediterranean.db")
        hook_channel_id = con.execute("SELECT id FROM notification_channels WHERE name = 'hook-test'").fetchone()[0]
        feishu_channel_id = con.execute("SELECT id FROM notification_channels WHERE name = 'feishu-test'").fetchone()[0]
        con.close()
        rc, out, err = run_text(binary, "vault", "list")
        expect(f"notify:{hook_channel_id}:secret" in out and f"notify:{feishu_channel_id}:secret" in out, out)
        rc, out, err = run_text(binary, "alert", "channel", "add", "--name", "bad-kind", "--kind", "email", "--url", "http://x")
        expect_err((rc, out, err), "invalid_input", "bad channel kind")
        rc, out, err = run_text(
            binary, "alert", "rule", "add", "--name", "rule-policy",
            "--event-types", "policy_denied,test", "--channels", "hook-test", "--cooldown", "60",
        )
        expect(rc == 0 and "added rule 'rule-policy'" in out, f"rule add: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "alert", "rule", "add", "--name", "rule-bad-channel", "--channels", "nope")
        expect_err((rc, out, err), "not_found", "unknown rule channel")
        # 5c2. automatic policy_denied alert delivery
        rc, out, err = run_text(binary, "exec", "mock", "rm -rf /")
        expect(rc == 4, "policy deny triggers alert")
        rc, out, err = run_text(binary, "alert", "history", "--limit", "10")
        expect(rc == 0 and "policy_denied" in out and "hook-test:ok" in out, out)
        hook_requests = capture.requests_for("/hook")
        expect(len(hook_requests) == 1, f"hook requests: {hook_requests}")
        hook_req = hook_requests[0]
        expect(hook_req["headers"].get("x-mediterranean-event") == "policy_denied", hook_req["headers"])
        expected_sig = "sha256=" + hmac.new(b"hook-secret", hook_req["body"].encode(), hashlib.sha256).hexdigest()
        expect(hook_req["headers"].get("x-mediterranean-signature") == expected_sig, hook_req["headers"])
        hook_payload = json.loads(hook_req["body"])
        expect(hook_payload["event_type"] == "policy_denied" and hook_payload["severity"] == "warning", hook_payload)
        # test alert rule + cooldown suppression
        rc, out, err = run_text(binary, "alert", "test", "--message", "smoke test")
        expect(rc == 0 and "matched_rules=1 suppressed=0 alerts=1" in out, out)
        rc, out, err = run_text(binary, "alert", "test", "--message", "smoke test again")
        expect(rc == 0 and "matched_rules=1 suppressed=1 alerts=0" in out, out)
        expect(len(capture.requests_for("/hook")) == 2, "cooldown should suppress second delivery")
        # direct channel tests: feishu signature and webhook
        rc, out, err = run_text(binary, "alert", "test", "--channel", "feishu-test", "--message", "fei hello")
        expect(rc == 0 and "feishu-test [feishu] ok=true" in out, out)
        fei_requests = capture.requests_for("/feishu")
        expect(len(fei_requests) == 1, f"feishu requests: {fei_requests}")
        fei_body = json.loads(fei_requests[0]["body"])
        expect(fei_body["msg_type"] == "text" and "fei hello" in fei_body["content"]["text"], fei_body)
        ts = fei_body["timestamp"]
        expected_fei = base64.b64encode(
            hmac.new(f"{ts}\nfeishu-secret".encode(), b"", hashlib.sha256).digest()
        ).decode()
        expect(fei_body["sign"] == expected_fei, fei_body)
        rc, out, err = run_text(binary, "alert", "test", "--channel", "hook-test", "--message", "direct hook")
        expect(rc == 0 and "hook-test [webhook] ok=true" in out, out)
        expect_ok(run_text(binary, "alert", "rule", "remove", "rule-policy"), "rule remove")
        expect_ok(run_text(binary, "alert", "channel", "remove", "hook-test"), "hook remove")
        expect_ok(run_text(binary, "alert", "channel", "remove", "feishu-test"), "feishu remove")
        rc, out, err = run_text(binary, "vault", "list")
        expect("notify:" not in out, "notify secrets removed")
        rc, out, err = run_text(binary, "alert", "history", "--limit", "10")
        expect(rc == 0 and "mediterranean" in out.lower(), out)

        # 6. guide / context / agent artifacts (plain output retained)
        rc, out, err = run_text(binary, "guide")
        expect(rc == 0 and "exec" in out and "modules" not in out and "hosts" in out, out)
        rc, out, err = run_text(binary, "guide", "exec")
        expect(rc == 0 and "--approval" in out and "--max-output-bytes" not in out and "--json" not in out, out)
        rc, out, err = run_text(binary, "context")
        expect(rc == 0 and "hosts: " in out and "mock" in out, out)
        agent_root = ROOT / "test" / "tmp" / "smoke-agent"
        if agent_root.exists():
            shutil.rmtree(agent_root)
        rc, out, err = run_text(binary, "agent", "setup", "--target", "claude", "--scope", "project", "--root", str(agent_root), "--dry-run")
        expect(rc == 0 and "Would write agent files" in out and "[create]" in out, f"agent dry-run: {rc} {out!r} {err!r}")
        expect(not agent_root.exists(), "dry-run must not write files")
        rc, out, err = run_text(binary, "agent", "setup", "--target", "claude", "--scope", "project", "--root", str(agent_root))
        expect(rc == 0 and "Wrote agent files" in out and "target=claude" in out, f"agent setup: {rc} {out!r} {err!r}")
        expect((agent_root / ".claude" / "skills" / "mediterranean-ops" / "SKILL.md").exists(), "SKILL.md missing")
        expect((agent_root / ".claude" / "CLAUDE.md").exists(), "CLAUDE.md missing")
        expect((agent_root / ".mediterranean" / "agent" / "state.json").exists(), "state.json missing")
        rc, out, err = run_text(binary, "agent", "check", "--target", "claude", "--scope", "project", "--root", str(agent_root))
        expect(rc == 0 and "installed: true  stale: false" in out and "path hint:" in out, f"agent check: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "agent", "setup", "--target", "claude", "--scope", "project", "--root", str(agent_root))
        expect(rc == 0 and "[unchanged]" in out and "[create]" not in out and "[update]" not in out, f"agent setup idempotent: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "agent", "print", "--kind", "rules")
        expect(rc == 0 and "approval_id" in out and not out.lstrip().startswith("{"), out[:200])
        rc, out, err = run_text(binary, "agent", "bootstrap")
        expect(rc == 0 and "install.ps1" in out and "mediterranean-cli-x64-windows.zip" in out, out[:200])
        # 6a. auto-detect injects every existing AI client; new clients become stale
        multi_root = ROOT / "test" / "tmp" / "smoke-agent-multi"
        if multi_root.exists():
            shutil.rmtree(multi_root)
        (multi_root / ".claude").mkdir(parents=True)
        (multi_root / ".cursor").mkdir(parents=True)
        rc, out, err = run_text(binary, "agent", "setup", "--scope", "project", "--root", str(multi_root))
        expect(rc == 0 and "target=claude,cursor" in out, f"multi-target setup: {rc} {out!r} {err!r}")
        expect((multi_root / ".claude" / "skills" / "mediterranean-ops" / "SKILL.md").exists(), "claude skill missing")
        expect((multi_root / ".cursor" / "rules" / "mediterranean-ops.mdc").exists(), "cursor rule missing")
        rc, out, err = run_text(binary, "agent", "check", "--scope", "project", "--root", str(multi_root))
        expect(rc == 0 and "installed: true  stale: false" in out, f"multi-target check: {rc} {out!r} {err!r}")
        (multi_root / ".codex").mkdir()
        rc, out, err = run_text(binary, "agent", "check", "--scope", "project", "--root", str(multi_root))
        expect(rc == 0 and "stale: true" in out and "target claude,cursor,codex" in out, f"new AI client stale: {rc} {out!r} {err!r}")
        # 6b. CLI self-install plain output
        install_dir = ROOT / "test" / "tmp" / "smoke-cli-install"
        install_root = ROOT / "test" / "tmp" / "smoke-install-agent"
        for path in (install_dir, install_root):
            if path.exists():
                shutil.rmtree(path)
        installed_exe = install_dir / ("mediterranean.exe" if os.name == "nt" else "mediterranean")
        rc, out, err = run_text(
            binary, "agent", "install", "--install-dir", str(install_dir), "--skip-path",
            "--target", "claude", "--scope", "project", "--root", str(install_root),
        )
        expect(rc == 0 and "installed CLI v" in out and "agent files: target=claude" in out and installed_exe.exists(), f"agent install: {rc} {out!r} {err!r}")
        installed_version = subprocess.run([str(installed_exe), "--version"], capture_output=True, text=True, check=True).stdout
        expect("mediterranean" in installed_version.lower(), installed_version)
        rc, out, err = run_text(
            binary, "agent", "install", "--install-dir", str(install_dir), "--skip-path",
            "--target", "claude", "--scope", "project", "--root", str(install_root),
        )
        expect(rc == 0 and "already installed at" in out and "[unchanged]" in out, f"agent install idempotent: {rc} {out!r} {err!r}")
        rc, out, err = run_text(
            binary, "agent", "install", "--install-dir", str(install_dir), "--skip-path",
            "--scope", "project", "--root", str(install_root),
        )
        expect(rc == 0 and "agent files already up to date" in out, f"agent install skip: {rc} {out!r} {err!r}")
        installed_exe.write_bytes(b"broken")
        rc, out, err = run_text(
            binary, "agent", "install", "--install-dir", str(install_dir), "--skip-path",
            "--scope", "project", "--root", str(install_root),
        )
        expect(rc == 0 and "installed CLI v" in out and "mediterranean" in subprocess.run([str(installed_exe), "--version"], capture_output=True, text=True, check=True).stdout.lower(), f"agent install replace: {rc} {out!r} {err!r}")

        # 6c. known hosts list/remove, key auth, draft test, host edit
        rc, out, err = run_text(binary, "known-hosts", "list")
        expect(rc == 0 and fingerprint in out, out)
        rc, out, err = run_text(
            binary, "host", "add", "--name", "keymock", "--address", "127.0.0.1", "--port", str(PORT),
            "--username", "root", "--identity-file", str(KEY_FILE),
        )
        expect_ok((rc, out, err), "key host add")
        rc, out, err = run_text(binary, "exec", "keymock", "echo keyauth")
        expect(rc == 0 and out == "keyauth\n", f"key auth exec: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "host", "test", "--address", "127.0.0.1", "--port", str(PORT), "--username", "root", "--password", "s3cret")
        expect(rc == 0 and fingerprint in out, f"draft test password: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "host", "test", "--address", "127.0.0.1", "--port", str(PORT), "--username", "root", "--identity-file", str(KEY_FILE))
        expect(rc == 0 and fingerprint in out, f"draft test key: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "host", "test", "--address", "127.0.0.1", "--port", str(PORT), "--username", "root", "--password", "wrong-password")
        expect(rc == 1, f"draft test bad password: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "host", "test", "--address", "127.0.0.1", "--port", str(PORT), "--username", "root")
        expect_err((rc, out, err), "invalid_input", "draft test no credential")
        rc, out, err = run_text(binary, "host", "add", "--name", "editable", "--address", "127.0.0.1", "--port", str(PORT), "--username", "root", "--password", "wrong")
        expect_ok((rc, out, err), "editable host add")
        con = sqlite3.connect(DATA / "mediterranean.db")
        editable_id = con.execute("SELECT id FROM hosts WHERE name = 'editable'").fetchone()[0]
        con.close()
        rc, out, err = run_text(binary, "host", "edit", "editable", "--name", "edited", "--password", "s3cret", "--tags", "ops,local")
        expect(rc == 0 and "updated host 'edited'" in out, f"host edit: {rc} {out!r} {err!r}")
        con = sqlite3.connect(DATA / "mediterranean.db")
        row = con.execute("SELECT name, tags_json FROM hosts WHERE id = ?", (editable_id,)).fetchone()
        con.close()
        expect(row[0] == "edited" and "ops" in row[1] and "local" in row[1], row)
        rc, out, err = run_text(binary, "host", "test", "edited")
        expect(rc == 0 and fingerprint in out, f"edited host test: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "vault", "list")
        expect(f"host:{editable_id}:password" in out, out)
        rc, out, err = run_text(binary, "host", "edit", "edited", "--username", "root", "--tags", "ops")
        expect_ok((rc, out, err), "host edit tags")
        rc, out, err = run_text(binary, "exec", "edited", "echo kept")
        expect(rc == 0 and out == "kept\n", f"credential kept after edit: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "host", "edit", "edited", "--identity-file", str(KEY_FILE))
        expect_ok((rc, out, err), "host edit switch key")
        rc, out, err = run_text(binary, "exec", "edited", "echo switched")
        expect(rc == 0 and out == "switched\n", f"key auth after switch: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "vault", "list")
        expect(f"host:{editable_id}:password" not in out, "stale password removed")
        rc, out, err = run_text(binary, "host", "edit", "edited", "--name", "mock")
        expect_err((rc, out, err), "invalid_input", "duplicate rename")
        rc, out, err = run_text(binary, "host", "test", "edited", "--address", "127.0.0.1", "--port", str(PORT), "--username", "root")
        expect(rc == 0 and fingerprint in out, f"draft test reuses stored key: {rc} {out!r} {err!r}")
        expect_ok(run_text(binary, "host", "remove", "edited"), "edited host remove")

        # 7. cloud accounts + instance linking (plain output, local storage only)
        rc, out, err = run_text(
            binary, "cloud", "account", "add", "--name", "test-ali", "--provider", "aliyun",
            "--access-key-id", "AKID-SMOKE", "--secret-access-key", "SUPER-SECRET-SMOKE", "--regions", "cn-hangzhou",
        )
        expect(rc == 0 and "added cloud account 'test-ali'" in out and "SUPER-SECRET-SMOKE" not in out + err, f"cloud add: {rc} {out!r} {err!r}")
        con = sqlite3.connect(DATA / "mediterranean.db")
        cloud_account_id = con.execute("SELECT id FROM cloud_accounts WHERE name = 'test-ali'").fetchone()[0]
        con.close()
        rc, out, err = run_text(binary, "cloud", "account", "list")
        expect(rc == 0 and "test-ali" in out and "SUPER-SECRET-SMOKE" not in out + err, out)
        rc, out, err = run_text(binary, "vault", "list")
        expect(f"cloud:{cloud_account_id}:secret" in out, out)
        rc, out, err = run_text(binary, "cloud", "account", "add", "--name", "bad", "--provider", "oracle", "--access-key-id", "a", "--secret-access-key", "b")
        expect_err((rc, out, err), "invalid_input", "bad provider")
        rc, out, err = run_text(binary, "cloud", "account", "test", "--provider", "oracle", "--access-key-id", "a", "--secret-access-key", "b")
        expect_err((rc, out, err), "invalid_input", "cloud test bad provider")
        con = sqlite3.connect(DATA / "mediterranean.db")
        now_iso = datetime.datetime.now(datetime.timezone.utc).isoformat()
        rows = [
            (cloud_account_id, "aliyun", "i-pub", "pub-inst", "cn-hangzhou", "Running", "127.0.0.1", None),
            (cloud_account_id, "aliyun", "i-priv", "priv-inst", "cn-hangzhou", "Running", None, "127.0.0.1"),
            (cloud_account_id, "aliyun", "i-orphan", "orphan-inst", "cn-hangzhou", "Stopped", "8.8.8.8", "10.9.9.9"),
        ]
        for row in rows:
            con.execute(
                "INSERT OR REPLACE INTO cloud_instances (account_id, provider, instance_id, name, region, zone, instance_type, status, public_ip, private_ip, os_name, tags_json, fetched_at) VALUES (?, ?, ?, ?, ?, NULL, NULL, ?, ?, ?, NULL, '{}', ?)",
                (row[0], row[1], row[2], row[3], row[4], row[5], row[6], row[7], now_iso),
            )
        con.commit()
        con.close()
        rc, out, err = run_text(binary, "cloud", "instances", "--account", "test-ali")
        expect(rc == 0 and "orphan-inst" in out and "pub-inst" in out and "priv-inst" in out and "public_ip" in out and "private_ip" in out, out)
        rc, out, err = run_text(binary, "host", "list")
        for auto_name in ("pub-inst", "priv-inst", "orphan-inst"):
            expect(auto_name in out and "cloud-managed" in out, f"auto host missing: {auto_name}\n{out}")
        rc, out, err = run_text(binary, "host", "remove", "orphan-inst")
        expect_err((rc, out, err), "invalid_input", "managed host delete blocked")
        rc, out, err = run_text(binary, "cloud", "account", "edit", "test-ali", "--name", "test-ali-renamed", "--access-key-id", "AKID-SMOKE-2", "--regions", "cn-hangzhou,cn-shanghai")
        expect(rc == 0 and "test-ali-renamed" in out and "AKID-SMOKE-2" in out, f"cloud edit: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "vault", "list")
        expect(f"cloud:{cloud_account_id}:secret" in out, "cloud secret kept")
        rc, out, err = run_text(binary, "cloud", "account", "edit", "test-ali-renamed", "--name", "test-ali", "--access-key-id", "AKID-SMOKE", "--regions", "cn-hangzhou")
        expect_ok((rc, out, err), "cloud restore")
        rc, out, err = run_text(binary, "cloud", "cost", "--account", "test-ali", "--period", "2026-13")
        expect_err((rc, out, err), "invalid_input", "bad billing period")
        rc, out, err = run_text(binary, "cloud", "sync", "--account", "no-such-account")
        expect_err((rc, out, err), "not_found", "sync unknown account")
        rc, out, err = run_text(binary, "cloud", "account", "remove", "test-ali")
        expect_ok((rc, out, err), "cloud account remove")
        rc, out, err = run_text(binary, "cloud", "instances")
        expect(rc == 0 and "no synced instances" in out, out)
        rc, out, err = run_text(binary, "host", "list")
        expect(not ({"pub-inst", "priv-inst", "orphan-inst"} & set(out.splitlines())), out)
        rc, out, err = run_text(binary, "vault", "list")
        expect(f"cloud:{cloud_account_id}:secret" not in out, "cloud secret removed")

        # 8. registry + architecture graph plain output (local fixtures)
        rc, out, err = run_text(
            binary, "registry", "source", "add", "--name", "nacos-test", "--provider", "nacos",
            "--server-url", "http://127.0.0.1:8848/nacos/", "--username", "nacos", "--password", "NacosPass123",
        )
        expect(rc == 0 and "added registry source 'nacos-test'" in out and "url=http://127.0.0.1:8848" in out and "NacosPass123" not in out + err, f"registry add: {rc} {out!r} {err!r}")
        con = sqlite3.connect(DATA / "mediterranean.db")
        reg_id = con.execute("SELECT id FROM registry_sources WHERE name = 'nacos-test'").fetchone()[0]
        con.close()
        rc, out, err = run_text(binary, "vault", "list")
        expect(f"registry:{reg_id}:password" in out, out)
        rc, out, err = run_text(binary, "registry", "source", "edit", "nacos-test", "--name", "nacos-test-renamed", "--server-url", "http://127.0.0.1:8849/nacos")
        expect(rc == 0 and "nacos-test-renamed" in out and "http://127.0.0.1:8849" in out, f"registry edit: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "registry", "source", "edit", "nacos-test-renamed", "--server-url", "http://127.0.0.1:8848")
        expect_ok((rc, out, err), "registry restore url")
        rc, out, err = run_text(binary, "registry", "source", "add", "--name", "bad-url", "--provider", "nacos", "--server-url", "127.0.0.1:8848")
        expect_err((rc, out, err), "invalid_input", "registry bad url")
        rc, out, err = run_text(binary, "registry", "source", "add", "--name", "no-pass", "--provider", "nacos", "--server-url", "http://127.0.0.1:8848", "--username", "nacos")
        expect_err((rc, out, err), "invalid_input", "registry username without password")
        con = sqlite3.connect(DATA / "mediterranean.db")
        reg_rows = [
            (reg_id, "dev", "DEFAULT_GROUP", "order-service", "127.0.0.1", 8080, 1, 1, 1.0, "DEFAULT", "{}", now_iso),
            (reg_id, "dev", "DEFAULT_GROUP", "order-service", "10.9.9.9", 8080, 0, 1, None, "DEFAULT", "{}", now_iso),
            (reg_id, "dev", "DEFAULT_GROUP", "payment-service", "10.0.0.77", 9090, 1, 1, None, "DEFAULT", "{}", now_iso),
        ]
        con.executemany(
            "INSERT OR REPLACE INTO registry_service_instances (registry_id, namespace, group_name, service, ip, port, healthy, enabled, weight, cluster, metadata_json, fetched_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?)",
            reg_rows,
        )
        con.execute(
            "INSERT OR REPLACE INTO registry_configs (registry_id, namespace, group_name, data_id, config_type, app_name, description, content, md5, fetched_at) VALUES (?,?,?,?,?,?,?,?,?,?)",
            (reg_id, "dev", "DEFAULT_GROUP", "order-service.yaml", "yaml", "order", "order config", "server:\n  port: 8080\n", "md5-1", now_iso),
        )
        con.commit()
        con.close()
        rc, out, err = run_text(binary, "registry", "services", "--source", "nacos-test-renamed")
        expect(rc == 0 and "order-service" in out and "1/2 healthy" in out, out)
        rc, out, err = run_text(binary, "registry", "instances", "--source", "nacos-test-renamed")
        expect(rc == 0 and "127.0.0.1:8080" in out and "-> host" in out and "(unlinked)" in out, out)
        rc, out, err = run_text(binary, "registry", "configs", "--source", "nacos-test-renamed")
        expect(rc == 0 and "order-service.yaml" in out and "yaml" in out and "21 bytes" in out, out)
        rc, out, err = run_text(binary, "registry", "configs", "--source", "nacos-test-renamed", "--namespace", "prod")
        expect(rc == 0 and "no synced configs" in out, out)
        rc, out, err = run_text(binary, "registry", "sync", "--source", "no-such-source")
        expect_err((rc, out, err), "not_found", "sync unknown registry")
        rc, out, err = run_text(binary, "cloud", "account", "add", "--name", "arch-cloud", "--provider", "tencent", "--access-key-id", "TCAK-ARCH", "--secret-access-key", "arch-secret")
        expect_ok((rc, out, err), "arch cloud account")
        con = sqlite3.connect(DATA / "mediterranean.db")
        arch_account_id = con.execute("SELECT id FROM cloud_accounts WHERE name = 'arch-cloud'").fetchone()[0]
        con.execute(
            "INSERT OR REPLACE INTO cloud_resources (account_id, provider, resource_type, resource_id, name, region, status, data_json, fetched_at) VALUES (?,?,?,?,?,?,?,?,?)",
            (arch_account_id, "tencent", "obs_bucket", "bucket-1", "bucket-1", "ap-guangzhou", None, '{"location":"ap-guangzhou"}', now_iso),
        )
        con.commit()
        con.close()
        rc, out, err = run_text(binary, "architecture", "graph")
        expect(rc == 0 and "architecture graph:" in out and "registry: 1" in out and "arch-secret" not in out + err and "NacosPass123" not in out + err and not out.lstrip().startswith("{"), out)
        expect_ok(run_text(binary, "registry", "source", "remove", "nacos-test-renamed"), "registry remove")
        rc, out, err = run_text(binary, "vault", "list")
        expect(f"registry:{reg_id}:password" not in out, "registry secret removed")
        rc, out, err = run_text(binary, "cloud", "account", "remove", "arch-cloud")
        expect_ok((rc, out, err), "remove arch cloud account")

        # 9. host key mismatch is a hard error; stored fingerprint untouched
        con = sqlite3.connect(DATA / "mediterranean.db")
        con.execute("UPDATE known_hosts SET fingerprint = ? WHERE host = ? AND port = ?", ("SHA256:WRONG", "127.0.0.1", PORT))
        con.commit()
        con.close()
        rc, out, err = run_text(binary, "host", "test", "mock")
        expect_err((rc, out, err), "host_key_error", "mismatch")
        expect("mismatch" in err, err)
        con = sqlite3.connect(DATA / "mediterranean.db")
        stored = con.execute("SELECT fingerprint FROM known_hosts WHERE host = ? AND port = ?", ("127.0.0.1", PORT)).fetchone()[0]
        con.close()
        expect(stored == "SHA256:WRONG", "mismatched fingerprint must not be overwritten")

        # 10. host remove cleans vault; known-hosts remove
        expect_ok(run_text(binary, "host", "remove", "mock"), "host remove")
        rc, out, err = run_text(binary, "vault", "list")
        expect(f"host:{host_id}:password" not in out and "demo:secret" in out, out)
        rc, out, err = run_text(binary, "known-hosts", "remove", "127.0.0.1", "--port", str(PORT))
        expect(rc == 0 and "removed trusted host key" in out, out)
        rc, out, err = run_text(binary, "known-hosts", "list")
        expect(rc == 0 and "no trusted host keys" in out, out)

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
        rc, out, err = run_text(binary, "host", "import", "--file", str(config_file))
        expect(rc == 0 and "+ imported-mock" in out and "- no-key" in out, f"host import: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "host", "list")
        expect("imported-mock" in out and "ssh-config" in out, out)
        rc, out, err = run_text(binary, "host", "import", "--file", str(config_file))
        expect(rc == 0 and "already exists" in out and "+ imported-mock" not in out, f"second import: {rc} {out!r} {err!r}")

        # 12. Jenkins + Git integration (mock Jenkins + local git repo; plain output)
        rc, out, err = run_text(
            binary, "jenkins", "server", "add", "--name", "default",
            "--url", "http://127.0.0.1:18080/jenkins", "--username", JENKINS_USER, "--token-stdin",
            stdin_text=JENKINS_TOKEN + "\n",
        )
        expect(rc == 0 and "added jenkins server 'default'" in out and JENKINS_TOKEN not in out + err, f"jenkins add: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "jenkins", "server", "list")
        expect(rc == 0 and "default" in out and JENKINS_TOKEN not in out + err, out)
        rc, out, err = run_text(binary, "jenkins", "server", "test", "default")
        expect(rc == 0 and "Jenkins 2.440.1" in out, f"jenkins test: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "jenkins", "sync")
        expect(rc == 0 and "synced server 'default': 2 jobs" in out, f"jenkins sync: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "jenkins", "jobs", "--env", "dev")
        expect(rc == 0 and "gateway-dev" in out and "env=dev" in out and "gateway-test" not in out, out)
        rc, out, err = run_text(binary, "jenkins", "jobs", "--service", "gateway")
        expect(rc == 0 and "gateway-dev" in out and "gateway-test" in out, out)
        rc, out, err = run_text(binary, "jenkins", "builds", "gateway-dev", "--limit", "5")
        expect(rc == 0 and "78" in out and GIT_SHA_A[:10] in out and "FAILURE" in out, f"jenkins builds: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "jenkins", "last-success", "--service", "gateway", "--env", "dev")
        expect(rc == 0 and GIT_SHA_A[:10] in out and "gateway-dev" in out and "#78" in out, f"jenkins last-success: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "jenkins", "last-success", "--job", "gateway-test")
        expect(rc == 0 and GIT_SHA_A[:10] in out and "#56" in out, out)
        rc, out, err = run_text(binary, "git", "repo", "add", "--name", "gateway", "--path", str(git_repo), "--service", "gateway")
        expect(rc == 0 and "gateway" in out, f"git repo add: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "git", "status", "--repo", "gateway")
        expect(rc == 0 and "branch=main" in out and GIT_SHA_B[:10] in out and "dirty=false" in out, f"git status: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "git", "log", "--repo", "gateway", "--limit", "2")
        expect(rc == 0 and GIT_SHA_B[:7] in out and GIT_SHA_A[:7] in out, out)
        rc, out, err = run_text(binary, "git", "fetch", "--repo", "gateway")
        expect(rc == 0 and "gateway" in out, f"git fetch: {rc} {out!r} {err!r}")
        rc, out, err = run_text(binary, "git", "switch", "--repo", "gateway", "--env", "dev", "--dry-run")
        expect(rc == 0 and GIT_SHA_A[:10] in out and "jenkins" in out and "gateway-dev" in out and "#78" in out, f"git switch dry-run: {rc} {out!r} {err!r}")
        expect(git_run(git_repo, "rev-parse", "HEAD") == GIT_SHA_B, "dry-run must not move HEAD")
        rc, out, err = run_text(binary, "git", "switch", "--repo", "gateway", "--env", "dev")
        expect_err((rc, out, err), "confirmation_required", "git switch needs approval")
        switch_approval = latest_pending_approval_id()
        con = sqlite3.connect(DATA / "mediterranean.db")
        row = con.execute("SELECT target, rule_id, command FROM approvals WHERE id = ?", (switch_approval,)).fetchone()
        con.close()
        expect(row[0] == "gateway" and row[1] == "confirm-git-switch" and GIT_SHA_A in row[2], row)
        approve_in_db(switch_approval)
        rc, out, err = run_text(binary, "git", "switch", "--repo", "gateway", "--env", "dev", "--approval", switch_approval)
        expect(rc == 0 and GIT_SHA_A[:10] in out and "[detached]" in out, f"git switch approved: {rc} {out!r} {err!r}")
        expect(git_run(git_repo, "rev-parse", "HEAD") == GIT_SHA_A, "HEAD must be at release commit")
        rc, out, err = run_text(binary, "git", "switch", "--repo", "gateway", "--env", "dev", "--approval", switch_approval)
        expect_err((rc, out, err), "approval_invalid", "git approval single-use")
        (git_repo / "a.txt").write_text("dirty\n", encoding="utf-8")
        rc, out, err = run_text(binary, "git", "switch", "--repo", "gateway", "--rev", GIT_SHA_B, "--discard")
        expect_err((rc, out, err), "confirmation_required", "git discard approval")
        discard_approval = latest_pending_approval_id()
        con = sqlite3.connect(DATA / "mediterranean.db")
        row = con.execute("SELECT rule_id FROM approvals WHERE id = ?", (discard_approval,)).fetchone()
        con.close()
        expect(row[0] == "confirm-git-discard", row)
        approve_in_db(discard_approval)
        rc, out, err = run_text(binary, "git", "switch", "--repo", "gateway", "--rev", GIT_SHA_B, "--discard", "--approval", discard_approval)
        expect(rc == 0 and GIT_SHA_B[:10] in out, f"git switch discard: {rc} {out!r} {err!r}")
        expect(git_run(git_repo, "status", "--porcelain") == "", "discard must clean tracked changes")
        rc, out, err = run_text(binary, "activity", "list", "--limit", "100")
        expect(rc == 0 and "git_switch" in out and "git_fetch" in out, out[:300])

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
