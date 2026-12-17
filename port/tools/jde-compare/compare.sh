#!/usr/bin/env bash
# Run from the JDE root. Keep the samples, remove only the exported fixture.
set -euo pipefail
source port/tools/gui-lock.sh
export PORT_GUI_LOCK_HELD=1
source_repo=${1:?pass a Code-OSS 1.150.0 checkout or extracted archive}
if [[ -n ${JDE_COMPARE_OUT:-} ]]; then
  # Never reuse a previous series or remove anything in an existing directory.
  mkdir "$JDE_COMPARE_OUT"
  BT=$(cd "$JDE_COMPARE_OUT" && pwd -P)
else
  BT=$(mktemp -d /private/tmp/jde-compare.XXXXXXXX)
fi
echo "Results: $BT"
mkdir "$BT/trace"
unset COLD ELECTRON_RUN_AS_NODE VSCODE_GPUI_EXTENSIONS VSCODE_GPUI_APP_ROOT VSCODE_SRC VSCODE_PORTABLE VSCODE_DEV VSCODE_IPC_HOOK_CLI
export JDE_BIN="${JDE_BIN:-$PWD/output/JDE.app/Contents/MacOS/jde}"
export CODE_BIN="${CODE_BIN:-/Applications/Visual Studio Code.app/Contents/MacOS/Code}"
# The bench child shell expands the binary and the per-editor profile only at launch.
flags="--skip-welcome --skip-release-notes --shared-data-dir \"\$BENCH_DATA/shared\""
# Measure an open document in both editors. A blank animated canvas can keep
# the process above the CPU quiet threshold indefinitely.
flags+=" --disable-workspace-trust --user-data-dir \"\$BENCH_DATA/user-data\" --extensions-dir \"\$BENCH_DATA/extensions\""
flags+=" \"\$FOLDER\" \"\$FOLDER/README.md\""
export APPS="JDE=\"\$JDE_BIN\" $flags;VSCode=\"\$CODE_BIN\" $flags"
SETTINGS=$(cat port/tools/jde-compare/settings.json)
export SETTINGS
export BENCH_TRACE_DIR="$BT/trace" BENCH_PAIRED=1
case ${JDE_COMPARE_MODE:-full} in
  full)  export RUNS=6 IDLE_FROM=60 IDLE_SECONDS=30 ;;
  beta)  export RUNS=4 IDLE_FROM=20 IDLE_SECONDS=10 ;;
  quick) export RUNS=2 IDLE_FROM=10 IDLE_SECONDS=5 ;;
  *) echo "Use JDE_COMPARE_MODE=full, beta or quick" >&2; exit 2 ;;
esac
python3 -B port/tools/jde-compare/run.py "$BT" --startup "$source_repo" 2> >(tee "$BT/launch.log" >&2)
python3 -B port/tools/jde-compare/run.py "$BT"
python3 -B port/tools/jde-compare/report.py "$BT" | tee "$BT/tables.md"
