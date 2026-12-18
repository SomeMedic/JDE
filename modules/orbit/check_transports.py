"""Run the opt-in mTLS, broker TLS and PostgreSQL checks with disposable fixtures."""

import os
from pathlib import Path
import secrets
import socket
import subprocess
import tempfile


def fixture(work):
    def run(*args):
        return subprocess.run(args, cwd=work, check=True, stdout=subprocess.DEVNULL)

    def issue(name, usage):
        options = work / f"{name}.ext"
        options.write_text(f"extendedKeyUsage={usage}\nsubjectAltName=IP:127.0.0.1,DNS:localhost\n")
        run("openssl", "req", "-new", "-nodes", "-newkey", "ec",
            "-pkeyopt", "ec_paramgen_curve:prime256v1", "-subj", f"/CN={name}",
            "-keyout", f"{name}.key", "-out", f"{name}.csr")
        run("openssl", "x509", "-req", "-in", f"{name}.csr", "-days", "1",
            "-CA", "ca.crt", "-CAkey", "ca.key", "-CAcreateserial",
            "-extfile", options, "-out", f"{name}.crt")

    run("openssl", "req", "-x509", "-nodes", "-days", "1", "-newkey", "ec",
        "-pkeyopt", "ec_paramgen_curve:prime256v1", "-subj", "/CN=OrbitTestCA",
        "-addext", "basicConstraints=critical,CA:TRUE", "-keyout", "ca.key", "-out", "ca.crt")
    issue("server", "serverAuth")
    issue("client", "clientAuth")
    password = secrets.token_hex(24)
    (work / "pw").write_text(password + "\n")
    cluster = work / "cluster"
    run("initdb", "-D", cluster, "-U", "orbit_test", "--pwfile=pw",
        "-A", "scram-sha-256", "--no-locale", "-E", "UTF8")
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    with (cluster / "postgresql.conf").open("a") as conf:
        conf.write(f"""
listen_addresses = '127.0.0.1'
port = {port}
unix_socket_directories = ''
ssl = on
ssl_cert_file = '{work}/server.crt'
ssl_key_file = '{work}/server.key'
""")
    run("pg_ctl", "-D", cluster, "-l", work / "postgres.log", "-w", "start")
    try:
        env = os.environ.copy()
        for name in ("server", "client"):
            for kind, suffix in (("CERT", "crt"), ("KEY", "key")):
                env[f"ORBIT_TEST_{name.upper()}_{kind}"] = (work / f"{name}.{suffix}").read_text()
        ca = (work / "ca.crt").read_text()
        env.update(ORBIT_TEST_TLS_CA=ca, ORBIT_TEST_PG_CA=ca,
                   ORBIT_TEST_PG_PORT=str(port), ORBIT_TEST_PG_PASSWORD=password)
        subprocess.run(["cargo", "gc", "test", "--workspace", "--locked", "--", "--include-ignored"],
                       check=True, env=env, cwd=Path(__file__).resolve().parent)
    finally:
        run("pg_ctl", "-D", cluster, "-m", "fast", "-w", "stop")


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory(prefix="orbit-", dir="/tmp") as directory:
        fixture(Path(directory).resolve())
