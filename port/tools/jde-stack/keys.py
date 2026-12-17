#!/usr/bin/env python3
"""Time macOS key-down to extension delivery, not presentation of a rendered frame."""
import argparse
import ctypes as c
import json
import math
from pathlib import Path
import statistics
import sys
import tempfile
import time

from run import editor_process, setup, write

# Main row digits work on both US and Russian layouts. Same kVK_ANSI codes as ui-pair.
KEY_CODES = (29, 18, 19, 20, 21, 23, 22, 26, 28, 25)
TEXT = "314159265358979323846264"
INTERVAL_MS = 50


def key_sender():
    cg = c.CDLL("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics")
    cf = c.CDLL("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation")
    cg.CGEventCreateKeyboardEvent.argtypes = [c.c_void_p, c.c_uint16, c.c_bool]
    cg.CGEventCreateKeyboardEvent.restype = c.c_void_p
    cg.CGEventSetFlags.argtypes = [c.c_void_p, c.c_uint64]
    cg.CGEventPostToPid.argtypes = [c.c_int32, c.c_void_p]
    cf.CFRelease.argtypes = [c.c_void_p]
    cg.CGEventSetFlags.restype = cg.CGEventPostToPid.restype = cf.CFRelease.restype = None

    def send(app, digit):
        for down in (True, False):
            if app.poll() is not None:
                raise RuntimeError("The test process exited before key delivery")
            event = cg.CGEventCreateKeyboardEvent(None, KEY_CODES[int(digit)], down)
            if not event:
                raise RuntimeError("CGEventCreateKeyboardEvent failed")
            try:
                cg.CGEventSetFlags(event, 0)
                if down:
                    sent = time.time_ns() / 1e6
                cg.CGEventPostToPid(app.pid, event)
            finally:
                cf.CFRelease(event)
        return sent

    return send


def summarize(sent, result):
    observed = result.pop("observedMs")
    if len(sent) != len(TEXT) or len(observed) != len(sent) or result["typed"] != TEXT:
        raise ValueError(f"Incorrect input: sent {len(sent)}, received {len(observed)}: {result['typed']!r}")
    times = [round(end - start, 3) for start, end in zip(sent, observed)]
    if min(times) < 0:
        raise ValueError("Inconsistent clocks between the sender and extension")
    return {**result, "keys": len(times), "latenciesMs": times,
            "medianMs": round(statistics.median(times), 3),
            "p95Ms": sorted(times)[math.ceil(.95 * len(times)) - 1], "maxMs": max(times)}


def measure(binary, size, base, send, position="start"):
    setup(base, argparse.Namespace(size=size, sdk=False), probe_script="keys.js")
    write(base / "keys.txt", TEXT)
    write(base / "position.txt", position)
    # Keep the editor visible for input. A hidden app may coalesce work differently.
    sent = []
    result = base / "result.json"
    with editor_process(binary, base) as app:
        deadline = time.monotonic() + 180
        while app.poll() is None and time.monotonic() < deadline:
            if result.exists():
                data = json.loads(result.read_text())
                if not data["ok"]:
                    return data
                return summarize(sent, data)
            if not sent and (base / "ready").exists():
                for key in TEXT:
                    sent.append(send(app, key))
                    time.sleep(INTERVAL_MS / 1000)
                write(base / "posted", "done")
            time.sleep(.025)
        raise RuntimeError(f"Editor stopped or timed out after sending {len(sent)} keys")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--size", type=int, choices=[10, 50, 100], help="Run only this size in MiB")
    parser.add_argument("--position", choices=["start", "middle", "end"], default="start",
                        help="Type at the beginning of the first, middle or last nonempty line")
    parser.add_argument("--report", type=Path, required=True)
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("This test requires macOS and permission to post keyboard events")
    binary = args.binary.resolve(strict=True)
    send = key_sender()
    report = {"metric": "CGEventPostToPid key-down to onDidChangeTextDocument",
              "intervalMs": INTERVAL_MS, "expected": TEXT, "position": args.position, "checks": []}
    for size in ([args.size] if args.size else [10, 50, 100]):
        with tempfile.TemporaryDirectory(prefix="jde-keys-", dir="/private/tmp") as tmp:
            try:
                data = measure(binary, size, Path(tmp).resolve(), send, args.position)
            except (OSError, RuntimeError, ValueError) as error:
                data = {"ok": False, "error": str(error)}
            report["checks"].append({"sizeMiB": size, **data})
            write(args.report, report)
            print(size, "MiB", data, flush=True)
            if not data["ok"]:
                return 1
    return 0


if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
    from jde_serial import run_serially
    sys.exit(run_serially(main))
