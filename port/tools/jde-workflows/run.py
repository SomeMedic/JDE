#!/usr/bin/env python3
"""Exercise a packaged native editor through its real Bun extension host."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

import changes

HERE = Path(__file__).resolve().parent


def write(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    if not isinstance(data, str):
        data = json.dumps(data, ensure_ascii=False, indent=2)
    path.write_bytes(data.encode())


def git(folder, *args, data=None):
    return subprocess.check_output(
        ["git", "-C", folder, *args], input=data, text=True, timeout=15
    ).strip()


def snapshot(folder, text, parent=None):
    """Create fixture history exclusively in the temporary repository."""
    git(folder, "add", "-A")
    tree = git(folder, "write-tree")
    parents = ["-p", parent] if parent else []
    return git(folder, "commit-tree", tree, *parents, data=text + "\n")


def project(base):
    root = base / "sample"
    write(root / ".gitignore", "target/\nskipped/\n")
    write(root / "skipped" / "ignored.txt", "skip\n")
    write(root / "папка с пробелами" / "код.txt", "one\r\ntwo\r\n")
    write(root / "other.txt", "three\n")
    for fixture in ("branch", "removed", "renamed", "service", "extension", "edited", "quick", "service-rust"):
        write(root / (fixture + ".txt"), "initial")
    write(root / "outside.txt", "one")
    write(root / "draft.txt", "old")
    write(root / "conflict.txt", "old")
    write(root / "page.txt", "".join(f"line {i}\n" for i in range(600)))
    write(root / "stage.txt", "first\nmiddle\nlast\n")
    write(root / "merge.txt", "base\n")
    write(root / "tsconfig.json", {
        "compilerOptions": {"strict": True, "module": "commonjs", "moduleResolution": "node",
                            "paths": {"@shared/*": ["./packages/shared/*"]}},
        "include": ["packages/**/*.ts"]
    })
    write(root / "packages/shared/lib.ts", "export function increment(n: number) { return n + 1; }\n")
    write(root / "packages/app/main.ts",
          'import { increment } from "@shared/lib";\nconst out = increment(3);\n'
          'const mistake: string = out;\nconst data = { alpha: out, beta: 7 };\ndata.\n')
    write(root / "packages/app/auto.ts", "export {};\nincremen\n")
    write(root / "Cargo.toml", '[workspace]\nmembers = ["kit", "demo"]\nresolver = "2"\n')
    write(root / "kit/Cargo.toml", '[package]\nname = "kit"\nversion = "0.1.0"\nedition = "2021"\n')
    write(root / "kit/src/lib.rs", 'pub fn increment(n: i32) -> i32 { n + 1 }\n'
          '#[test]\nfn adds_one() { assert_eq!(increment(4), 5); std::fs::write("test-ran", "ok").unwrap(); }\n'
          '#[test]\nfn another() { std::fs::write("another-ran", "ok").unwrap(); }\n')
    write(root / "demo/Cargo.toml", '[package]\nname = "demo"\nversion = "0.1.0"\nedition = "2021"\n'
          '[dependencies]\nkit = { path = "../kit" }\n')
    write(root / "demo/src/main.rs", 'fn main() {\n    let answer = kit::increment(41);\n'
          '    println!("{answer}");\n}\n')
    write(root / "debug.ts", 'const answer: number = 42;\nconsole.log(answer);\n')
    write(root / "debug.js", 'const answer = 42;\nconsole.log(answer);\n//# sourceMappingURL=debug.js.map\n')
    write(root / "debug.js.map", {"version": 3, "file": "debug.js", "sources": ["debug.ts"],
                                    "names": [], "mappings": "AAAA;AACA"})
    tasks = []
    for name in ("success", "missing", "failure", "blocked"):
        task = {"label": "jde-" + name, "type": "process", "problemMatcher": [],
                "command": "/usr/bin/touch", "args": [str(base / (name + ".marker"))],
                "presentation": {"reveal": "never"}}
        if name == "failure":
            task.update(command="/usr/bin/false", args=[])
        if name in ("missing", "blocked"):
            task["dependsOn"] = ["jde-absent" if name == "missing" else "jde-failure"]
        tasks.append(task)
    # The same relative marker commands are cloned into both roots. Which file was
    # written proves the actual task working directory, independently of its API scope.
    for step in ("prepare", "build"):
        task = {"label": "jde-shared-" + step, "type": "process", "problemMatcher": [],
                "command": "/bin/sh", "args": ["-c", 'echo "$1" >> jde-task-order.txt', "jde", step],
                "presentation": {"reveal": "never"}}
        if step == "build":
            task["dependsOn"] = ["jde-shared-prepare"]
        tasks.append(task)
    write(base / "build-id.txt", "previous-build")
    write(base / "watch.input", "initial")
    # A real file watcher, bounded even when the cancellation check fails.
    tasks.append({
        "label": "jde-watch", "type": "process", "isBackground": True,
        "command": shutil.which("node") or "node",
        "args": ["-e", "const fs=require('node:fs'); const base=process.argv[1];"
                  "fs.watch(base+'.input',()=>{console.log('watch idle');fs.writeFileSync(base+'.idle','1')});"
                  "console.log('watch start');fs.writeFileSync(base+'.started','1');"
                  "setTimeout(()=>process.exit(3),20000)", str(base / "watch")],
        "problemMatcher": {"owner": "jde-watch", "pattern": {"regexp": "^(.+):(\\d+):(.+)$",
                           "file": 1, "line": 2, "message": 3},
                           "background": {"beginsPattern": "^watch start", "endsPattern": "^watch idle"}},
        "presentation": {"reveal": "never"},
    })
    tasks.append({
        "label": "jde-build-id", "type": "process", "problemMatcher": [],
        "command": "/bin/sh", "args": ["-c", 'printf "%s" "$1" > "$2"', "jde",
                                       "${command:jde.buildId}", str(base / "build-id.txt")],
        "presentation": {"reveal": "never"},
    })
    write(root / ".vscode/tasks.json", {"version": "2.0.0", "tasks": tasks})
    write(root / ".vscode/launch.json", {
        "version": "0.2.0",
        "configurations": [{"type": "jde-test-launch", "request": "launch", "name": "JDE member",
                            "preLaunchTask": "jde-shared-build"}],
        "compounds": [{"name": "JDE both", "preLaunchTask": "jde-shared-prepare",
                       "configurations": [{"folder": "second", "name": "JDE member"}, "JDE member"]}],
    })
    changes.seed(root, write)
    git(root, "init", "--quiet", "-b", "trunk")
    initial = snapshot(root, "Seed the workflow fixture")
    git(root, "update-ref", "refs/heads/trunk", initial)
    write(root / "merge.txt", "theirs\n")
    git(root, "update-ref", "refs/heads/topic", snapshot(root, "Incoming edit", initial))
    write(root / "merge.txt", "ours\n")
    git(root, "update-ref", "refs/heads/trunk", snapshot(root, "Local edit", initial))
    git(root, "clone", "--quiet", "--bare", "--local", ".", str(base / "remote.git"))
    git(root, "remote", "add", "origin", str(base / "remote.git"))
    git(root, "clone", "--quiet", "--local", str(base / "remote.git"), str(base / "second"))
    write(base / "multi.code-workspace", {"folders": [{"path": "sample"}, {"path": "second"}]})
    return root


def extensions(base, source):
    dest = base / "extensions"
    if source:
        shutil.copytree(source, dest, symlinks=False)
    for name, event in (("probe", "*"), ("exact", "workspaceContains:Cargo.toml"),
                        ("glob", "workspaceContains:**/kit/Cargo.toml")):
        folder = dest / f"jde.{name}-0.0.1"
        write(folder / "package.json", {
            "publisher": "jde", "name": name, "version": "0.0.1", "engines": {"vscode": "^1.90.0"},
            "main": "./probe.js", "activationEvents": [event],
            "contributes": {"views": {"explorer": [{"id": "jde.trustView", "name": "JDE Probe",
                                                     "when": "isWorkspaceTrusted"}]}} if name == "probe" else {},
            "capabilities": {"untrustedWorkspaces": {"supported": True}},
        })
        if name == "probe":
            for js in HERE.glob("*.js"):
                shutil.copyfile(js, folder / js.name)
        else:
            write(folder / "probe.js", "exports.activate = () => {};\n")
    metadata = []
    for pkg in sorted(dest.glob("*/package.json")):
        manifest = json.loads(pkg.read_text())
        folder = pkg.parent
        metadata.append({
            "identifier": {"id": manifest["publisher"] + "." + manifest["name"]},
            "version": manifest["version"], "relativeLocation": folder.name,
            "location": {"$mid": 1, "scheme": "file", "path": str(folder)},
            "metadata": {"source": "vsix", "targetPlatform": manifest.get("__metadata", {}).get("targetPlatform", "universal")},
        })
    write(dest / "extensions.json", metadata)


def launch(args, base, phase):
    events = base / f"{phase}.jsonl"
    log = base / f"{phase}.log"
    write(base / "run.json", {"phase": phase, "rust": args.require_rust, "debug": args.require_debug,
                               "node": shutil.which("node")})
    project_path = base / (f"{phase}.code-workspace" if phase in ("multi", "worktrees") else "sample")
    restricted = phase == "restricted"
    profile = base / ("restricted-profile" if restricted else "profile")
    shared = base / ("restricted-shared" if restricted else "shared")
    if phase != "crash":
        background_window(profile)
    cmd = [args.binary, "--user-data-dir", profile, "--shared-data-dir", shared,
           "--extensions-dir", base / "extensions", "--skip-welcome", "--force-disable-user-env"]
    if not restricted:
        cmd.append("--disable-workspace-trust")
    if phase not in ("empty", "reopen"):
        cmd.append(project_path)
    deadline = time.monotonic() + args.timeout
    if phase == "crash":
        print("Select Restart Extension Host in this temporary editor when prompted.", flush=True)
    with log.open("wb") as out:
        app = subprocess.Popen(cmd, cwd=base, stdout=out, stderr=out, start_new_session=True)
        try:
            while time.monotonic() < deadline and app.poll() is None:
                if events.exists() and events.read_bytes().endswith(b'{"done":true}\n'):
                    if phase == "empty" and app.wait(timeout=10) != 0:
                        raise RuntimeError("empty window did not quit normally")
                    break
                time.sleep(.2)
        finally:
            if app.poll() is None:
                app.terminate()
                try:
                    app.wait(timeout=8)
                except subprocess.TimeoutExpired:
                    app.kill()
                    app.wait(timeout=5)
    results = [json.loads(row) for row in events.read_text().splitlines()] if events.exists() else []
    if phase in ("folder", "changes") and "command '_chat.editSessions.accept' not found" in log.read_text(errors="replace"):
        results.insert(0, {"name": "33 Git stage callback", "ok": False, "detail": "absent edit session command"})
    if not results or not results[-1].get("done"):
        print(log.read_text(errors="replace")[-1800:], file=sys.stderr)
        results.append({"name": "runner", "ok": False, "detail": "premature exit or timeout"})
    for result in results:
        if result.get("done"):
            continue
        print("PASS" if result["ok"] else "FAIL", phase, result["name"], result.get("detail", ""), flush=True)
    return [dict(item, phase=phase) for item in results if "ok" in item]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--extensions-dir", type=Path, help="directory with unpacked extension subdirectories")
    parser.add_argument("--require-rust", action="store_true", help="run Cargo and rust-analyzer checks")
    parser.add_argument("--require-debug", action="store_true", help="run Node and optional Rust debugger checks")
    parser.add_argument("--restart-only", action="store_true", help="check the Rust language server before and after a crash")
    parser.add_argument("--keys-only", action="store_true", help="interactive keyboard and clipboard check on macOS")
    parser.add_argument("--empty-only", action="store_true", help="restore two editor groups without a project folder")
    parser.add_argument("--vim-only", action="store_true", help="test VSCodeVim from a separate extensions directory")
    parser.add_argument("--panel-only", action="store_true", help="limit the check to embedded extension panels")
    parser.add_argument("--changes-only", action="store_true", help="limit the check to Git, bulk changes, undo and search")
    parser.add_argument("--rename-only", action="store_true", help="only check Rust navigation and saved cross-crate rename")
    parser.add_argument("--multi-only", action="store_true", help="limit the check to multi-root task and host restart")
    parser.add_argument("--crash-host", action="store_true",
                        help="only run the interactive extension-host crash recovery test")
    parser.add_argument("--worktrees", action="store_true",
                        help="only test adding a linked Git worktree to an open workspace and staging in both trees")
    parser.add_argument("--report", type=Path, help="write JSON results outside the test directory")
    parser.add_argument("--timeout", type=int, default=220, help="seconds per editor launch")
    parser.add_argument("--keep", action="store_true", help="retain the temporary directory for triage")
    args = parser.parse_args()
    if sum((args.keys_only, args.restart_only, args.empty_only, args.vim_only, args.panel_only, args.changes_only, args.rename_only, args.multi_only, args.crash_host, args.worktrees)) > 1:
        parser.error("Choose only one standalone scenario")
    if args.vim_only and not args.extensions_dir:
        parser.error("--vim-only needs --extensions-dir with VSCodeVim")
    if (args.rename_only or args.restart_only) and (not args.require_rust or args.require_debug):
        parser.error("Rust scenarios need --require-rust and a standalone run")
    if args.worktrees and (args.crash_host or args.require_debug or args.require_rust or args.extensions_dir):
        parser.error("--worktrees is a standalone test without external extensions")
    if args.crash_host and (args.require_debug or args.require_rust or args.extensions_dir):
        parser.error("--crash-host is a standalone test without external extensions")
    if args.require_debug and not shutil.which("node"):
        parser.error("--require-debug needs Node.js on PATH")
    if args.timeout <= 0:
        parser.error("--timeout must be positive")
    args.binary = args.binary.resolve(strict=True)
    if not args.binary.is_file() or not os.access(args.binary, os.X_OK):
        parser.error("binary must be an executable file")
    # Leave enough space for the editor's Unix-domain socket below the profile.
    temp = "/private/tmp" if sys.platform == "darwin" and len(tempfile.gettempdir()) > 40 else None
    base = Path(tempfile.mkdtemp(prefix="jde-workflows-", dir=temp)).resolve()
    print("Fixture", base, flush=True)
    try:
        # Never inherit the developer's repo, index, signing, hooks or CLI mode.
        for key in list(os.environ):
            if key.startswith("GIT_") or key in ("ELECTRON_RUN_AS_NODE", "VSCODE_IPC_HOOK_CLI"):
                del os.environ[key]
        os.environ.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull, GIT_TERMINAL_PROMPT="0",
                          GIT_AUTHOR_NAME="Fixture", GIT_COMMITTER_NAME="Fixture", GIT_AUTHOR_EMAIL="test@example.invalid",
                          GIT_COMMITTER_EMAIL="test@example.invalid", CARGO_NET_OFFLINE="true",
                          CARGO_PROFILE_DEV_DEBUG="2", CARGO_TARGET_DIR=str(base / "sample/target"))
        root = project(base)
        if args.worktrees:
            # The linked checkout belongs exclusively to this disposable sample repository.
            git(root, "worktree", "add", "--quiet", "--detach", str(base / "linked"), "HEAD")
            write(base / "worktrees.code-workspace", {"folders": [{"path": "sample"}]})
        extensions(base, args.extensions_dir)
        settings = {
            "files.autoSave": "off", "files.hotExit": "onExitAndWindowClose",
            "update.mode": "none", "extensions.autoUpdate": False, "extensions.autoCheckUpdates": False,
            "git.autofetch": False, "workbench.startupEditor": "none", "telemetry.telemetryLevel": "off",
            "rust-analyzer.testExplorer": True, "typescript.disableAutomaticTypeAcquisition": True, "rust-analyzer.cargo.extraArgs": ["--offline"],
        }
        if args.require_rust:
            servers = list((base / "extensions").glob("*/server/rust-analyzer"))
            if len(servers) != 1:
                parser.error("--require-rust needs one extension with a bundled server/rust-analyzer")
            write(base / "analyzer-path", str(servers[0]))
            proxy = base / "analyzer-proxy"
            shutil.copyfile(HERE / "server.py", proxy)
            proxy.chmod(0o700)
            settings["rust-analyzer.server.path"] = str(proxy)
            for cmd in (["cargo", "test", "--workspace", "--offline"], ["cargo", "build", "--offline"]):
                subprocess.run(cmd, check=True, timeout=90, cwd=root)
            for marker in ("test-ran", "another-ran"):
                (root / "kit" / marker).unlink()
        write(base / "profile/User/settings.json", settings)
        results = []
        phases = ("crash",) if args.crash_host else ("folder", "restart", "multi", "restricted")
        if args.restart_only:
            phases = ("analyzer",)
        if args.keys_only:
            settings["window.zoomPerWindow"] = False
            settings["editor.accessibilitySupport"] = "off"
            write(base / "profile/User/settings.json", settings)
            phases = ("keys",)
            print("Page Down, Page Up, Cmd+=, Cmd+-, paste Привет JDE, Undo, Redo, Save.", flush=True)
        if args.empty_only:
            settings["window.restoreWindows"] = "all"
            write(base / "profile/User/settings.json", settings)
            phases = ("empty", "reopen")
        if args.vim_only:
            write(root / "vim.txt", "")
            phases = ("vim",)
        if args.panel_only:
            phases = ("panel",)
        if args.changes_only:
            phases = ("changes",)
        if args.rename_only:
            phases = ("rename",)
        if args.multi_only:
            phases = ("multi",)
        if args.worktrees:
            phases = ("worktrees",)
        for phase in phases:
            if phase == "restart":
                write(root / "draft.txt", "updated-after-stop")
            elif phase == "restricted":
                settings.update({"security.workspace.trust.enabled": True, "security.workspace.trust.startupPrompt": "never"})
                write(base / "restricted-profile/User/settings.json", settings)
            rows = launch(args, base, phase)
            results.extend(rows)
            if any(row["name"] in ("runner", "probe") and not row["ok"] for row in rows):
                break
        failed = [item for item in results if not item["ok"]]
        print(f"{len(results)-len(failed)} passed, {len(failed)} failed")
        if args.report:
            write(args.report, results)
        return int(bool(failed))
    finally:
        if not args.keep:
            shutil.rmtree(base)


if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
    from jde_serial import background_window, run_serially
    sys.exit(run_serially(main))
