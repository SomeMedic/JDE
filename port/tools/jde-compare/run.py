#!/usr/bin/env python3
"""Compare installed macOS bundles on generated documents, one window at a time."""
import argparse
import csv
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
TOOLS = HERE.parent
APPS = {
    "JDE": TOOLS.parents[1] / "output/JDE.app/Contents/MacOS/jde",
    "VSCode": Path("/Applications/Visual Studio Code.app/Contents/MacOS/Code"),
}
RUNS = 6


def write(target, data):
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(data if isinstance(data, str) else json.dumps(data), encoding="utf-8")


def prepare(base):
    sample = base / "sample"
    write(sample / "scratch.txt", "")
    write(sample / "save.txt", "a" * 65535 + "\n")
    write(sample / "big.txt", ("a" * 1023 + "\n") * 10240)
    write(sample / "tsconfig.json", {
        "compilerOptions": {"strict": True, "module": "commonjs", "moduleResolution": "node",
                            "paths": {"@shared/*": ["./packages/shared/*"]}},
        "include": ["packages/**/*.ts"]
    })
    write(sample / "packages/shared/lib.ts", "export function increment(n: number) { return n + 1; }\n")
    write(sample / "packages/app/main.ts",
          'import { increment } from "@shared/lib";\nconst out = increment(3);\n'
          'const mistake: string = out;\nconst data = { alpha: out, beta: 7 };\ndata.\n')
    for i in range(1000):
        write(sample / f"packages/generated/{i // 50}/m{i}.ts", f"export const n{i} = {i};\n")
    settings = json.loads((HERE / "settings.json").read_text())
    write(base / "profile/User/settings.json", {**settings, "files.autoSave": "off",
                                                "typescript.disableAutomaticTypeAcquisition": True})
    probe = base / "extensions/jde.comparison-0.0.1"
    write(probe / "package.json", {"name": "comparison", "publisher": "jde", "version": "0.0.1",
                                   "engines": {"vscode": "^1.90.0"}, "main": "./probe.js", "activationEvents": ["*"]})
    shutil.copyfile(HERE / "probe.js", probe / "probe.js")
    write(base / "extensions/extensions.json", [{
        "identifier": {"id": "jde.comparison"}, "version": "0.0.1", "relativeLocation": probe.name,
        "location": {"$mid": 1, "scheme": "file", "path": str(probe)},
        "metadata": {"source": "vsix", "targetPlatform": "universal"},
    }])


def require_closed():
    for name in ("jde", "Code"):
        if subprocess.run(["pgrep", "-ix", name], stdout=subprocess.DEVNULL).returncode != 1:
            raise RuntimeError(f"Cannot confirm {name} is closed. Leaving all existing windows untouched.")


def measure(binary, base, tools):
    prepare(base)
    require_closed()
    result = base / "result.json"
    cmd = [binary, "--skip-welcome", "--skip-release-notes", "--disable-workspace-trust",
           "--user-data-dir", base / "profile", "--shared-data-dir", base / "shared",
           "--extensions-dir", base / "extensions", base / "sample"]
    with (base / "app.log").open("wb") as stream:
        write(base / "start", str(int(time.time() * 1000)))
        app = subprocess.Popen(cmd, cwd=base, stdout=stream, stderr=stream, start_new_session=True)
        pid = str(app.pid)
        sampler = None
        try:
            sampler = subprocess.Popen([tools / "bench-memory", "watch", pid], stdout=subprocess.PIPE, text=True)
            deadline = time.monotonic() + 100
            while not result.exists():
                if app.poll() is not None or time.monotonic() > deadline:
                    raise RuntimeError(f"App stopped or probe timed out (exit {app.poll()})")
                time.sleep(0.05)
            data = json.loads(result.read_text())
            if "error" in data:
                raise RuntimeError(data["error"])
        finally:
            try:
                if sampler:
                    sampler.terminate()
                    memory = sampler.communicate(timeout=10)[0].splitlines()
            finally:
                if app.poll() is None:
                    try:
                        subprocess.run([tools / "bench-window", "quit", pid], check=True, timeout=5)
                        app.wait(timeout=20)
                    finally:
                        if app.poll() is None:
                            app.kill()
                            app.wait()
    if app.returncode != 0 or sampler.returncode != 0 or not memory:
        raise RuntimeError(f"App or memory sampler failed ({app.returncode}, {sampler.returncode})")
    children = [row.split()[0] for row in memory[1:] if row.split()[0] != pid]
    until = time.monotonic() + 15
    while children and subprocess.run(["ps", "-p", ",".join(children), "-o", "pid="],
                                      stdout=subprocess.DEVNULL).returncode == 0:
        if time.monotonic() > until:
            raise RuntimeError("A child process is still running, stopping before opening another editor")
        time.sleep(0.1)
    peak, _, _, _, end, _, pressure, *_ = memory[0].split()
    if not int(end):
        raise RuntimeError("Empty memory sample")
    return {**data["timings"], "peak_mib": [int(peak)], "end_mib": [int(end)], "pressure": [int(pressure)]}


def actions(output, temp):
    for tool in ("bench-window", "bench-memory"):
        subprocess.run(["swiftc", "-O", TOOLS / (tool + ".swift"), "-o", temp / tool], check=True)
    subprocess.run([temp / "bench-memory", "selftest"], check=True)
    with (output / "actions.csv").open("x", newline="") as stream:
        writer = csv.writer(stream, lineterminator="\n")
        writer.writerow(["pair", "app", "metric", "samples"])
        for pair in range(RUNS + 1):
            order = list(APPS) if pair == 0 or pair % 2 else list(reversed(APPS))
            for name in order:
                print(f"actions {pair}/{RUNS} {name}", flush=True)
                with tempfile.TemporaryDirectory(dir=temp) as base:
                    values = measure(APPS[name], Path(base), temp)
                if pair:
                    for key, samples in values.items():
                        writer.writerow([pair, name, key, " ".join(map(str, samples))])
                    stream.flush()
                print(f"  passed, peak {values['peak_mib'][0]} MiB, end {values['end_mib'][0]} MiB", flush=True)


def main(output):
    for app in APPS.values():
        app.resolve(strict=True)
    for key in ("COLD", "VSCODE_SRC", "VSCODE_PORTABLE", "VSCODE_DEV", "BENCH_TRACE"):
        os.environ.pop(key, None)
    output.mkdir(parents=True, exist_ok=True)
    require_closed()
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        actions(output, Path(tmp))


if __name__ == "__main__":
    sys.path.insert(0, str(TOOLS))
    from jde_serial import run_serially
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="directory for the new actions.csv")
    args = parser.parse_args()
    run_serially(lambda: main(args.output.resolve()))
