#!/usr/bin/env python3
"""Exercise one installed Mac bundle at a time, with disposable profiles and pinned VSIXs."""
import argparse
import json
import os
from pathlib import Path
import runpy
import shlex
import shutil
import subprocess as sp
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from jde_serial import background_window, run_serially

EXT = HERE.parent / "jde-extensions"
installer = runpy.run_path(str(EXT / "run.py"))
language = runpy.run_path(str(EXT / "language-check.py"))
DEBUG = installer["JS"]
PINS = {**installer["PACKAGES"], **{
    key: (v["version"], v["sha256"], v["source"], v["command"])
    for key, v in json.loads((EXT / "languages.json").read_text()).items()}}
previous = installer["PREVIOUS"]
old_debug = (previous, installer["PREVIOUS_HASH"], PINS[DEBUG][2].replace(PINS[DEBUG][0], previous), "")
PROJECTS = {
    "javascript": ("main.js", "transit.js", []),
    "typescript": ("main.ts", "transit.ts", []),
    "python": ("main.py", "transit.py", ["detachhead.basedpyright"]),
    "rust": ("src/main.rs", "src/transit.rs", ["rust-lang.rust-analyzer"]),
    "go": ("main.go", "transit.go", ["golang.go"]),
    "swift": ("Sources/Routes/main.swift", "Sources/Routes/Transit.swift",
              ["swiftlang.swift-vscode", "llvm-vs-code-extensions.lldb-dap"]),
    "dart": ("bin/main.dart", "lib/transit.dart", ["dart-code.dart-code"]),
    "kotlin": ("src/main/kotlin/Main.kt", "src/main/kotlin/Transit.kt", ["fwcd.kotlin"]),
}
SUITES = ["operations", "switch", "extensions", "runtime", *PROJECTS]
write = language["write"]


def require(ok, reason):
    if not ok:
        raise RuntimeError(reason)


