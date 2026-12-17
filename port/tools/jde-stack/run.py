#!/usr/bin/env python3
"""Check file associations in the running workbench or time a large-document edit."""
import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

# Write small valid samples. Recognition does not imply a language server.
CASES = [
    ("hello.py", "python", "print(42)"), ("hello.js", "javascript", "console.log(42)"),
    ("hello.ts", "typescript", "const n: number = 42"), ("hello.rs", "rust", "fn main() {}"),
    ("hello.go", "go", "package main\nfunc main(){}"), ("Hello.kt", "kotlin", "fun main() = println(42)"),
    ("hello.swift", "swift", "print(42)"), ("Dockerfile", "dockerfile", "FROM scratch"),
    ("hello.dart", "dart", "void main() {print(42);}"), ("hello.c", "c", "int main(void){return 0;}"),
    ("hello.cpp", "cpp", "int main(){return 0;}"), ("hello.cs", "csharp", "class Hello {}"),
    ("Hello.java", "java", "class Hello {}"), ("hello.rb", "ruby", "puts 42"),
    ("hello.php", "php", "<?php echo 42;"), ("hello.pl", "perl", "print 42;"),
    ("hello.lua", "lua", "print(42)"), ("hello.sh", "shellscript", "echo 42"),
    ("hello.ps1", "powershell", "Write-Output 42"), ("hello.sql", "sql", "SELECT 42;"),
    ("hello.html", "html", "<b>JDE</b>"), ("hello.css", "css", "b {color:red}"),
    ("hello.scss", "scss", "$n: 42;"), ("hello.less", "less", "@n: 42;"),
    ("hello.jsx", "javascriptreact", "const el = <b />;"), ("hello.tsx", "typescriptreact", "const el = <b />;"),
    ("hello.yaml", "yaml", "name: JDE"), ("hello.json", "json", '{"name":"JDE"}'),
    ("hello.jsonc", "jsonc", "// comment\n{}"), ("hello.toml", "toml", 'name = "JDE"'),
    ("hello.xml", "xml", "<x/>"), ("hello.ini", "ini", "[JDE]"),
    ("hello.md", "markdown", "# Привет, JDE"), ("hello.tex", "latex", r"\section{JDE}"),
    ("hello.r", "r", "print(42)"), ("hello.jl", "julia", "println(42)"),
    ("hello.clj", "clojure", "(println 42)"), ("hello.fs", "fsharp", "printfn \"JDE\""),
    ("hello.groovy", "groovy", "println 42"), ("hello.diff", "diff", "+JDE"),
    ("Makefile", "makefile", "all:\n\t@echo JDE"), ("hello.bat", "bat", "@echo JDE"),
]


def write(file, data):
    file.parent.mkdir(exist_ok=True, parents=True)
    file.write_text(data if isinstance(data, str) else json.dumps(data), encoding="utf-8")


def setup(base, args, *, probe_script="probe.js"):
    root, extensions = base / "sample", base / "extensions"
    if args.size:
        write(root / "small.txt", "small")
        with (root / "big.txt").open("wb") as file:
            block = (b"a" * 1023 + b"\n") * 1024
            for _ in range(args.size):
                file.write(block)
    elif args.sdk:
        root.mkdir()
        shutil.copyfile(Path(__file__).with_name("sdk.py"), root / "sdk.py")
    else:
        for name, _, content in CASES:
            write(root / name, content)
        kotlin = next(args.extensions.glob("fwcd.kotlin-*/package.json"))
        shutil.copytree(kotlin.parent, extensions / kotlin.parent.name)
    write(base / "cases.json", {"languages": CASES, "size": args.size, "sdk": sys.executable if args.sdk else None, "path": os.environ["PATH"], "java": os.environ.get("JAVA_HOME")})
    name = "stack" if probe_script == "probe.js" else Path(probe_script).stem
    probe = extensions / f"jde.{name}-0.1.0"
    write(probe / "package.json", {
        "publisher": "jde", "name": name, "version": "0.1.0", "engines": {"vscode": "^1.100.0"},
        "main": "./" + probe_script, "activationEvents": ["*"],
    })
    shutil.copyfile(Path(__file__).with_name(probe_script), probe / probe_script)
    records = []
    for manifest in extensions.glob("*/package.json"):
        pkg = json.loads(manifest.read_text())
        records.append({"identifier": {"id": pkg["publisher"] + "." + pkg["name"]},
                        "version": pkg["version"], "relativeLocation": manifest.parent.name,
                        "location": {"$mid": 1, "scheme": "file", "path": str(manifest.parent)},
                        "metadata": {"source": "vsix", "targetPlatform": "universal"}})
    write(extensions / "extensions.json", records)
    write(base / "profile/User/settings.json", {
        "git.enabled": False, "update.mode": "none", "workbench.startupEditor": "none",
        "extensions.autoUpdate": False, "extensions.autoCheckUpdates": False,
        "files.autoSave": "off", "files.hotExit": "onExitAndWindowClose",
        "telemetry.telemetryLevel": "off", "kotlin.languageServer.enabled": False,
        "kotlin.debugAdapter.enabled": False, "typescript.disableAutomaticTypeAcquisition": True,
    })


