"""Run a command against two disposable, loopback-only databases.

Requires mongod and redis-server on PATH. No local configuration is loaded.
"""
from pathlib import Path
import os
import socket
import subprocess
import sys
import tempfile
import time


def port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return str(sock.getsockname()[1])


def main():
    if len(sys.argv) < 2:
        raise SystemExit("Pass a test command")
    with tempfile.TemporaryDirectory(prefix="nexus-") as directory:
        processes = []
        env = os.environ.copy()
        env["NEXUS_DISPOSABLE"] = directory

        def run(name, args, marker):
            number = port()
            log = Path(directory, name + ".log")
            with log.open("wb") as stream:
                proc = subprocess.Popen(
                    [*args, "--port", number, "--bind_ip" if name == "MONGO" else "--bind", "127.0.0.1"],
                    cwd=directory, stdout=stream, stderr=subprocess.STDOUT,
                )
            processes.append(proc)
            for _ in range(300):
                if proc.poll() is not None:
                    break
                if marker in log.read_bytes():
                    env["NEXUS_" + name + "_PORT"] = number
                    return
                time.sleep(0.1)
            raise RuntimeError(log.read_text()[-2000:])

        try:
            run("MONGO", ["mongod", "--dbpath", directory, "--wiredTigerCacheSizeGB", "0.25",
                          "--nounixsocket", "--setParameter", "diagnosticDataCollectionEnabled=false"],
                b"Waiting for connections")
            run("REDIS", ["redis-server", "--daemonize", "no", "--dir", directory, "--save", "",
                          "--appendonly", "no"], b"Ready to accept connections")
            return subprocess.run(sys.argv[1:], env=env).returncode
        finally:
            for proc in reversed(processes):
                if proc.poll() is None:
                    proc.terminate()
                    try:
                        proc.wait(timeout=15)
                    except subprocess.TimeoutExpired:
                        proc.kill()
                        proc.wait()


if __name__ == "__main__":
    sys.exit(main())
