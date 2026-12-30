"""Run the opt-in Pioneer integration test against an unprivileged loopback sshd.

Example from the repository root:
python3 modules/pioneer/tests/isolated.py cargo test --locked --manifest-path modules/pioneer/Cargo.toml --test live -- --ignored

The test uses only disposable host/client keys, an empty working directory,
and a loopback echo socket. No existing sshd, agent or ~/.ssh files are used.
"""

import os
from pathlib import Path
import pwd
import re
import socket
import socketserver
import subprocess
import sys
import tempfile
import threading
import time


class Echo(socketserver.BaseRequestHandler):
    def handle(self):
        self.request.settimeout(10)
        while data := self.request.recv(65536):
            self.request.sendall(data)


def fixture(directory, echo_port):
    user = pwd.getpwuid(os.getuid()).pw_name
    if os.getuid() == 0 or not re.fullmatch(r"[\w.-]+", user):
        raise SystemExit("Run this integration test as a regular local user")
    if not re.fullmatch(r"[\w./-]+", str(directory)):
        raise SystemExit("Select a temporary directory with a simple path")
    sftp = next((p for p in ("/usr/libexec/sftp-server", "/usr/lib/openssh/sftp-server")
                 if Path(p).is_file()), None)
    if not sftp:
        raise SystemExit("OpenSSH sftp-server is required")
    for name in ("host", "client"):
        subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-C", "fixture",
                        "-N", "", "-f", directory / name], check=True)
    fingerprint = subprocess.check_output(
        ["ssh-keygen", "-lf", directory / "host.pub", "-E", "sha256"], text=True
    ).split()[1]
    home = directory / "scratch"
    home.mkdir(mode=0o700)
    # Docker replies are fixed strings. Never run Docker or use a real socket.
    cid = 'a' * 64
    docker = 'docker --host unix:///var/run/docker.sock'
    (directory / "session").write_text(f"""set -eu
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
export HOME={home} SHELL=/bin/sh HISTFILE=/dev/null
cd "$HOME"
case "${{SSH_ORIGINAL_COMMAND-}}" in
    '') exec /bin/sh -i ;;
    '{docker} ps --all --no-trunc --format '*)
        echo '["{cid}","api","fixture","running","Up 5 minutes"]' ;;
    '{docker} logs --tail 100 {cid}')
        echo 'hello'
        echo 'warning' >&2 ;;
    '{docker} pause {cid}') echo '{cid}' ;;
    '{docker} restart {cid}') echo 'private error' >&2; exit 1 ;;
    'sh -s')
        # The signed test opens a terminal while a dashboard sample is blocked.
        n=0
        while test -f hold-metrics; do
            n=$((n+1))
            test "$n" -lt 100 || exit 1
            sleep 0.05
        done
        exec /bin/sh -s ;;
    '{sftp}') exec {sftp} -d "$HOME" ;;
    *) exit 126 ;;
esac
""")
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    config = directory / "sshd_config"
    config.write_text(f"""AddressFamily inet
ListenAddress 127.0.0.1
Port {port}
PidFile {directory}/pid
HostKey {directory}/host
AllowUsers {user}
AuthorizedKeysFile {directory}/client.pub
AuthenticationMethods publickey
PasswordAuthentication no
KbdInteractiveAuthentication no
UsePAM no
PermitRootLogin no
PermitUserRC no
AllowAgentForwarding no
AllowTcpForwarding local
PermitOpen 127.0.0.1:{echo_port}
AllowStreamLocalForwarding no
X11Forwarding no
UseDNS no
PrintMotd no
PrintLastLog no
SetEnv ZDOTDIR={home} BASH_ENV=/dev/null ENV=/dev/null HISTFILE=/dev/null
ForceCommand /bin/sh {directory}/session
Subsystem sftp {sftp}
""")
    return config, dict(PIONEER_FIXTURE=str(directory), PIONEER_FIXTURE_PORT=str(port),
                        PIONEER_FIXTURE_USER=user, PIONEER_FIXTURE_PIN=fingerprint,
                        PIONEER_ECHO_PORT=str(echo_port))


def main():
    if not sys.argv[1:]:
        raise SystemExit("Pass the Cargo live test command")
    with tempfile.TemporaryDirectory(prefix="jde-pioneer-") as tmp, \
            socketserver.TCPServer(("127.0.0.1", 0), Echo) as echo:
        directory = Path(tmp).resolve()
        config, settings = fixture(directory, echo.server_address[1])
        server = subprocess.Popen(
            ["/usr/sbin/sshd", "-D", "-e", "-f", config], cwd=directory,
            env={"PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "HOME": str(directory)},
            stdin=subprocess.DEVNULL,
        )
        threading.Thread(target=echo.serve_forever, daemon=True).start()
        try:
            for _ in range(100):
                if server.poll() is not None:
                    raise SystemExit("Disposable sshd failed to start")
                if (directory / "pid").is_file():
                    break
                time.sleep(0.05)
            else:
                raise SystemExit("Timed out starting the disposable sshd")
            return subprocess.run(sys.argv[1:], env={**os.environ, **settings}).returncode
        finally:
            if server.poll() is None:
                server.terminate()
                try:
                    server.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    server.kill()
                    server.wait()
            echo.shutdown()


if __name__ == "__main__":
    sys.exit(main())
