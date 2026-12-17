"""Prepare the eight JDE workspaces and verify their toolchains without starting JDE.

Run with Python, Node, Cargo, Go, kotlinc, Java, Swift and Dart on PATH.
Supply --app for the TypeScript compiler shipped in JDE, or put tsc on PATH.
No dependency downloads are required. Use a new --out after editing a fixture.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]


def commands(app):
    tsc = ["tsc"]
    if app:
        tsc = ["node", str(app.resolve() / "Contents/Resources/app/extensions/node_modules/typescript/bin/tsc")]
    swift_options = ["--disable-sandbox", "--cache-path", ".build/cache", "--config-path", ".build/config",
                     "--security-path", ".build/security"]
    # The last command must run the project and print the fare for four stops.
    return {
        "python": [
            ["python3", "--version"],
            ["python3", "-B", "-m", "unittest", "-v", "test_transit"],
            ["python3", "-B", "main.py"],
        ],
        "javascript": [
            ["node", "--version"],
            ["node", "--test", "transit.test.js"],
            ["node", "main.js"],
        ],
        "typescript": [
            [*tsc, "--version"],
            [*tsc, "-p", "tsconfig.json"],
            ["node", "dist/transit.test.js"],
            ["node", "dist/main.js"],
        ],
        "rust": [
            ["cargo", "--version"],
            ["cargo", "test", "--offline"],
            ["cargo", "run", "--quiet", "--offline"],
        ],
        "go": [
            ["go", "version"],
            ["go", "test", "-count=1", "-v", "."],
            ["go", "run", "."],
        ],
        "kotlin": [
            ["kotlinc", "-version"],
            ["kotlinc", "src/main/kotlin", "src/test/kotlin", "-include-runtime", "-d", "routes.jar"],
            ["java", "-cp", "routes.jar", "TransitTestKt"],
            ["java", "-cp", "routes.jar", "MainKt"],
        ],
        "swift": [
            ["swift", "--version"],
            ["swift", "test", *swift_options],
            ["swift", "run", *swift_options, "Routes"],
        ],
        "dart": [
            ["dart", "--version"],
            ["dart", "pub", "get", "--offline"],
            ["dart", "analyze"],
            ["dart", "run", "test/transit_test.dart"],
            ["dart", "run", "bin/main.dart"],
        ],
    }


def prepare(language, output):
    source = HERE / "projects" / language
    project = output / "projects" / language
    if not project.exists():
        return shutil.copytree(source, project, ignore=shutil.ignore_patterns("__pycache__", ".DS_Store"))
    for path in source.rglob("*"):
        if not path.is_file() or "__pycache__" in path.parts or path.name == ".DS_Store":
            continue
        copy = project / path.relative_to(source)
        if not copy.is_file() or copy.read_bytes() != path.read_bytes():
            raise ValueError(f"{copy} differs from the fixture, use a fresh --out")
    return project


def run(output, app):
    output.mkdir(parents=True, exist_ok=True)
    sdk_home = output / "sdk-home"
    sdk_home.mkdir(exist_ok=True)
    env = dict(os.environ, GOPROXY="off", GOWORK="off", GOCACHE=str(output / "go-cache"),
               DART_SUPPRESS_ANALYTICS="true", CLANG_MODULE_CACHE_PATH=str(output / "clang-cache"))
    env.pop("CARGO_TARGET_DIR", None)
    report = {}
    for language, steps in commands(app).items():
        row = report[language] = {"ok": False, "steps": []}
        try:
            project = prepare(language, output)
            # Dart's analyzer stores state in ~/.dartServer even for dependency-free projects.
            project_env = dict(env, HOME=str(sdk_home)) if language == "dart" else env
            for args in steps:
                step = {"args": args}
                row["steps"].append(step)
                result = subprocess.run(args, cwd=project, env=project_env, text=True, capture_output=True, timeout=120)
                step.update(exit=result.returncode, stdout=result.stdout.strip()[-2000:],
                            stderr=result.stderr.strip()[-2000:])
                result.check_returncode()
            if result.stdout.strip() != "220":
                raise ValueError("Expected fare(4) to print 220")
            row["ok"] = True
        except (OSError, ValueError, subprocess.SubprocessError) as error:
            row["error"] = str(error)
        print(language, row.get("error", "OK"), flush=True)
        (output / "sdks.json").write_text(json.dumps(report, indent=2) + "\n")
    return int(any(not row["ok"] for row in report.values()))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=ROOT / "output/day17")
    parser.add_argument("--app", type=Path, help="Path to JDE.app containing TypeScript")
    options = parser.parse_args()
    sys.exit(run(options.out.resolve(), options.app))
