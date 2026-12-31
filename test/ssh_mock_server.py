"""Minimal local SSH mock server for end-to-end testing (paramiko).

Usage: python3 ssh_mock_server.py [port]
Prints the server SHA256 fingerprint on startup, then serves forever.
Credentials: root / s3cret
Behavior:
  exec "echo X"   -> "X\n", exit 0
  exec "whoami"   -> "root\n", exit 0
  exec "exit N"   -> empty, exit N
  exec "fail"     -> stderr "boom\n", exit 2
  exec other      -> "mock: <cmd>\n", exit 0
  shell           -> echoes input, closes on "exit"
"""

import base64
import hashlib
import os
import socket
import sys
import threading
import time

import paramiko

HOST = "127.0.0.1"
PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 2222
USERNAME = "root"
PASSWORD = "s3cret"

HOST_KEY = paramiko.RSAKey.generate(2048)


def fingerprint_sha256(key):
    digest = hashlib.sha256(key.asbytes()).digest()
    return "SHA256:" + base64.b64encode(digest).decode().rstrip("=")


class MockServer(paramiko.ServerInterface):
    def __init__(self):
        self.shell_event = threading.Event()

    def check_channel_request(self, kind, chanid):
        if kind == "session":
            return paramiko.OPEN_SUCCEEDED
        return paramiko.OPEN_FAILED_ADMINISTRATIVELY_PROHIBITED

    def check_auth_password(self, username, password):
        if username == USERNAME and password == PASSWORD:
            return paramiko.AUTH_SUCCESSFUL
        return paramiko.AUTH_FAILED

    def check_auth_publickey(self, username, key):
        if username != USERNAME:
            return paramiko.AUTH_FAILED
        allowed = os.environ.get("MOCK_ALLOWED_KEY")
        if not allowed or not os.path.isfile(allowed):
            return paramiko.AUTH_FAILED
        try:
            parts = open(allowed, "r", encoding="utf-8").read().split()
            expected = parts[1] if len(parts) >= 2 else ""
        except OSError:
            return paramiko.AUTH_FAILED
        if expected and key.get_base64() == expected:
            return paramiko.AUTH_SUCCESSFUL
        return paramiko.AUTH_FAILED

    def get_allowed_auths(self, username):
        return "password,publickey"

    def check_channel_pty_request(self, channel, term, width, height, pixelwidth, pixelheight, modes):
        return True

    def check_channel_shell_request(self, channel):
        self.shell_event.set()
        return True

    def check_channel_exec_request(self, channel, command):
        cmd = command.decode("utf-8", "replace")
        threading.Thread(target=self.run_exec, args=(channel, cmd), daemon=True).start()
        return True

    @staticmethod
    def run_exec(channel, cmd):
        code = 0
        if cmd.startswith("exit "):
            try:
                code = int(cmd.split()[1])
            except ValueError:
                code = 1
            channel.send_exit_status(code)
            channel.close()
            return
        if cmd.startswith("bash --noprofile --norc -o pipefail -c "):
            inner = cmd[len("bash --noprofile --norc -o pipefail -c "):]
            if "missingcmd" in inner:
                out, err, code = "", "bash: line 1: missingcmd: command not found\n", 127
            elif "failpipeline" in inner:
                out, err, code = "ok\n", "pipeline-error\n", 2
            elif "wantmissingbash" in inner:
                out, err, code = "", "sh: bash: not found\n", 127
            else:
                out, err = f"pipefail: {inner}\n", ""
        elif cmd == "whoami":
            out, err = "root\n", ""
        elif cmd.startswith("echo "):
            out, err = cmd[5:] + "\n", ""
        elif cmd == "fail":
            out, err, code = "", "boom\n", 2
        elif cmd.startswith("sleep "):
            try:
                time.sleep(float(cmd.split()[1]))
            except (ValueError, IndexError):
                pass
            out, err = "done\n", ""
        else:
            out, err = f"mock: {cmd}\n", ""
        if out:
            channel.sendall(out.encode())
        if err:
            channel.sendall_stderr(err.encode())
        channel.send_exit_status(code)
        channel.close()


def handle_client(client):
    transport = paramiko.Transport(client)
    transport.add_server_key(HOST_KEY)
    server = MockServer()
    try:
        transport.start_server(server=server)
    except Exception:
        transport.close()
        return
    chan = transport.accept(20)
    if chan is None:
        transport.close()
        return
    if server.shell_event.wait(2.0):
        chan.sendall(b"mock-shell ready\r\n$ ")
        while True:
            data = chan.recv(1024)
            if not data:
                break
            text = data.decode("utf-8", "replace")
            if "exit" in text:
                chan.sendall(b"bye\r\n")
                break
            chan.sendall((text + "\r\n").encode())
        chan.close()
    deadline = time.time() + 30
    while transport.is_active() and time.time() < deadline:
        time.sleep(0.05)
    transport.close()


def main():
    sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    sock.bind((HOST, PORT))
    sock.listen(16)
    print(f"READY {HOST}:{PORT} {fingerprint_sha256(HOST_KEY)}", flush=True)
    while True:
        client, _ = sock.accept()
        threading.Thread(target=handle_client, args=(client,), daemon=True).start()


if __name__ == "__main__":
    main()
