#!/usr/bin/env python3
"""Exercise the real JDE module CLI and sandbox against disposable local profiles."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import select
import subprocess
import tempfile


EXAMPLE = Path(__file__).resolve().parent / "example"
SDK = EXAMPLE.parents[3] / "native" / "crates" / "jde-module-sdk"
README = "sample.readme"
PROBE = "sample.probe"


def check(cli: Path, example: Path, work: Path, live_https: bool) -> None:
    probe = example.with_name("jde-module-probe")
    for binary in (cli, example, probe):
        if not binary.is_file() or not os.access(binary, os.X_OK):
            raise RuntimeError(f"Missing executable {binary}. Build the CLI and both example binaries.")
    project = work / "Sample project"
    project.mkdir()
    document = project / "README.md"
    original = "JDE\nHello world\nПривет мир\n"
    document.write_text(original, encoding="utf-8")
    (project / "Guide.md").write_text("Another document\n", encoding="utf-8")
    private = work / "publisher.key"
    profile = work / "A" / "modules"
    alternate = work / "B" / "modules"
    env = {
        "PATH": "/usr/bin:/bin:/usr/sbin:/sbin",
        "HOME": str(work),
        "TMPDIR": str(work),
        "JDE_PROBE_SENTINEL": "outside-the-module",
    }

    def run(*args, fail=False, root=profile):
        options = ["--root", root] if root else []
        result = subprocess.run(
            [cli, *options, *args], cwd=work, env=env, input="", encoding="utf-8",
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=30,
        )
        if result.returncode < 0 or bool(result.returncode) != fail:
            raise AssertionError(f"{args[0]} exited {result.returncode}: {result.stderr.strip()}")
        return result

    def output(*args, **kwargs):
        return json.loads(run(*args, **kwargs).stdout)

    trusted = ("--project", project, "--trusted")

    def invoke(module, command, *args, fail=False):
        result = run("invoke", module, command, *trusted, *args, fail=fail)
        if not fail:
            return json.loads(result.stdout)

    scaffold = work / "starter"
    run("init", "sample.starter", scaffold, SDK, root=None)
    assert json.loads((scaffold / "module.json").read_text())["id"] == "sample.starter"
    assert (scaffold / "src/main.rs").is_file()
    public = run("keygen", private, root=None).stdout.strip()
    assert re.fullmatch("[0-9a-f]{64}", public)
    assert private.stat().st_mode & 0o077 == 0
    run("keygen", private, fail=True, root=None)

    def publish(manifest, executable):
        source = work / f"{manifest['id']}-{manifest['version']}.json"
        source.write_text(json.dumps(manifest), encoding="utf-8")
        package = source.with_suffix(".jdemod")
        run("pack", source, executable, private, package, root=None)
        metadata = Path(str(package) + ".json")
        run("source", "add", metadata, public)
        return package

    manifest = json.loads((EXAMPLE / "module.json").read_text(encoding="utf-8"))
    assert manifest["id"] == README
    sample = publish(manifest, example)
    assert [item["manifest"]["id"] for item in output("catalog")] == [README]
    other_key = run("keygen", work / "other.key", root=None).stdout.strip()
    run("source", "add", Path(str(sample) + ".json"), other_key, fail=True)
    assert output("list") == []
    run("install", README, "1.0.0", fail=True)
    assert output("list") == []
    run("install", README, "1.0.0", "--grant", "read_project")
    assert output("list", root=alternate) == [] and output("catalog", root=alternate) == []
    assert output("invoke", README, "last") == "No counts yet"
    run("invoke", README, "summary", "--project", project, fail=True)
    result = run("invoke", README, "summary", *trusted)
    assert "10% Reading document" in result.stderr and "100% Done" in result.stderr
    assert json.loads(result.stdout) == "Lines: 3 · Words: 5"
    assert output("invoke", README, "last", "--ru") == "Строк: 3 · Слов: 5"
    run("set", README, "document", "true", fail=True)
    run("set", README, "document", '"Guide.md"')
    assert invoke(README, "summary") == "Lines: 1 · Words: 2"
    print("Signed catalog, explicit consent, profile isolation, workspace trust, progress and settings passed.")

    probe_manifest = {
        **manifest,
        "id": PROBE,
        "name": {"en": "Test probe", "ru": "Проверка"},
        "permissions": ["read_project", "invoke_module"],
        "settings": [],
        "commands": [
            {"id": cmd, "title": {"en": cmd, "ru": cmd}}
            for cmd in ("direct", "peer", "write", "crash", "ping", "cycle", "wait", "ask", "tool", "https")
        ],
    }
    publish(probe_manifest, probe)
    run("install", PROBE, "1.0.0", "--grant", "read_project,invoke_module")
    direct = invoke(PROBE, "direct", "--args", json.dumps({"file": str(document)}))
    assert direct == dict.fromkeys(["denied", "isolated", "write", "fork", "bind"], True), direct
    assert not Path(str(document) + ".probe").exists()
    assert "invocation_cycle" in run("invoke", PROBE, "cycle", *trusted, fail=True).stderr
    assert invoke(PROBE, "ask") == "dismissed"
    assert invoke(PROBE, "ask", "--answers", '["Max","Blue"]') == "Max · Blue"
    invoke(PROBE, "ask", "--answers", '["Max","Red"]', fail=True)
    for cooperative in [True, False]:
        cmd = [cli, "--root", profile, "invoke", PROBE, "wait", *trusted,
               "--args", json.dumps({"cooperative": cooperative})]
        with subprocess.Popen(cmd, cwd=work, env=env, encoding="utf-8", stderr=subprocess.PIPE,
                              stdout=subprocess.PIPE, stdin=subprocess.DEVNULL) as proc:
            try:
                assert select.select([proc.stderr], [], [], 5)[0]
                assert "Ready" in proc.stderr.readline()
                assert "module_busy" in run("invoke", PROBE, "ping", fail=True).stderr
                run("disable", PROBE)
                out, err = proc.communicate(timeout=5)
                assert proc.returncode == 1 and "cancelled" in err and not out, err
                run("enable", PROBE)
                assert invoke(PROBE, "ping") == "pong"
            finally:
                if proc.poll() is None:
                    proc.kill()
    print("Cyclic calls blocked. Both cooperative cancellation and forced shutdown passed.")
    assert invoke(PROBE, "peer") == "Lines: 1 · Words: 2"
    invoke(PROBE, "crash", fail=True)
    assert invoke(PROBE, "ping") == "pong"
    run("disable", README)
    invoke(README, "summary", fail=True)
    assert invoke(PROBE, "peer") == "unavailable"
    run("enable", README)
    assert invoke(PROBE, "peer") == "Lines: 1 · Words: 2"
    print("Process sandbox, module calls, crash recovery and disabled peer handling passed.")

    note = project / "note.txt"
    invoke(PROBE, "write", fail=True)
    assert not note.exists()
    probe_manifest["version"] = "1.1.0"
    probe_manifest["permissions"].extend(["write_project", "network", "run_process"])
    upgrade = publish(probe_manifest, probe)
    update = ("update", PROBE, "1.1.0")
    run(*update, fail=True)
    run(*update, "--grant", "write_project", fail=True)
    approved = (*update, "--grant", "write_project,network,run_process")
    with upgrade.open("r+b") as package:
        package.seek(-1, os.SEEK_END)
        last = package.read(1)
        package.seek(-1, os.SEEK_END)
        package.write(bytes([last[0] ^ 1]))
    run(*approved, fail=True)
    assert invoke(PROBE, "ping") == "pong"
    invoke(PROBE, "write", fail=True)
    assert not note.exists()
    with upgrade.open("r+b") as package:
        package.seek(-1, os.SEEK_END)
        package.write(last)
    run(*approved)
    invoke(PROBE, "tool", fail=True)
    run("allow-tool", PROBE, "echo", "/bin/echo", "hello")
    assert invoke(PROBE, "tool") == "hello\n"
    run("revoke-tool", PROBE, "echo")
    invoke(PROBE, "tool", fail=True)
    if live_https:
        assert invoke(PROBE, "https") == 200
        print("Brokered HTTPS GET passed without a token.")
    expected = invoke(PROBE, "write")
    assert note.read_bytes() == b"Updated"
    assert expected == hashlib.sha256(note.read_bytes()).hexdigest()
    note.write_text("External change", encoding="utf-8")
    invoke(PROBE, "write", "--args", json.dumps({"expected": expected}), fail=True)
    assert note.read_bytes() == b"External change"
    run("rollback", PROBE)
    note.unlink()
    invoke(PROBE, "write", fail=True)
    assert not note.exists()
    print("Update consent, corrupt package rejection, write conflicts and rollback passed.")

    run("remove", README)
    assert invoke(PROBE, "peer") == "unavailable"
    assert [item["manifest"]["id"] for item in output("list")] == [PROBE]
    run("install", README, "1.0.0", "--grant", "read_project")
    assert output("settings", README)["document"] == "Guide.md"
    assert output("invoke", README, "last") == "Lines: 1 · Words: 2"
    run("remove", README, "--purge")
    run("install", README, "1.0.0", "--grant", "read_project")
    assert output("settings", README)["document"] == "README.md"
    assert output("invoke", README, "last") == "No counts yet"
    run("remove", README, "--purge")
    run("remove", PROBE, "--purge")
    assert output("list") == []
    assert document.read_text(encoding="utf-8") == original
    print("Optional data retention, purge and project integrity passed.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--live-https", action="store_true", help="Also request the public example.com page without credentials.")
    parser.add_argument("--cli", type=Path, required=True, help="Path to jde-module")
    parser.add_argument("--example", type=Path, required=True, help="Path to jde-readme alongside jde-module-probe")
    args = parser.parse_args()
    if not __debug__:
        parser.error("Enable assertions by running Python without -O.")
    if platform.system() != "Darwin" or platform.machine() != "arm64":
        parser.error("This test uses the sample's macOS Apple silicon manifest.")
    with tempfile.TemporaryDirectory(prefix="jde-modules-") as directory:
        check(args.cli.resolve(), args.example.resolve(), Path(directory).resolve(), args.live_https)
