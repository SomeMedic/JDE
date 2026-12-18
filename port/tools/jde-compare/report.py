#!/usr/bin/env python3
"""Check all samples, render SVG charts and print the README tables. Python standard library only."""
import argparse
import csv
import json
from math import ceil, floor, isfinite, log10
from pathlib import Path
from statistics import median
from xml.sax.saxutils import escape

APPS = ("JDE", "VSCode")
DEFAULT_PAIRS = range(1, 7)
OPERATIONS = {
    "type": ("Type a character", 20),
    "undo": ("Undo typing", 20),
    "switch": ("Switch tabs", 20),
    "save": ("Save a 64 KiB file", 10),
    "find": ("Find 1,000 files", 10),
    "definition": ("TypeScript definition", 10),
    "completion": ("TypeScript completion", 10),
    "references": ("TypeScript references", 10),
    "large": ("Open a 10 MiB file", 1),
}
LAUNCH = {
    "window_s": ("Time to first window", "s"),
    "ready_s": ("Time to low CPU load", "s"),
    "cpu_s": ("CPU time to low load", "s"),
    "idle_pct": ("Idle CPU use (one core)", "%"),
    "quit_s": ("Time to quit", "s"),
    "peak_footprint_mib": ("Peak footprint", "MiB"),
    "footprint_mib": ("Final footprint", "MiB"),
    "exthost_mib": ("Extension host footprint", "MiB"),
    "peak_rss_mib": ("Peak total RSS", "MiB"),
    "rss_mib": ("Final total RSS", "MiB"),
}
ACTIVE = {"peak_mib": ("Peak workload footprint", "MiB"), "end_mib": ("Final workload footprint", "MiB")}


def check(condition, message):
    if not condition:
        raise ValueError(message)


def samples(row, n):
    values = list(map(float, row["samples"].split()))
    check(len(values) == n and all(isfinite(x) and x >= 0 for x in values), row)
    return values


def load(folder, pairs=DEFAULT_PAIRS):
    data = {}
    with (folder / "startup.tsv").open() as stream:
        for row in csv.DictReader(stream, delimiter="\t"):
            key = row["metric"], row["app"]
            values = samples(row, len(pairs))
            check(key not in data and abs(median(values) - float(row["median"])) < 0.0001, row)
            data[key] = values
    tasks = {}
    counts = {key: n for key, (_, n) in OPERATIONS.items()} | {"peak_mib": 1, "end_mib": 1, "pressure": 1}
    with (folder / "actions.csv").open() as stream:
        for row in csv.DictReader(stream):
            key, app, pair = row["metric"], row["app"], int(row["pair"])
            check((key, app, pair) not in tasks and app in APPS and pair in pairs, row)
            values = samples(row, counts[key])
            tasks[key, app, pair] = median(values)
            if len(values) == 20:
                # Nearest rank p95, within each run just like the JDE terminal check.
                tasks[key + "_p95", app, pair] = sorted(values)[18]
    tails = [key + "_p95" for key, n in counts.items() if n == 20]
    for app in APPS:
        for key in [*counts, *tails]:
            data[key, app] = [tasks[key, app, i] for i in pairs]
        for key in [*LAUNCH, *counts]:
            if key != "idle_pct":
                check(min(data[key, app]) > 0, (key, app))
        for peak, end in [("peak_footprint_mib", "footprint_mib"), ("peak_mib", "end_mib")]:
            check(all(a >= b for a, b in zip(data[peak, app], data[end, app])), peak)
    return data


