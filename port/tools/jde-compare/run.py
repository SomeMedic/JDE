#!/usr/bin/env python3
"""Compare installed macOS bundles on generated documents, one window at a time."""
import argparse
import csv
from datetime import date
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

HERE = Path(__file__).resolve().parent
TOOLS = HERE.parent
APPS = {
    "JDE": Path(os.environ.get("JDE_BIN", TOOLS.parents[1] / "output/JDE.app/Contents/MacOS/jde")).resolve(),
    "VSCode": Path(os.environ.get("CODE_BIN", "/Applications/Visual Studio Code.app/Contents/MacOS/Code")).resolve(),
}
SOURCE_COMMIT = "c1c08d4bc39acf595a956a93846b9cd257d466af"
# Hash of relative paths, file contents and link targets, independent of mtimes.
SOURCE_DIGEST = "d3c244f6c3d9a8b585b48f2bcea455297b9a103eedc0e558f2b277eefef73b9b"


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
    for editor, binary in APPS.items():
        status = subprocess.run(["pgrep", "-ix", binary.name], stdout=subprocess.DEVNULL).returncode
        if status == 0:
            raise RuntimeError(f"{editor} is already running. Close it before comparing. No windows were closed.")
        if status != 1:
            raise RuntimeError(f"Cannot check if {editor} is closed. No windows were started.")


def export_fixture(source, folder):
    if (source / ".git").exists():
        folder.mkdir()
        with subprocess.Popen(["git", "-C", source, "archive", SOURCE_COMMIT], stdout=subprocess.PIPE) as archive:
            subprocess.run(["tar", "-xf", "-", "-C", folder], stdin=archive.stdout, check=True)
            if archive.wait() != 0:
                raise RuntimeError("Cannot export the pinned Code-OSS revision")
    else:
        # A tracked test fixture contains its own node_modules. Omit only the root install.
        shutil.copytree(source, folder, symlinks=True,
                        ignore=lambda path, _: ["node_modules"] if Path(path) == source else [])
    h = hashlib.sha256()
    for path in sorted(folder.rglob("*")):
        if path.is_symlink():
            contents = b"L" + os.fsencode(path.readlink())
        elif path.is_file():
            contents = b"F" + path.read_bytes()
        else:
            continue
        h.update(os.fsencode(path.relative_to(folder)) + b"\0" + hashlib.sha256(contents).digest())
    if h.hexdigest() != SOURCE_DIGEST:
        raise ValueError(f"Expected clean Code-OSS {SOURCE_COMMIT}, got fixture digest {h.hexdigest()}")


def build_info(binary):
    app = binary.parents[1] / "Resources/app"
    product = json.loads((app / "product.json").read_bytes())
    ts = json.loads((app / "extensions/node_modules/typescript/package.json").read_bytes())
    with binary.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    return {"version": product.get("jdeVersion", product["version"]), "commit": product["commit"],
            "sha256": digest, "extensions": len(list((app / "extensions").glob("*/package.json"))),
            "typescript": ts["version"]}


def startup(output, source, temp, builds):
    folder = temp / "vscode"
    export_fixture(source, folder)
    def info(*cmd):
        return subprocess.check_output(cmd, text=True, timeout=5).strip()
    machine = {"cpu": info("sysctl", "-n", "machdep.cpu.brand_string"),
               "cores": int(info("sysctl", "-n", "hw.logicalcpu")),
               "ramGiB": int(info("sysctl", "-n", "hw.memsize")) // (1 << 30),
               "os": info("sw_vers", "-productVersion"), "build": info("sw_vers", "-buildVersion")}
    metadata = {"date": date.today().isoformat(), "machine": machine,
                "apps": builds, "source": SOURCE_COMMIT, "startupFile": "README.md", "runs": int(os.environ["RUNS"]),
                "idleFrom": int(os.environ["IDLE_FROM"]), "idleSeconds": int(os.environ["IDLE_SECONDS"])}
    with (output / "series.json").open("x") as stream:
        json.dump(metadata, stream, indent=2)
        stream.write("\n")
    with (output / "startup.tsv").open("x") as stream:
        # bench-memory creates one new trace per launch. Bound each run, even if an
        # external helper hangs during shutdown. Signal only our own session.
        cmd = ["bash", TOOLS / "bench"]
        runner = subprocess.Popen(cmd, stdout=stream, start_new_session=True,
                                  env={**os.environ, "FOLDER": str(folder)})
        try:
            started = time.monotonic()
            traces = 0
            while runner.poll() is None:
                try:
                    runner.wait(timeout=1)
                except subprocess.TimeoutExpired:
                    count = len(list((output / "trace").glob("*.tsv")))
                    if count > traces:
                        traces, started = count, time.monotonic()
                    if time.monotonic() - started > 270:
                        raise TimeoutError(f"Startup probe stalled for 270 seconds (launch {traces})")
            if runner.returncode:
                raise subprocess.CalledProcessError(runner.returncode, cmd)
        finally:
            if runner.poll() is None:
                os.killpg(runner.pid, signal.SIGTERM)
                try:
                    runner.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    os.killpg(runner.pid, signal.SIGKILL)
                    runner.wait()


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


def actions(output, temp, runs):
    for tool in ("bench-window", "bench-memory"):
        subprocess.run(["swiftc", "-O", TOOLS / (tool + ".swift"), "-o", temp / tool], check=True)
    subprocess.run([temp / "bench-memory", "selftest"], check=True)
    with (output / "actions.csv").open("x", newline="") as stream:
        writer = csv.writer(stream, lineterminator="\n")
        writer.writerow(["pair", "app", "metric", "samples"])
        for pair in range(runs + 1):
            order = list(APPS) if pair == 0 or pair % 2 else list(reversed(APPS))
            for name in order:
                print(f"actions {pair}/{runs} {name}", flush=True)
                with tempfile.TemporaryDirectory(dir=temp) as base:
                    values = measure(APPS[name], Path(base), temp)
                if pair:
                    for key, samples in values.items():
                        writer.writerow([pair, name, key, " ".join(map(str, samples))])
                    stream.flush()
                print(f"  passed, peak {values['peak_mib'][0]} MiB, end {values['end_mib'][0]} MiB", flush=True)


def main(output, source):
    for app in APPS.values():
        app.resolve(strict=True)
    for key in ("COLD", "VSCODE_SRC", "VSCODE_PORTABLE", "VSCODE_DEV", "BENCH_TRACE"):
        os.environ.pop(key, None)
    output.mkdir(parents=True, exist_ok=True)
    require_closed()
    builds = {name: build_info(app) for name, app in APPS.items()}
    with tempfile.TemporaryDirectory(dir="/private/tmp") as tmp:
        if source:
            return startup(output, source.resolve(strict=True), Path(tmp), builds)
        series = output / "series.json"
        spec = json.loads(series.read_bytes()) if series.exists() else {"apps": builds, "runs": 6}
        if spec["apps"] != builds:
            raise RuntimeError("The installed applications changed after the startup test")
        actions(output, Path(tmp), spec["runs"])


if __name__ == "__main__":
    sys.path.insert(0, str(TOOLS))
    from jde_serial import run_serially
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="directory for the new actions.csv")
    parser.add_argument("--startup", type=Path, help="run the startup phase of compare.sh on the given source")
    args = parser.parse_args()
    run_serially(lambda: main(args.output.resolve(), args.startup))