def backup_matches(base, size):
    for item in (base / "profile/Backups").glob("*/file/*"):
        if not item.is_file() or item.stat().st_size <= size * 1048576:
            continue
        with item.open("rb") as file:
            header = file.readline()
            if b"big.txt" not in header or file.read(3) != b"JDE":
                continue
            actual = hashlib.file_digest(file, "sha256").digest()
        with (base / "sample/big.txt").open("rb") as original:
            if actual == hashlib.file_digest(original, "sha256").digest():
                return True
    return False


@contextmanager
def editor_process(binary, base):
    command = [binary, "--user-data-dir", base / "profile", "--shared-data-dir", base / "shared",
               "--extensions-dir", base / "extensions", "--skip-welcome", "--disable-workspace-trust", base / "sample"]
    env = {k: v for k, v in os.environ.items() if not k.startswith(("GIT_", "VSCODE_", "ELECTRON_"))}
    with (base / "run.log").open("wb") as stream:
        app = subprocess.Popen(command, cwd=base, stdout=stream, stderr=stream, env=env, start_new_session=True)
        try:
            yield app
        finally:
            if app.poll() is None:
                app.terminate()
                try:
                    app.wait(timeout=8)
                except subprocess.TimeoutExpired:
                    app.kill()
                    app.wait(timeout=5)


def measure(binary, base, size):
    background_window(base / "profile")
    events = base / "observed.jsonl"
    peak = 0
    dirty = backed = None
    with editor_process(binary, base) as app:
        end = time.monotonic() + 240
        while app.poll() is None and time.monotonic() < end:
            rows = [json.loads(row) for row in events.read_bytes().split(b"\n")[:-1]] if events.exists() else []
            if rows and rows[-1].get("done"):
                return {"sizeMiB": size, "peakEditorRssKiB": peak, "backupVerifiedMs": backed,
                        "checks": [r for r in rows if "ok" in r]}
            if size:
                current = subprocess.run(["ps", "-o", "rss=", "-p", str(app.pid)], capture_output=True, text=True)
                peak = max(peak, int(current.stdout.strip() or 0))
                if rows and dirty is None:
                    dirty = time.monotonic()
                if dirty is not None and backed is None and backup_matches(base, size):
                    backed = round((time.monotonic() - dirty) * 1000)
                    write(base / "backed-up", "verified")
            time.sleep(.05)
        raise RuntimeError("Editor stopped or timed out. " + (base / "run.log").read_text(errors="replace")[-1200:])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--sdk", action="store_true", help="run the platform SDKs through a JDE task")
    mode.add_argument("--size", type=int, choices=[10, 50, 100])
    parser.add_argument("--extensions", type=Path, help="directory with the verified Kotlin package")
    parser.add_argument("--report", type=Path, required=True)
    args = parser.parse_args()
    if not args.sdk and not args.size and not args.extensions:
        parser.error("Pass --extensions for language checks")
    with tempfile.TemporaryDirectory(prefix="jde-stack-", dir="/private/tmp" if sys.platform == "darwin" else None) as tmp:
        base = Path(tmp).resolve()
        setup(base, args)
        result = measure(args.binary.resolve(strict=True), base, args.size)
        if any(not row["ok"] for row in result["checks"]):
            print((base / "run.log").read_text(errors="replace")[-1400:], file=sys.stderr)
    write(args.report, result)
    failed = [row for row in result["checks"] if not row["ok"]]
    print(len(result["checks"]), "checked,", len(failed), "failed", failed)
    return int(bool(failed) or len(result["checks"]) != (1 if args.size else 19 if args.sdk else len(CASES)))


if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
    from jde_serial import background_window, run_serially
    sys.exit(run_serially(main))
