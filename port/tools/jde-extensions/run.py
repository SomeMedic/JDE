#!/usr/bin/env python3
"""Check JDE CLI installation, upgrades, restarts and rollback in an isolated macOS arm64 profile.

Usage: python3 port/tools/jde-extensions/run.py /path/to/JDE.app/Contents/MacOS/jde
Pass --vsix-dir to reuse pinned VSIX files. The first install in the default suite exercises Open VSX.
Pass --languages for the additional language set. --destination NEW_DIRECTORY retains the isolated
profile and extensions/ directory. The destination must not exist. Requires Python 3.11+ and curl.
By default only the CLI runs. --activation once starts one test window. --activation full checks
initial installation, upgrade, restart and rollback (two windows for --languages, four otherwise).
The companion jde-workflows language suite exercises symbol navigation and debugger breakpoints.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

HERE = Path(__file__).resolve().parent
JS = "ms-vscode.js-debug"
PREVIOUS = "1.140.1"
PREVIOUS_HASH = "7accf7857ea4f4717b6211a2b75f5b434faf477033203a8919b6d26b6abc1897"
# Version, SHA-256, source, public command to verify after activation.
PACKAGES = {
    JS: (
        "1.151.0", "d2192e1dc0475330b306f637e286189981f54ab498655e746a4d81aa3758a4a1",
        "https://open-vsx.org/api/ms-vscode/js-debug/1.151.0/file/ms-vscode.js-debug-1.151.0.vsix",
        "extension.js-debug.prettyPrint",
    ),
    "rust-lang.rust-analyzer": (
        "0.4.3153", "ca0568c273fb1829f1754f0b1cf24217b75b5a76c942af359d9a2a807db1effb",
        "https://open-vsx.org/api/rust-lang/rust-analyzer/darwin-arm64/0.4.3153/file/rust-lang.rust-analyzer-0.4.3153@darwin-arm64.vsix",
        "rust-analyzer.matchingBrace",
    ),
    "vadimcn.vscode-lldb": (
        "1.12.3", "2f114a990e1b368dd1dbd33c80c0e719767af2d228391ec0df0571c957f9ac91",
        "https://github.com/vadimcn/codelldb/releases/download/v1.12.3/codelldb-darwin-arm64.vsix",
        "lldb.showDisassembly",
    ),
}


def require(condition, detail):
    if not condition:
        raise RuntimeError(detail)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def packages(root, source, requested):
    local = {digest(path): path for path in source.glob("*.vsix") if path.is_file()} if source else {}
    for name, (version, checksum, url, _) in requested.items():
        target = root / f"{name}-{version}.vsix"
        if source:
            require(checksum in local, f"Missing or mismatched {name} {version} from {url}")
            shutil.copyfile(local[checksum], target)
        else:
            subprocess.run(["curl", "--fail", "--silent", "--show-error", "--location", "--proto", "=https",
                            "--proto-redir", "=https", "--retry", "2", "--max-time", "120",
                            "--output", target, url], check=True)
        require(digest(target) == checksum, f"Unexpected SHA-256 for {name} {version}")
        with zipfile.ZipFile(target) as archive:
            package = json.loads(archive.read("extension/package.json"))
        package_id = f"{package['publisher']}.{package['name']}".lower()
        require((package_id, package["version"]) == (name, version), f"Unexpected package {name} {version}")
        yield target


def check(args, base):
    requested = PACKAGES
    if args.languages:
        manifest = json.loads((HERE / "languages.json").read_text())
        requested = {name: (item["version"], item["sha256"], item["source"], item["command"])
                     for name, item in manifest.items()}
    profile, extensions, probe = base / "profile", base / "extensions", base / "probe"
    project, home = base / "project", base / "home"
    for folder in (profile / "User", extensions, probe, project, home / "Library/Caches"):
        folder.mkdir(parents=True)
    (profile / "User/settings.json").write_text(json.dumps({
        "update.mode": "none", "extensions.autoUpdate": "off", "extensions.autoCheckUpdates": False,
        "workbench.startupEditor": "none", "telemetry.telemetryLevel": "off", "git.enabled": False,
        "rust-analyzer.cargo.extraArgs": ["--offline"], "rust-analyzer.checkOnSave": False,
        "basedpyright.importStrategy": "useBundled", "python.pythonPath": shutil.which("python3") or "python3",
        "go.toolsManagement.checkForUpdates": "off", "go.toolsManagement.autoUpdate": False,
        "go.alternateTools": {"gopls": shutil.which("gopls")} if shutil.which("gopls") else {},
        "go.showWelcome": False, "go.survey.prompt": False,
        "dart.checkForSdkUpdates": False, "dart.promptToGetPackages": False,
        "swift.disableSwiftlyInstallPrompt": True, "swift.sourcekit-lsp.checkConfigurationSchema": False,
        "docker.extension.dockerEngineAvailabilityPrompt": False, "docker.lsp.telemetry": "off",
        # The extension ordinarily downloads a language server and debug adapter on first use.
        # Avoid implicit downloads in the isolated activation check.
        "kotlin.languageServer.enabled": bool(shutil.which("kotlin-language-server")),
        "kotlin.languageServer.path": shutil.which("kotlin-language-server") or "",
        "kotlin.debugAdapter.enabled": False,
    }))
    if args.languages:
        # fwcd.kotlin 0.2.36 asks to download both components on first activation
        # even with a custom server. Seed only this disposable profile's setup state.
        storage = profile / "User/globalStorage/fwcd.kotlin"
        storage.mkdir(parents=True)
        (storage / "config.json").write_text(json.dumps({"initialized": True}))
    (probe / "package.json").write_text(json.dumps({
        "name": "jde-install-test", "publisher": "jde-test", "version": "0.0.1",
        "engines": {"vscode": "^1.100.0"}, "main": "./probe.js",
    }))
    shutil.copyfile(HERE / "probe.js", probe / "probe.js")
    env = dict(os.environ, HOME=str(home), CFFIXED_USER_HOME=str(home), CARGO_NET_OFFLINE="true")
    env.update(GOPATH=str(home / "go"), GOCACHE=str(home / "go-cache"), DART_SUPPRESS_ANALYTICS="true")
    # golang.go attempts to install its vscgo telemetry helper even with auto-update disabled.
    # Keep module and toolchain downloads out of the isolated activation run.
    env.update(GOPROXY="off", GONOPROXY="none", GOTOOLCHAIN="local")
    env.pop("ELECTRON_RUN_AS_NODE", None)
    env.pop("VSCODE_CWD", None)
    flags = ["--user-data-dir", profile, "--shared-data-dir", base / "shared", "--extensions-dir", extensions]
    history = []

    def cli(*command):
        result = subprocess.run([args.binary, "cli.js", *flags, *command], cwd=base,
                                env=dict(env, ELECTRON_RUN_AS_NODE="1"), text=True,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=120)
        require(result.returncode == 0, result.stdout[-2400:])
        return result.stdout.strip()

    def installed(versions):
        listing = cli("--list-extensions", "--show-versions")
        expected = sorted(f"{name}@{version}" for name, version in versions.items())
        require(sorted(line for line in listing.splitlines() if "@" in line) == expected, listing)
        entries = json.loads((extensions / "extensions.json").read_text())
        by_id = {entry["identifier"]["id"].lower(): entry for entry in entries}
        require(len(entries) == len(by_id) == len(versions), "Duplicate or missing extensions")
        for name, version in versions.items():
            entry = by_id[name]
            directory = extensions / entry["relativeLocation"]
            require(directory.resolve().parent == extensions.resolve(), f"Unexpected location for {name}")
            manifest = json.loads((directory / "package.json").read_text())
            require(entry["version"] == manifest["version"] == version, f"Wrong installed version for {name}")
        return by_id

    def activate(phase, versions):
        entries = installed(versions)
        if args.activation == "none" or (args.activation == "once" and phase not in ("installed", "upgraded")):
            history.append({"phase": phase, "installed": dict(versions)})
            print("PASS CLI", phase, versions, flush=True)
            return
        expected = {name: {"directory": str(extensions / entries[name]["relativeLocation"]),
                           "version": version, "command": requested[name][3]} for name, version in versions.items()}
        (probe / "expected.json").write_text(json.dumps(expected))
        observed = probe / "observed.json"
        observed.unlink(missing_ok=True)
        cmd = [args.binary, *flags, "--force-disable-user-env", "--skip-welcome", "--disable-workspace-trust",
               f"--extensionDevelopmentPath={probe}", f"--extensionTestsPath={probe / 'probe.js'}", project]
        log = base / f"{phase}.log"
        with log.open("wb") as out:
            result = subprocess.run(cmd, cwd=base, env=env, stdout=out, stderr=out,
                                    timeout=60 + 30 * len(versions))
        statuses = json.loads(observed.read_text()) if observed.is_file() else {}
        require(result.returncode == 0 and statuses == versions,
                f"Activation failed after {phase}: {statuses}\n{log.read_text(errors='replace')[-3600:]}")
        history.append({"phase": phase, "activated": dict(versions)})
        print("PASS", phase, versions, flush=True)

    if not args.languages:
        cli("--install-extension", f"{JS}@{PREVIOUS}")
        initial = installed({JS: PREVIOUS})[JS]
        require(initial["metadata"]["source"] == "gallery" and initial["metadata"]["store"] == "open-vsx",
                "The first package did not come from Open VSX")
        previous = base / "rollback.vsix"
        shutil.copyfile(profile / "CachedExtensionVSIXs/open-vsx" / initial["relativeLocation"], previous)
        require(digest(previous) == PREVIOUS_HASH, "The Open VSX package changed")
        print("PASS Open VSX", JS, PREVIOUS, flush=True)
        activate("initial", {JS: PREVIOUS})
    versions = {name: package[0] for name, package in requested.items()}
    for package in packages(base, args.vsix_dir, requested):
        cli("--install-extension", package)
    entries = installed(versions)
    require(all(entry["metadata"]["source"] == "vsix" for entry in entries.values()), "Expected VSIX installs")
    activate("installed" if args.languages else "upgraded", versions)
    activate("restarted", versions)
    if not args.languages:
        cli("--install-extension", previous)
        installed(versions)  # Accidental downgrade without --force must be refused.
        cli("--install-extension", previous, "--force")
        activate("rollback", {**versions, JS: PREVIOUS})
    if args.report:
        args.report.write_text(json.dumps({"packages": requested, "history": history}, indent=2) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--vsix-dir", type=Path)
    parser.add_argument("--report", type=Path)
    parser.add_argument("--languages", action="store_true", help="install the pinned Open VSX language set")
    parser.add_argument("--activation", choices=["none", "once", "full"], default="none",
                        help="launch one test window or the full activation and restart suite")
    parser.add_argument("--destination", type=Path, help="retain the new, isolated profile in this new directory")
    args = parser.parse_args()
    args.binary = args.binary.resolve(strict=True)
    if args.destination:
        args.destination.mkdir(parents=True, exist_ok=False)
        check(args, args.destination.resolve())
    else:
        with tempfile.TemporaryDirectory(prefix="jde-extensions-") as directory:
            check(args, Path(directory).resolve())


if __name__ == "__main__":
    import sys
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
    from jde_serial import run_serially
    sys.exit(run_serially(main))