def grid(folder, data, pairs=DEFAULT_PAIRS, seconds=90):
    # Keep one nearest scan per second per run. Use the original unthinned peaks for the tables.
    memory = folder / "memory.csv"
    traces = folder / "trace"
    names = [f"{app}_{i}" for app in APPS for i in pairs]
    if traces.is_dir():
        series = []
        for index, app in enumerate(APPS):
            for i in pairs:
                with (traces / f"{index}-{i}.tsv").open() as stream:
                    scans = [(int(r["ms"]), int(r["footprint_mib"])) for r in csv.DictReader(stream, delimiter="\t")]
                check(max(m for _, m in scans) == data["peak_footprint_mib", app][i - 1], "Trace peak mismatch")
                check(scans[-1][1] == data["footprint_mib", app][i - 1], "Trace end mismatch")
                points = []
                for second in range(1, seconds + 1):
                    ms, value = min(scans, key=lambda x: abs(x[0] - second * 1000))
                    check(abs(ms - second * 1000) <= 300, (app, i, ms))
                    points.append(value)
                series.append(points)
        with memory.open("w", newline="") as stream:
            writer = csv.writer(stream, lineterminator="\n")
            writer.writerow(["second", *names])
            for sec, row in enumerate(zip(*series), 1):
                writer.writerow([sec, *row])
    with memory.open() as stream:
        rows = list(csv.DictReader(stream))
    check([int(row["second"]) for row in rows] == list(range(1, seconds + 1)), f"Expected {seconds} seconds")
    check(list(rows[0]) == ["second", *names], "Unexpected series in memory.csv")
    return {app: [[int(row[f"{app}_{pair}"]) for pair in pairs] for row in rows] for app in APPS}


def fmt(x, digits=2):
    value = f"{x:,.{digits}f}"
    if "." in value:
        value = value.rstrip("0").rstrip(".")
    return value.replace("-", "−")


def pair(data, key):
    return [median(data[key, app]) for app in APPS]


def delta(a, b):
    if not b:
        return "—"
    change = (a / b - 1) * 100
    return ("+" if change > 0 else "−" if change < 0 else "") + fmt(abs(change), 1) + "%"


def table(data, metrics):
    print("| Metric | JDE | VS Code | Difference |")
    print("| :--- | ---: | ---: | ---: |")
    for key, (title, unit) in metrics.items():
        a, b = pair(data, key)
        change = delta(a, b) if unit != "%" else fmt(a - b) + " percentage points"
        cells = []
        for app in APPS:
            values = data[key, app]
            digits = 3 if unit == "s" else 2
            row = [fmt(x, digits) for x in (median(values), min(values), max(values))]
            cells.append(f"{row[0]} ({row[1]}–{row[2]})")
        print(f"| {title}, {unit} | {cells[0]} | {cells[1]} | {change} |")
    print()


class Chart:
    """Static SVG with native text and no external fonts, CSS or scripts."""
    def __init__(self, dark, height, title, caption):
        self.paper, self.ink, self.muted, self.grid, self.a, self.b = (
            ("#111722", "#f0f3f9", "#abb9cd", "#303b4e", "#ff9066", "#68bdff") if dark else
            ("#f8fafd", "#142238", "#4b5e76", "#dce3ed", "#bc4215", "#0364b5"))
        self.parts = [
            f'<svg xmlns="http://www.w3.org/2000/svg" width="1040" height="{height}" viewBox="0 0 1040 {height}" role="img">',
            f'<title>{escape(title)}</title><desc>{escape(caption)}</desc>',
            f'<rect width="1040" height="{height}" rx="22" fill="{self.paper}"/>',
            '<g font-family="-apple-system, BlinkMacSystemFont, Segoe UI, Arial, sans-serif" style="font-variant-numeric:tabular-nums">',
        ]
        for i in range(3):
            self.parts.append(f'<path d="M{47-i*3} {37+i*10}h{26-i*5}" stroke="{self.a}" stroke-width="6" stroke-linecap="round"/>')
        self.text(92, 57, title, 32, weight=700)
        self.text(40, 96, caption, 20, self.muted)
        for x, name, color in [(785, "JDE", self.a), (894, "VS Code", self.b)]:
            self.mark(x, 48, color)
            self.text(x + 18, 55, name, 21, weight=600)

    def text(self, x, y, label, size=19, color=None, anchor="start", weight=450):
        self.parts.append(f'<text x="{x:.1f}" y="{y:.1f}" font-size="{size}" fill="{color or self.ink}" '
                          f'text-anchor="{anchor}" font-weight="{weight}">{escape(str(label))}</text>')

    def line(self, x, y, end, bottom, color=None, width=1.5):
        self.parts.append(f'<path d="M{x:.1f} {y:.1f}L{end:.1f} {bottom:.1f}" stroke="{color or self.grid}" stroke-width="{width}"/>')

    def mark(self, x, y, color):
        if color == self.a:
            shape = f'circle cx="{x:.1f}" cy="{y:.1f}" r="8"'
        else:
            shape = f'rect x="{x-8:.1f}" y="{y-8:.1f}" width="16" height="16" rx="3"'
        self.parts.append(f'<{shape} fill="{color}" stroke="{self.paper}" stroke-width="2"/>')

    def write(self, folder, name, dark):
        filename = name + ("-dark" if dark else "") + ".svg"
        (folder / filename).write_text("\n".join([*self.parts, "</g></svg>", ""]), encoding="utf-8")


