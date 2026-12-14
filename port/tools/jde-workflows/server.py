#!/usr/bin/env python3
"""Pass through the real rust-analyzer stdio, interrupting only our own subprocess."""

import os
from pathlib import Path
import subprocess
import sys


def main():
    base = Path(__file__).resolve().parent
    binary = (base / "analyzer-path").read_text()
    if len(sys.argv) > 1:
        os.execv(binary, [binary, *sys.argv[1:]])
    stop = base / "stop-analyzer"
    with subprocess.Popen([binary]) as child:
        with (base / "analyzer-pids").open("a") as log:
            print(child.pid, file=log)
        while child.poll() is None:
            try:
                child.wait(timeout=.2)
            except subprocess.TimeoutExpired:
                if stop.exists() and stop.read_text() == str(child.pid):
                    stop.unlink()
                    child.terminate()
                    try:
                        child.wait(timeout=3)
                    except subprocess.TimeoutExpired:
                        child.kill()
        return child.returncode


if __name__ == "__main__":
    sys.exit(main())
