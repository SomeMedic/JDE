#!/usr/bin/env python3
"""Measure terminal traffic in an isolated JDE profile. Uses the local build and Python's standard library."""
import argparse
from contextlib import ExitStack
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time

def write(path, obj):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(obj), encoding="utf-8")


def prepare(root):
    scratch = root / "scratch.txt"
    scratch.touch()
    settings = {"update.mode": "none", "extensions.autoUpdate": False, "extensions.autoCheckUpdates": False,
                "telemetry.telemetryLevel": "off", "workbench.startupEditor": "none", "files.autoSave": "off"}
    write(root / "profile/User/settings.json", settings)
    probe = root / "extensions/jde.performance-0.0.1"
    write(probe / "package.json", {"name": "performance", "publisher": "jde", "version": "0.0.1",
                                   "engines": {"vscode": "^1.90.0"}, "main": "./probe.js", "activationEvents": ["*"]})
    shutil.copyfile(Path(__file__).with_name("probe.js"), probe / "probe.js")
    write(root / "extensions/extensions.json", [{
        "identifier": {"id": "jde.performance"}, "version": "0.0.1", "relativeLocation": probe.name,
        "location": {"$mid": 1, "scheme": "file", "path": str(probe)},
        "metadata": {"source": "vsix", "targetPlatform": "universal"},
    }])
    write(root / "plan.json", {"file": str(scratch)})
    return scratch


def processes():
    # Keep only numeric process data. Never record the user's command lines.
    rows = subprocess.check_output(["ps", "-A", "-o", "pid=,ppid=,time=,rss="], text=True)
    table = {}
    for row in rows.splitlines():
        pid, parent, cpu, rss = row.split()
        days, _, clock = cpu.rpartition("-")
        seconds = 0.0
        for part in clock.split(":"):
            seconds = seconds * 60 + float(part)
        table[int(pid)] = (int(parent), seconds + 86400 * int(days or 0), int(rss))
    return table


def tree(table, pid):
    result = {pid}
    while True:
        children = {key for key, (parent, _, _) in table.items() if parent in result}
        if children <= result:
            return {p: table[p] for p in result if p in table}
        result.update(children)


def stop(app):
    if app.poll() is None:
        app.terminate()
        try:
            app.wait(timeout=8)
        except subprocess.TimeoutExpired:
            app.kill()
            app.wait(timeout=5)


def run_case(args, root, emit):
    scratch = prepare(root)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("VSCODE_CLI", "GIT_", "VSCODE_GPUI_"))
           and k not in ("ELECTRON_RUN_AS_NODE", "VSCODE_CWD", "VSCODE_IPC_HOOK_CLI")}
    env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull, GIT_TERMINAL_PROMPT="0")
    with ExitStack() as stack:
        cmd = [args.binary, "--user-data-dir", root / "profile", "--shared-data-dir", root / "shared",
               "--extensions-dir", root / "extensions", "--skip-welcome", "--disable-workspace-trust"]
        cmd.append(scratch)
        output = stack.enter_context((root / "app.log").open("wb"))
        app = subprocess.Popen(cmd, cwd=root, env=env, stdout=output, stderr=output, start_new_session=True)
        stack.callback(stop, app)
        start = last = time.monotonic()
        read = 0
        previous = {}
        emit({"pid": app.pid})
        while True:
            table = processes()
            now = time.monotonic()
            elapsed = round(now - start, 3)
            current = tree(table, app.pid)
            cpu = sum(max(0, current[p][1] - previous[p][1]) for p in previous.keys() & current.keys())
            rss = sum(info[2] for info in current.values()) / 1024
            emit({"ageS": elapsed, "rssMiB": round(rss, 2), "processes": len(current),
                        "cpuPct": round(cpu * 100 / (now - last), 2) if previous else None})
            previous, last = current, now
            events = root / "events.jsonl"
            if events.exists():
                for raw in events.read_bytes().split(b"\n")[read:-1]:
                    event = json.loads(raw)
                    emit({"ageS": elapsed, **event})
                    read += 1
                    if event.get("error"):
                        raise RuntimeError(f"terminal: {event['error']}")
                    if event.get("phase") == "ready" and event["workspace"]:
                        raise RuntimeError(f"terminal: wrong workspace")
                    if event.get("done"):
                        return
            if app.poll() is not None or elapsed > 120:
                print((root / "app.log").read_text(errors="replace")[-1400:], file=sys.stderr)
                raise RuntimeError(f"terminal: app exited early or probe timed out")
            time.sleep(0.25)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--report", type=Path, required=True, help="new JSON Lines file, flushed on every measurement")
    parser.add_argument("--terminal", action="store_true", help="two concurrent noisy PTYs, typing and Ctrl+C")
    args = parser.parse_args()
    args.binary = args.binary.resolve(strict=True)
    if not os.access(args.binary, os.X_OK) or not args.binary.is_file() or not args.terminal:
        parser.error("Choose an executable JDE binary and --terminal")
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    temp = "/private/tmp" if sys.platform == "darwin" else None
    with args.report.open("x", encoding="utf-8") as report, tempfile.TemporaryDirectory(prefix="jde-p-", dir=temp) as tmp:
        def emit(row):
            data = json.dumps({"case": "terminal", **row})
            print(data, file=report, flush=True)
            if "rssMiB" not in row:
                print(data, flush=True)
        run_case(args, Path(tmp).resolve(), emit)


if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
    from jde_serial import run_serially
    sys.exit(run_serially(main))