class Day:
    def __init__(self, base, args, suite):
        self.base, self.args, self.suite = base, args, suite
        self.project = base / "sample"
        self.profile = base / "profile"
        self.extensions = base / "extensions"
        self.flags = ["--user-data-dir", self.profile, "--shared-data-dir", base / "shared",
                      "--extensions-dir", self.extensions]
        self.results = []
        home = base / "home"
        for directory in (self.extensions, home / "Library/Caches", home / "tmp"):
            directory.mkdir(parents=True)
        self.env = dict(os.environ, HOME=str(home), CFFIXED_USER_HOME=str(home), TMPDIR=str(home / "tmp"),
                        GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1", GIT_TERMINAL_PROMPT="0",
                        GOPATH=str(home / "go"), GOCACHE=str(home / "go-cache"), GOPROXY="off",
                        GONOPROXY="none", GOTOOLCHAIN="local", PUB_CACHE=str(home / "pub"),
                        DART_SUPPRESS_ANALYTICS="true", FLUTTER_SUPPRESS_ANALYTICS="true",
                        CLANG_MODULE_CACHE_PATH=str(home / "modules"), SWIFTPM_MODULECACHE_OVERRIDE=str(home / "modules"),
                        CARGO_NET_OFFLINE="true", JDE_DAY_NODE=shutil.which("node") or "node")
        for key in ("VSCODE_CWD", "CARGO_TARGET_DIR", "GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"):
            self.env.pop(key, None)
        config = language["settings"]()
        # SourceKit needs its project index for a cross-file rename. Follow the
        # Swift extension's default instead of the single-file probe override.
        config.pop("swift.sourcekit-lsp.backgroundIndexing", None)
        config.update({"git.enabled": suite == "operations", "git.autofetch": False,
                       "git.openRepositoryInParentFolders": "never", "window.restoreWindows": "all",
                       "rust-analyzer.cargo.extraArgs": ["--offline"], "rust-analyzer.checkOnSave": True,
                       "js/ts.implicitProjectConfig.checkJs": True, "js/ts.tsserver.useSyntaxServer": "never",
                       "typescript.disableAutomaticTypeAcquisition": True, "files.autoSave": "off"})
        write(self.profile / "User/settings.json", config)
        write(self.profile / "User/globalStorage/fwcd.kotlin/config.json", {"initialized": True})
        if suite in PROJECTS:
            shutil.copytree(HERE / "projects" / suite, self.project)
            self.build_task()
            if suite == "javascript":
                write(self.project / "jsconfig.json", {"compilerOptions": {"checkJs": True, "types": []}})
            if suite == "dart":
                self.execute(["dart", "pub", "get", "--offline"])
        else:
            self.project.mkdir()
        if suite == "operations":
            write(self.project / "day-primary.txt", "alpha\nbeta\n")
            write(self.project / "day-neighbor.txt", "untouched\n")
            for cmd in (["init", "-q"], ["config", "user.name", "JDE Test"],
                        ["config", "user.email", "test@example.invalid"], ["config", "core.hooksPath", os.devnull],
                        ["config", "commit.gpgsign", "false"], ["add", "."], ["commit", "-qm", "Initial fixture"]):
                self.execute(["git", *cmd])
        if suite == "switch":
            write(self.project / "first.txt", "one\ntwo\nthree\n")
            write(base / "second/other.txt", "four\n")
            # Reproduce Darwin's Unix socket limit even when the profile itself is short.
            tmp = home / "tmp" / ("long-macos-temporary-directory-" * 3)
            tmp.mkdir()
            self.env["TMPDIR"] = str(tmp)

    def build_task(self):
        # Execute the very same SDK tests and entry point through JDE's task runner.
        commands = runpy.run_path(str(HERE / "projects.py"))["commands"](self.args.app)[self.suite][1:]
        script = self.base / "build.sh"
        lines = ["set -e", "cd " + shlex.quote(str(self.project))]
        for command in commands:
            lines.append(shlex.join(command))
        lines[-1] += " > " + shlex.quote(str(self.base / "program.out"))
        write(script, "\n".join(lines) + "\n")
        task = {"label": "jde-day-build", "type": "process", "problemMatcher": [],
                "command": "/bin/sh", "args": [str(script)], "presentation": {"reveal": "never"}}
        write(self.project / ".jde/tasks.json", {"version": "2.0.0", "tasks": [task]})

    def execute(self, cmd, **env):
        proc = sp.run(cmd, cwd=self.project, env={**self.env, **env}, stdout=sp.PIPE,
                      stderr=sp.STDOUT, text=True, timeout=100)
        require(proc.returncode == 0, proc.stdout[-1500:])
        return proc.stdout

    def cli(self, *args):
        return self.execute([self.args.binary, "cli.js", *self.flags, *args], ELECTRON_RUN_AS_NODE="1")

    def install(self, name, pin=None):
        pin = pin or PINS[name]
        cache = self.args.vsix / f"{name}-{pin[0]}.vsix"
        if not cache.exists():
            next(installer["packages"](self.args.vsix, None, {name: pin}))
        require(installer["digest"](cache) == pin[1], f"SHA-256 mismatch for {cache.name}")
        self.cli("--install-extension", cache)
        expected = f"{name}@{pin[0]}"
        listing = self.cli("--list-extensions", "--show-versions").lower().splitlines()
        require([line for line in listing if line.startswith(name + "@")] == [expected], listing)
        if name == "golang.go" and (tool := os.environ.get("JDE_DAY_VSCGO")):
            # The Go extension normally runs go install during activation. Keep
            # GOPROXY off and provision its matching helper in this profile only.
            tool = Path(tool).resolve(strict=True)
            info = self.execute(["go", "version", "-m", tool])
            module = "github.com/golang/vscode-go"
            require(f"\tpath\t{module}/vscgo\n" in info and f"\tmod\t{module}\tv{pin[0]}\t" in info,
                    f"Expected vscgo v{pin[0]}")
            entries = json.loads((self.extensions / "extensions.json").read_text())
            locations = [entry["relativeLocation"] for entry in entries if entry["identifier"]["id"].lower() == name]
            require(len(locations) == 1, "Expected one Go extension in the temporary profile")
            folder = (self.extensions / locations[0] / "bin").resolve()
            require(folder.is_relative_to(self.extensions), "Invalid Go extension directory")
            folder.mkdir(exist_ok=True)
            with tool.open("rb") as source, (folder / "vscgo").open("xb") as target:
                shutil.copyfileobj(source, target)
            (folder / "vscgo").chmod(0o700)
        self.results.append({"name": "installed", "detail": expected})

    def probe(self):
        folder = self.extensions / "jde.day-0.0.1"
        write(folder / "package.json", {"publisher": "jde", "name": "day", "version": "0.0.1",
                                       "engines": {"vscode": "^1.100.0"}, "main": "./probe.js",
                                       "activationEvents": ["*"]})
        for js in HERE.glob("*.js"):
            shutil.copyfile(js, folder / js.name)
        index = self.extensions / "extensions.json"
        entries = json.loads(index.read_text()) if index.exists() else []
        entries = [e for e in entries if e["identifier"]["id"] != "jde.day"]
        entries.append({"identifier": {"id": "jde.day"}, "version": "0.0.1", "relativeLocation": folder.name,
                        "location": {"$mid": 1, "scheme": "file", "path": str(folder)},
                        "metadata": {"source": "vsix", "targetPlatform": "universal"}})
        write(index, entries)

    def launch(self, phase, *extra, binary=None, **options):
        self.probe()
        write(self.base / "control.json", {"phase": phase, **options})
        background_window(self.profile)
        cmd = [binary or self.args.binary, *self.flags, "--skip-welcome", "--disable-workspace-trust",
               "--force-disable-user-env", *extra, self.project]
        log = self.args.reports / f"{phase}.log"
        events = self.base / f"{phase}.jsonl"
        with log.open("wb") as stream:
            app = sp.Popen(cmd, cwd=self.base, env=self.env, stdout=stream, stderr=stream, start_new_session=True)
            deadline = time.monotonic() + self.args.timeout
            try:
                while app.poll() is None and time.monotonic() < deadline:
                    if events.exists() and events.read_bytes().endswith(b'{"done":true}\n'):
                        try:
                            app.wait(timeout=8)
                        except sp.TimeoutExpired:
                            pass
                        break
                    time.sleep(.15)
            finally:
                if app.poll() is None:
                    app.terminate()
                    try:
                        app.wait(timeout=6)
                    except sp.TimeoutExpired:
                        app.kill()
                        app.wait()
        rows = [json.loads(s) for s in events.read_text().splitlines()] if events.exists() else []
        self.results.extend(dict(event, phase=phase) for event in rows if "name" in event)
        for event in rows:
            require("error" not in event, event.get("error"))
        require(rows and rows[-1].get("done"), f"{phase} incomplete, see {log.name}")
        require(app.returncode == 0, f"{phase} exit {app.returncode}, see {log.name}")

    def run(self):
        if self.suite in PROJECTS:
            main, target, packages = PROJECTS[self.suite]
            for package in packages:
                self.install(package)
            self.launch(self.suite, file=main, target=target, extension=packages[0] if packages else "vscode.typescript-language-features")
        elif self.suite == "operations":
            self.launch("first")
            self.launch("reopen")
            if self.args.previous:
                old = (self.args.previous / "Contents/MacOS/jde").resolve(strict=True)
                self.launch("legacy", binary=old)
                source = self.base / "old-profile"
                self.profile.rename(source)
                saved = (source / "User/settings.json").read_bytes()
                self.execute([sys.executable, "-B", HERE.parent / "jde-migrate-profile",
                              "--source", source, "--destination", self.profile, "--apply"])
                self.launch("migrated")
                require((source / "User/settings.json").read_bytes() == saved, "modified previous profile")
                self.results.append({"name": "retained original profile", "detail": self.args.previous.name})
        elif self.suite == "extensions":
            self.install(DEBUG, old_debug)
            self.launch("installed", version=old_debug[0])
            self.install(DEBUG)
            self.launch("updated", version=PINS[DEBUG][0])
            self.launch("disabled", "--disable-extension", DEBUG)
            self.launch("enabled", version=PINS[DEBUG][0])
            self.cli("--uninstall-extension", DEBUG)
            require(DEBUG not in self.cli("--list-extensions").lower(), "extension still installed")
            self.launch("removed")
        else:
            if self.suite == "runtime":
                self.install(DEBUG)
            self.launch(self.suite)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path)
    parser.add_argument("--reports", type=Path, required=True)
    parser.add_argument("--vsix", type=Path, required=True)
    parser.add_argument("--previous", type=Path, help="optionally run a migration from this previous JDE.app")
    parser.add_argument("--timeout", type=int, default=180)
    parser.add_argument("--only", nargs="+", choices=SUITES, default=SUITES)
    args = parser.parse_args()
    if args.timeout <= 0:
        parser.error("--timeout must be positive")
    args.binary = (args.app / "Contents/MacOS/jde").resolve(strict=True)
    for folder in (args.reports, args.vsix):
        folder.mkdir(parents=True, exist_ok=True)
    args.vsix = args.vsix.resolve()
    return run_serially(lambda: run(args))


def run(args):
    failures = []
    for suite in args.only:
        print("RUN", suite, flush=True)
        day = None
        report = {"suite": suite, "sha256": installer["digest"](args.binary)}
        try:
            with tempfile.TemporaryDirectory(prefix="jde-day-", dir="/private/tmp") as temp:
                day = Day(Path(temp).resolve(), args, suite)
                day.run()
            report["ok"] = True
        except (OSError, ValueError, RuntimeError, sp.SubprocessError) as error:
            report.update(ok=False, error=str(error))
            failures.append(suite)
        report["checks"] = day.results if day else []
        write(args.reports / f"{suite}.json", report)
        print("PASS" if report["ok"] else "FAIL", suite, len(report["checks"]), report.get("error", "")[:520], flush=True)
    return int(bool(failures))


if __name__ == "__main__":
    sys.exit(main())
