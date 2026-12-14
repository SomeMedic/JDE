#!/usr/bin/env bash
# Run from the JDE root. Keep the samples, remove only the exported fixture.
set -euo pipefail
source port/tools/gui-lock.sh
export PORT_GUI_LOCK_HELD=1
source_repo=${1:?pass the path to the local Code-OSS 1.150.0 git checkout}
export BT
BT=$(mktemp -d /private/tmp/jde-compare.XXXXXXXX)
echo "Results: $BT"
mkdir "$BT/vscode" "$BT/trace"
git -C "$source_repo" archive c1c08d4bc39acf595a956a93846b9cd257d466af | tar -xf - -C "$BT/vscode"
unset COLD ELECTRON_RUN_AS_NODE VSCODE_GPUI_EXTENSIONS VSCODE_GPUI_APP_ROOT VSCODE_SRC VSCODE_PORTABLE VSCODE_DEV VSCODE_IPC_HOOK_CLI
export JDE_BIN="$PWD/output/JDE.app/Contents/MacOS/jde"
export CODE_BIN="/Applications/Visual Studio Code.app/Contents/MacOS/Code"
# The bench child shell expands the binary and the per-editor profile only at launch.
flags="--skip-welcome --skip-release-notes --shared-data-dir \"\$BENCH_DATA/shared\""
export APPS="JDE=\"\$JDE_BIN\" $flags;VSCode=\"\$CODE_BIN\" $flags"
SETTINGS=$(cat port/tools/jde-compare/settings.json)
export SETTINGS
export FOLDER="$BT/vscode" BENCH_TRACE_DIR="$BT/trace" BENCH_PAIRED=1 RUNS=6 IDLE_FROM=60 IDLE_SECONDS=30
bash port/tools/bench > "$BT/startup.tsv" 2> >(tee "$BT/launch.log" >&2)
rm -rf "$BT/vscode"
python3 -B port/tools/jde-compare/run.py "$BT"
python3 -B port/tools/jde-compare/report.py "$BT"