def highlights(folder, data, dark):
    c = Chart(dark, 358, "Typing, undo and tab switching",
              "Median API latency in ms   ·   Each multiplier is the VS Code time divided by the JDE time")
    c.line(40, 121, 1000, 121)
    for i, key in enumerate(("undo", "type", "switch")):
        left = 40 + i * 331
        a, b = pair(data, key)
        if i:
            c.line(left - 30, 147, left - 30, 326)
        c.text(left, 166, OPERATIONS[key][0], 24, weight=600)
        ratio = fmt(b / a) + "×"
        c.text(left - 2, 234, ratio, 62 if len(ratio) <= 7 else 48, c.a if a <= b else c.b, weight=750)
        for value, color, y in ((a, c.a, 274), (b, c.b, 312)):
            width = 186 * value / max(a, b)
            c.parts.append(f'<rect x="{left}" y="{y-7}" width="{width:.2f}" height="14" rx="4" fill="{color}"/>')
            c.text(left + 272, y + 7, fmt(value), 22, color, "end", 650)
    c.write(folder, "highlights", dark)


def footprint(folder, data, series, dark):
    seconds = len(series["JDE"])
    runs = len(series["JDE"][0])
    c = Chart(dark, 560, f"Memory use in the first {seconds} seconds",
              f"Total footprint in MiB   ·   Lines show medians, bands show ranges   ·   {runs} paired runs")
    high = max(max(row) for values in series.values() for row in values)
    step = max(50, ceil(high / 250) * 50)
    x = lambda s: 100 + s * 774 / seconds
    y = lambda n: 405 - 260 * n / (5 * step)
    for i in range(6):
        level = y(i * step)
        c.line(x(0), level, x(seconds), level)
        c.text(81, level + 6, fmt(i * step), 18, c.muted, "end")
    for sec in range(0, seconds + 1, {90: 15, 30: 5, 15: 3}[seconds]):
        c.text(x(sec), 436, str(sec) + (" s" if sec == seconds else ""), 18, c.muted, "middle")
    for app, color in zip(APPS, (c.a, c.b)):
        values = series[app]
        def points(fn):
            return [f"{x(s):.1f},{y(fn(v)):.1f}" for s, v in enumerate(values, 1)]
        band = " ".join(points(max) + points(min)[::-1])
        curve = " ".join(points(median))
        c.parts.append(f'<polygon points="{band}" fill="{color}" opacity="0.16"/>')
        c.parts.append(f'<polyline points="{curve}" stroke="{color}" stroke-width="4" stroke-linejoin="round" fill="none"/>')
        end = median(values[-1])
        c.mark(x(seconds), y(end), color)
        gap = y(end) - y(median(series["VSCode" if app == "JDE" else "JDE"][-1]))
        adjust = 0 if abs(gap) >= 26 else (14 if gap > 0 or (gap == 0 and app == "VSCode") else -14)
        c.text(894, y(end) + 7 + adjust, fmt(end) + " MiB", 19, color, weight=700)
    c.line(40, 460, 1000, 460)
    for left, label, key in [(40, "Peak over the full run", "peak_footprint_mib"), (539, "End of run", "footprint_mib")]:
        a, b = pair(data, key)
        c.text(left, 496, label, 19, c.muted)
        c.text(left, 534, f"{fmt(a)}  /  {fmt(b)} MiB", 28, weight=650)
        c.text(left + 450, 534, delta(a, b), 28, c.a, "end", 700)
    c.write(folder, "memory", dark)


