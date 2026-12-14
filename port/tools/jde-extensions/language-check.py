#!/usr/bin/env python3
"""Run real language-service requests in one disposable JDE test window.

Put gopls and kotlin-language-server on PATH before running. The extension
directory is the output of run.py --languages --destination .../profile.
Use --only python,go for a focused rerun. No package manager is required.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from jde_serial import run_serially


CASES = {
    "python": ("detachhead.basedpyright", "main.py",
               "def main() -> None:\n    jdeValue = 42\n    print(jdeValue)\n    print(jdeMissing)\n"),
    "go": ("golang.go", "main.go",
           "package main\nfunc main() {\n    jdeValue := 42\n    println(jdeValue)\n    println(jdeMissing)\n}\n"),
    "dart": ("dart-code.dart-code", "main.dart",
             "void main() {\n  final jdeValue = 42;\n  print(jdeValue);\n  print(jdeMissing);\n}\n"),
    "swift": ("swiftlang.swift-vscode", "Sources/JDEProbe/Probe.swift",
              "func verify() {\n    let jdeValue = 42\n    print(jdeValue)\n    print(jdeMissing)\n}\n"),
    "kotlin": ("fwcd.kotlin", "Main.kt",
               "fun main() {\n    val jdeValue = 42\n    println(jdeValue)\n    println(jdeMissing)\n}\n"),
    "dockerfile": ("docker.docker", "Dockerfile", "FROM scratch\nCO\n"),
    "lldb": ("llvm-vs-code-extensions.lldb-dap", "probe.c",
             "int main(void) {\n    int answer = 42;\n    return answer == 42 ? 0 : 1;\n}\n"),
}


def write(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(value if isinstance(value, str) else json.dumps(value, indent=2))


def copy_extensions(source, target, selected):
    pins = json.loads((HERE / "languages.json").read_text())
    wanted = {CASES[language][0] for language in selected}
    if "swift" in selected:
        wanted.add(CASES["lldb"][0])
    entries = []
    for entry in json.loads((source / "extensions.json").read_text()):
        name = entry["identifier"]["id"].lower()
        if name not in wanted:
            continue
        folder = (source / entry["relativeLocation"]).resolve(strict=True)
        if folder.parent != source or entry["version"] != pins[name]["version"]:
            raise ValueError(f"Unexpected extension path or version for {name}")
        dest = target / folder.name
        shutil.copytree(folder, dest)
        entry["relativeLocation"] = dest.name
        entry["location"] = {"$mid": 1, "scheme": "file", "path": str(dest)}
        entries.append(entry)
        wanted.remove(name)
    if wanted:
        raise ValueError(f"Missing extensions: {sorted(wanted)}")
    write(target / "extensions.json", entries)
    return {entry["identifier"]["id"].lower(): entry for entry in entries}


def settings():
    gopls = shutil.which("gopls")
    kotlin = shutil.which("kotlin-language-server")
    config = {
        "update.mode": "none", "extensions.autoUpdate": "off", "extensions.autoCheckUpdates": False,
        "workbench.startupEditor": "none", "telemetry.telemetryLevel": "off", "git.enabled": False,
        "basedpyright.importStrategy": "useBundled", "basedpyright.analysis.typeCheckingMode": "standard",
        "python.pythonPath": sys.executable, "go.showWelcome": False, "go.survey.prompt": False,
        "go.toolsManagement.checkForUpdates": "off", "go.toolsManagement.autoUpdate": False,
        "go.alternateTools": {"gopls": gopls} if gopls else {},
        "dart.checkForSdkUpdates": False, "dart.promptToGetPackages": False,
        "dart.runPubGetOnPubspecChanges": "never", "swift.disableSwiftlyInstallPrompt": True,
        "swift.sourcekit-lsp.checkConfigurationSchema": False, "swift.sourcekit-lsp.backgroundIndexing": "off",
        "kotlin.languageServer.enabled": bool(kotlin), "kotlin.languageServer.path": kotlin or "",
        "kotlin.debugAdapter.enabled": False, "docker.extension.dockerEngineAvailabilityPrompt": False,
        "docker.lsp.telemetry": "off", "docker.lsp.experimental.vulnerabilityScanning": False,
    }
    if dart := shutil.which("dart"):
        sdk = Path(dart).resolve().parent.parent
        if (sdk / "bin/cache/dart-sdk/bin/dart").is_file():
            sdk = sdk / "bin/cache/dart-sdk"
        config["dart.sdkPath"] = str(sdk)
    if lldb := shutil.which("lldb-dap") or shutil.which("lldb-dap", path="/Library/Developer/CommandLineTools/usr/bin"):
        config["lldb-dap.executable-path"] = lldb
    return config


def check(args, base, results):
    profile, home, project = base / "profile", base / "home", base / "project"
    probe, extensions = base / "probe", base / "extensions"
    entries = copy_extensions(args.extensions.resolve(strict=True), extensions, args.only)
    (home / "Library/Caches").mkdir(parents=True)
    (home / "tmp").mkdir()
    env = dict(os.environ, HOME=str(home), CFFIXED_USER_HOME=str(home), TMPDIR=str(home / "tmp"),
               GOPATH=str(home / "go"), GOCACHE=str(home / "go-cache"), GOPROXY="off",
               GONOPROXY="none", GOTOOLCHAIN="local", PUB_CACHE=str(home / "pub"),
               DART_SUPPRESS_ANALYTICS="true", FLUTTER_SUPPRESS_ANALYTICS="true",
               CLANG_MODULE_CACHE_PATH=str(home / "modules"), SWIFTPM_MODULECACHE_OVERRIDE=str(home / "modules"))
    for key in ("ELECTRON_RUN_AS_NODE", "VSCODE_CWD"):
        env.pop(key, None)
    config = settings()
    write(profile / "User/settings.json", config)
    # fwcd.kotlin asks about downloads even when using our local server.
    write(profile / "User/globalStorage/fwcd.kotlin/config.json", {"initialized": True})
    write(probe / "package.json", {"name": "language-probe", "publisher": "jde-test", "version": "0.0.1",
                                   "engines": {"vscode": "^1.100.0"}, "main": "./language-probe.js"})
    shutil.copyfile(HERE / "language-probe.js", probe / "language-probe.js")
    if "swift" in args.only:
        write(project / "Package.swift", '// swift-tools-version: 5.9\nimport PackageDescription\n'
              'let package = Package(name: "JDEProbe", targets: [.target(name: "JDEProbe")])\n')
    if "go" in args.only:
        write(project / "go.mod", "module example.invalid/jde\n\ngo 1.21\n")
    cases = []
    for language in args.only:
        name, file, text = CASES[language]
        write(project / file, text)
        entry = entries[name]
        case = {"language": language, "file": file, "id": name, "version": entry["version"],
                "directory": entry["location"]["path"]}
        if language == "go" and not config["go.alternateTools"]:
            case["error"] = "gopls is absent from PATH"
        if language == "kotlin" and not config["kotlin.languageServer.enabled"]:
            case["error"] = "kotlin-language-server is absent from PATH"
        if language == "lldb":
            try:
                subprocess.run(["cc", "-g", "-O0", file, "-o", "debug-example"], cwd=project, env=env,
                               check=True, timeout=30, capture_output=True, text=True)
            except (OSError, subprocess.SubprocessError) as error:
                case["error"] = str(getattr(error, "stderr", None) or error)[-500:]
        cases.append(case)
    write(probe / "cases.json", cases)
    cmd = [args.binary.resolve(strict=True), "--user-data-dir", profile, "--shared-data-dir", base / "shared",
           "--extensions-dir", extensions, "--force-disable-user-env", "--skip-welcome",
           "--disable-workspace-trust", f"--extensionDevelopmentPath={probe}",
           f"--extensionTestsPath={probe / 'language-probe.js'}", project]
    log = base / "editor.log"
    with log.open("wb") as stream:
        app = subprocess.Popen(cmd, cwd=base, env=env, stdout=stream, stderr=stream, start_new_session=True)
        try:
            results["exitCode"] = app.wait(timeout=args.timeout)
        except subprocess.TimeoutExpired:
            results["error"] = f"Editor timed out after {args.timeout} seconds"
        finally:
            if app.poll() is None:
                app.terminate()
                try:
                    app.wait(timeout=8)
                except subprocess.TimeoutExpired:
                    app.kill()
                    app.wait(timeout=5)
            observed = probe / "observed.json"
            if observed.exists():
                results["checks"] = json.loads(observed.read_text())
    if results.get("exitCode") != 0 or not all(results["checks"].get(k, {}).get("ok") for k in args.only):
        results["log"] = log.read_text(errors="replace")[-3500:].replace(str(base), "<test>")
        return 1
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--extensions", required=True, type=Path)
    parser.add_argument("--report", required=True, type=Path)
    parser.add_argument("--timeout", type=int, default=360)
    parser.add_argument("--only", type=lambda value: value.split(","), default=list(CASES))
    args = parser.parse_args()
    if args.timeout <= 0 or len(set(args.only)) != len(args.only) or set(args.only) - CASES.keys():
        parser.error("Use a positive timeout and unique languages from " + ", ".join(CASES))
    results = {"checks": {}}
    # Leave room for Unix-domain socket names under the isolated TMPDIR.
    parent = "/private/tmp" if sys.platform == "darwin" else None
    with tempfile.TemporaryDirectory(prefix="jde-l-", dir=parent) as directory:
        try:
            code = check(args, Path(directory).resolve(), results)
        except (OSError, ValueError, subprocess.SubprocessError) as error:
            results["error"] = str(error)
            code = 1
        finally:
            write(args.report, results)
            print(json.dumps(results, indent=2), flush=True)
    return code


if __name__ == "__main__":
    sys.exit(run_serially(main))
