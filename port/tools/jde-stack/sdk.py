"""Run real SDKs on disposable source files inside one JDE process task."""
import json
import os
from pathlib import Path
import subprocess
import sys

BASE = Path(__file__).resolve().parent
os.chdir(BASE)
env = dict(os.environ, GOPROXY="off", GOWORK="off", CARGO_NET_OFFLINE="true",
           GOCACHE=str(BASE / ".go-cache"), DART_SUPPRESS_ANALYTICS="true",
           CLANG_MODULE_CACHE_PATH=str(BASE / ".clang-cache"), JAVA_TOOL_OPTIONS="-Xmx512m")
SAMPLES = {
    "python": ("sum.py", "print(40 + 2)", [["python3", "sum.py"]]),
    "javascript": ("sum.js", "console.log(40 + 2)", [["node", "sum.js"]]),
    "typescript": ("sum.ts", "const n: number = 42; console.log(n)", [["node", "--experimental-strip-types", "sum.ts"]]),
    "rust": ("sum.rs", 'fn main(){println!("{}", 40+2);}', [["rustc", "sum.rs", "-o", "sum-rs"], ["./sum-rs"]]),
    "go": ("sum.go", 'package main\nimport "fmt"\nfunc main(){fmt.Println(40+2)}', [["go", "run", "sum.go"]]),
    "kotlin": ("Sum.kt", "fun main() = println(40+2)", [["kotlinc", "Sum.kt", "-include-runtime", "-d", "Sum.jar"],
                                                            ["java", "-jar", "Sum.jar"]]),
    "swift": ("sum.swift", "print(40+2)", [["swiftc", "sum.swift", "-o", "sum-swift"], ["./sum-swift"]]),
    "dart": ("sum.dart", "void main() {print(40+2);}", [["dart", "sum.dart"]]),
    "docker": ("compose.yaml", "services:\n  sample:\n    image: alpine\n    command: echo 42\n",
               [["docker", "compose", "-f", "compose.yaml", "-p", "jde-local", "config", "--format", "json"]]),
    "git": (".gitignore", ".go-cache/\n", [["git", "init", "-q"], ["git", "check-ignore", ".go-cache/42"]]),
    "ruby": ("sum.rb", "puts 40+2", [["ruby", "sum.rb"]]),
    "perl": ("sum.pl", "print 40+2;", [["perl", "sum.pl"]]),
    "java": ("Sum.java", "class Sum { public static void main(String[] args) { System.out.println(40+2); }}",
             [["java", "Sum.java"]]),
    "c": ("sum.c", '#include <stdio.h>\nint main(void){printf("%d",40+2);}', [["cc", "sum.c", "-o", "sum-c"], ["./sum-c"]]),
    "cpp": ("sum.cpp", '#include <iostream>\nint main(){std::cout << 40+2;}', [["c++", "sum.cpp", "-o", "sum-cpp"], ["./sum-cpp"]]),
    "sql": ("sum.sql", "select 40+2;", [["sqlite3", ":memory:", ".read sum.sql"]]),
    "shell": ("sum.sh", "echo $((40+2))", [["bash", "sum.sh"]]),
    "make": ("Makefile", "all:\n\t@echo 42\n", [["make"]]),
}
failed = False
for language, (filename, source, commands) in SAMPLES.items():
    Path(filename).write_text(source)
    row = {"language": language, "ok": False}
    try:
        for command in commands:
            result = subprocess.run(command, env=env, text=True, capture_output=True, timeout=90)
            if result.returncode:
                raise RuntimeError(result.stderr[:480] or result.stdout[:480] or str(result.returncode))
        stdout = result.stdout.strip()
        if language == "docker":
            match = json.loads(stdout)["services"]["sample"]["command"] == ["echo", "42"]
        else:
            match = stdout == (".go-cache/42" if language == "git" else "42")
        if not match:
            raise RuntimeError("Unexpected output " + stdout[:200])
        row["ok"] = True
    except Exception as error:
        row["error"] = str(error)
        failed = True
    print(language, "OK" if row["ok"] else "FAIL", flush=True)
    with Path("sdk.jsonl").open("a") as out:
        print(json.dumps(row), file=out)
sys.exit(int(failed))
