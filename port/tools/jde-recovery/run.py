#!/usr/bin/env python3
"""Measure actual hot-exit snapshots, stop only our isolated JDE, then check recovery via its extension API."""
import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time

CASES = ("1", "3", "5", "15", "continuous", "quit")
FILES = ("before", "after", "hidden")
BASE_DIGEST = list(hashlib.sha256(b"old").digest())


def write(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(value if isinstance(value, str) else json.dumps(value), encoding="utf-8")


def setup(base):
    for name in FILES:
        write(base / "sample" / (name + ".txt"), "old")
    folder = base / "extensions/jde.recovery-0.0.1"
    write(folder / "package.json", {
        "publisher": "jde", "name": "recovery", "version": "0.0.1", "engines": {"vscode": "^1.90.0"},
        "main": "./probe.js", "activationEvents": ["*"], "capabilities": {"untrustedWorkspaces": {"supported": True}},
    })
    shutil.copyfile(Path(__file__).with_name("probe.js"), folder / "probe.js")
    write(base / "extensions/extensions.json", [{
        "identifier": {"id": "jde.recovery"}, "version": "0.0.1", "relativeLocation": folder.name,
        "location": {"$mid": 1, "scheme": "file", "path": str(folder)},
        "metadata": {"source": "vsix", "targetPlatform": "universal"},
    }])
    write(base / "profile/User/settings.json", {
        "files.autoSave": "off", "files.hotExit": "onExitAndWindowClose", "workbench.startupEditor": "none",
        "git.enabled": False, "update.mode": "none", "extensions.autoUpdate": False,
        "extensions.autoCheckUpdates": False, "telemetry.telemetryLevel": "off",
    })


@contextmanager
def editor(binary, base, scenario, phase):
    write(base / "control.json", {"phase": phase, "scenario": scenario})
    background_window(base / "profile")
    cmd = [binary, "--user-data-dir", base / "profile", "--shared-data-dir", base / "shared",
           "--extensions-dir", base / "extensions", "--skip-welcome", "--disable-workspace-trust", base / "sample"]
    env = {k: v for k, v in os.environ.items() if not k.startswith(("GIT_", "VSCODE_", "ELECTRON_"))}
    env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull, GIT_TERMINAL_PROMPT="0")
    log = base / (phase + ".log")
    with log.open("wb") as stream:
        app = subprocess.Popen(cmd, cwd=base, stdout=stream, stderr=stream, env=env, start_new_session=True)
        try:
            yield app
        except Exception:
            print(log.read_text(errors="replace")[-1400:], file=sys.stderr)
            raise
        finally:
            if app.poll() is None:
                app.kill()
                app.wait(timeout=8)


def events(base, phase):
    path = base / (phase + ".jsonl")
    if not path.exists():
        return {}
    rows = [json.loads(row) for row in path.read_bytes().split(b"\n")[:-1]]
    for row in rows:
        if row["event"] == "error":
            raise RuntimeError(row["message"])
    return {row["event"]: row["at"] for row in rows}


def snapshots(base):
    found = {}
    for path in (base / "profile/Backups").glob("*/file/*"):
        if path.name.endswith(".vsctmp"):
            continue
        try:
            header, data = path.read_bytes().split(b"\n", 1)
        except FileNotFoundError:
            continue
        uri, meta = header.split(b" ", 1)
        name = Path(uri.decode()).stem
        if name in FILES:
            if json.loads(meta).get("jdeBase") != BASE_DIGEST:
                raise RuntimeError("incorrect disk baseline for " + name)
            found[name] = data.decode()
    return found


def run(binary, base, scenario, timeout):
    setup(base)
    final = ("x" * 20 if scenario == "continuous" else "") + "draft-old"
    first_ms, last_ms, observed = {}, {}, set()
    stop_after = int(scenario) if scenario.isdigit() else 1
    with editor(binary, base, scenario, "edit") as app:
        deadline = time.monotonic() + timeout + stop_after
        while time.monotonic() < deadline:
            status = events(base, "edit")
            now = int(time.time() * 1000)
            if "dirty" in status:
                copies = snapshots(base)
                for name, value in copies.items():
                    first_ms.setdefault(name, now - status["dirty"])
                    if value == final and "ready" in status:
                        last_ms.setdefault(name, now - status["ready"])
                if len(copies) == len(FILES) and len(set(copies.values())) == 1:
                    observed.add(next(iter(copies.values())))
            if "ready" in status:
                if scenario == "quit":
                    if app.wait(timeout=timeout) != 0:
                        raise RuntimeError("normal quit failed")
                    break
                if now >= status["ready"] + 1000 * stop_after:
                    if app.poll() is not None:
                        raise RuntimeError("editor exited before forced stop")
                    app.kill()
                    app.wait(timeout=8)
                    break
            if app.poll() is not None:
                raise RuntimeError("editor stopped before acknowledging edits")
            time.sleep(.01)
        else:
            raise TimeoutError("timed out waiting for confirmed edits")
    copies = snapshots(base)
    if copies != dict.fromkeys(FILES, final):
        raise RuntimeError(f"missing or stale backups {copies}")
    if scenario != "quit" and (len(last_ms) != len(FILES) or max(last_ms.values()) > 1000):
        raise RuntimeError(f"latest snapshot missed 1s target {last_ms}")
    if scenario == "continuous" and len(observed) < 2:
        raise RuntimeError("no intermediate snapshot during continuous typing")
    write(base / "sample/after.txt", "longer-external")
    with editor(binary, base, scenario, "restore") as app:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline and app.poll() is None:
            if "verified" in events(base, "restore"):
                return {"scenario": scenario, "ok": True, "firstMs": first_ms, "lastMs": last_ms,
                        "stopMs": now - status["ready"] if scenario != "quit" else None,
                        "distinctSnapshots": len(observed)}
            time.sleep(.05)
        raise TimeoutError("restoration not confirmed")


def main():
    # Unwind the active fixture on termination as well as Ctrl-C. The editor runs
    # in a separate session, so it would otherwise outlive a canceled runner.
    def stop(signum, _frame):
        raise SystemExit(128 + signum)

    signal.signal(signal.SIGTERM, stop)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--cases", choices=CASES, nargs="+", default=CASES)
    parser.add_argument("--timeout", type=int, default=45)
    parser.add_argument("--report", type=Path)
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    if not binary.is_file() or not os.access(binary, os.X_OK):
        parser.error("binary must be an executable file")
    results = []
    for case in args.cases:
        base = Path(tempfile.mkdtemp(prefix="jde-recovery-", dir="/private/tmp" if sys.platform == "darwin" else None)).resolve()
        print("Fixture", base, case, flush=True)
        try:
            result = run(binary, base, case, args.timeout)
        except Exception as error:
            result = {"scenario": case, "ok": False, "reason": str(error)}
        finally:
            if not args.keep:
                shutil.rmtree(base)
        print(json.dumps(result), flush=True)
        results.append(result)
        if args.report:
            write(args.report, results)
    return int(any(not row["ok"] for row in results))


if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
    from jde_serial import background_window, run_serially
    sys.exit(run_serially(main))