def launch(folder, data, dark):
    c = Chart(dark, 556, "Startup, CPU use and shutdown",
              "Medians in seconds   ·   Each pair has its own scale from zero   ·   Difference vs. VS Code")
    for i, key in enumerate(("window_s", "ready_s", "cpu_s", "quit_s")):
        y = 172 + i * 108
        c.line(40, y - 53, 1000, y - 53)
        c.text(40, y + 7, LAUNCH[key][0], 21, weight=550)
        values = pair(data, key)
        for value, color, center in zip(values, (c.a, c.b), (y - 17, y + 17)):
            width = 446 * value / max(values)
            c.parts.append(f'<rect x="295" y="{center-9}" width="{width:.2f}" height="18" rx="5" fill="{color}"/>')
            c.text(310 + width, center + 7, fmt(value, 3) + " s", 20, color, weight=600)
        c.text(998, y + 8, delta(*values), 25, c.ink, "end", 650)
    c.write(folder, "launch", dark)


def operations(folder, data, dark):
    c = Chart(dark, 695, "Editor operations",
              "Median API latency in ms   ·   Farther left is faster   ·   Each grid step represents a 10× increase")
    values = [pair(data, key) for key in OPERATIONS]
    low = floor(log10(min(map(min, values))))
    high = max(low + 1, ceil(log10(max(map(max, values)))))
    x = lambda value: 300 + 421 * (log10(value) - low) / (high - low)
    for n in range(low, high + 1):
        col = x(10 ** n)
        c.line(col, 168, col, 660)
        c.text(col, 149, fmt(10 ** n, 5), 18, c.muted, "middle")
    for col, label, color in ((858, "JDE", c.a), (996, "VS Code", c.b)):
        c.text(col, 149, label, 18, color, "end", 600)
    for i, ((label, _), (a, b)) in enumerate(zip(OPERATIONS.values(), values)):
        y = 193 + i * 55
        c.text(40, y + 7, label, 21)
        c.line(300, y, 721, y)
        gap = 10 if abs(x(a) - x(b)) < 18 else 0
        c.line(x(a), y - gap, x(b), y + gap, c.muted, 2.5)
        c.mark(x(a), y - gap, c.a)
        c.mark(x(b), y + gap, c.b)
        c.text(858, y + 7, fmt(a), 21, c.a, "end", 650)
        c.text(996, y + 7, fmt(b), 21, c.b, "end", 650)
    c.write(folder, "operations", dark)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    folder = parser.parse_args().folder
    spec = folder / "series.json"
    if spec.exists():
        metadata = json.loads(spec.read_bytes())
        config = metadata["runs"], metadata["idleFrom"], metadata["idleSeconds"]
        check(config in ((6, 60, 30), (4, 20, 10), (2, 10, 5)), "Unsupported series")
        runs, start, duration = config
    else:
        runs, start, duration = 6, 60, 30
    pairs = range(1, runs + 1)
    data = load(folder, pairs)
    series = grid(folder, data, pairs, start + duration)
    for dark in (True, False):
        highlights(folder, data, dark)
        footprint(folder, data, series, dark)
        launch(folder, data, dark)
        operations(folder, data, dark)
    metrics = [*LAUNCH, *OPERATIONS, *ACTIVE, "type_p95", "undo_p95", "switch_p95"]
    wins = [key for key in metrics if pair(data, key)[0] < pair(data, key)[1]]
    losses = [key for key in metrics if pair(data, key)[0] > pair(data, key)[1]]
    ties = len(metrics) - len(wins) - len(losses)
    print(f"Across {runs} paired runs, JDE had the lower median on {len(wins)} metrics and VS Code on {len(losses)}, "
          f"with {ties} {'tie' if ties == 1 else 'ties'}.\n")
    table(data, LAUNCH)
    table(data, {k: (v[0], "ms") for k, v in OPERATIONS.items()} | ACTIVE)
    table(data, {k + "_p95": (label + " · p95", "ms") for k, (label, n) in OPERATIONS.items() if n == 20})


if __name__ == "__main__":
    main()
