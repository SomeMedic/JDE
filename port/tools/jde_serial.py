"""Single user-level lease for all JDE GUI probes. Never stop another editor."""
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile


def run_serially(main):
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    # Packaged checks must use the bundle, even in a developer's build shell.
    for key in ("VSCODE_GPUI_EXTENSIONS", "VSCODE_GPUI_APP_ROOT", "VSCODE_IPC_HOOK_CLI", "ELECTRON_RUN_AS_NODE"):
        os.environ.pop(key, None)
    lock = Path(tempfile.gettempdir()) / "jde-gui-checks.lock"
    with lock.open("a+b") as owner:
        if os.name == "nt":
            import msvcrt
            owner.seek(0)
            msvcrt.locking(owner.fileno(), msvcrt.LK_LOCK, 1)
        else:
            import fcntl
            fcntl.flock(owner, fcntl.LOCK_EX)
        if sys.platform == "darwin":
            status = subprocess.run(["pgrep", "-ix", "jde"], stdout=subprocess.DEVNULL).returncode
            if status != 1:
                raise RuntimeError("Cannot confirm that JDE is closed. Leaving all running windows untouched.")
        return main()
