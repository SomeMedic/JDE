#!/usr/bin/env python3
"""Stage JDE Icons 1.1 in a preview extension without rebuilding the artwork."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import xml.etree.ElementTree as ET


ROOT = Path(__file__).resolve().parents[3]
KIT = ROOT / ".omx/design/JDE-Icons-1.1"
PEBBLE = "pebble-product-icon-theme.json"
AURORA = "aurora-icon-theme.json"


def read(name):
    return json.loads((KIT / name).read_text(encoding="utf-8"))


def require(condition, message):
    if not condition:
        raise ValueError(f"{KIT.name}: {message}")


def pebble():
    theme = read(PEBBLE)
    labels = read("pebble-map.json")
    glyphs = read("source/registry.json")["canonical"]
    registry = json.loads((ROOT / "native/crates/app/src/icon_registry.json").read_text(encoding="utf-8"))
    require(len(glyphs) == 663 and set(glyphs) == set(labels.values()), "incomplete Pebble glyph map")
    require(len(labels) == 1203 and not set(registry).difference(labels), "missing product icon aliases")
    for label, glyph in {
        "explorer-view-icon": "files",
        "search-view-icon": "search-large",
        "source-control-view-icon": "source-control",
        "run-view-icon": "debug-alt",
        "extensions-view-icon": "extensions",
        "terminal-view-icon": "terminal",
    }.items():
        require(labels.get(label) == glyph, f"incorrect activity icon for {label}")

    positions = {glyph: f"\\{0xe000 + i:x}" for i, glyph in enumerate(glyphs)}
    definitions = {label: {"fontCharacter": positions[glyph]} for label, glyph in labels.items()}
    require(theme["iconDefinitions"] == definitions, "Pebble font positions have changed")
    source = {"path": "./JDE-Pebble.ttf", "format": "truetype"}
    require(theme["fonts"][0]["src"] == [source], "expected the bundled TrueType source")
    # Approved outlines include the strokes. 1200 units/em, 960 ascent, -240
    # descent and 1200 advance match ProductIconTheme's centered 0.8em baseline.
    font = (KIT / "JDE-Pebble.ttf").read_bytes()
    digest = "0bd3c024c5c5d0e034fdafff18e8c9e11c6bb2acb53e816565838c073a0e3c4f"
    require(hashlib.sha256(font).hexdigest() == digest, "unexpected Pebble font")
    return {PEBBLE: (KIT / PEBBLE).read_bytes(), "JDE-Pebble.ttf": font}


def aurora():
    theme = read(AURORA)
    rules = read("aurora-paths.json")
    icons = theme["iconDefinitions"]
    require(len(icons) == 1506 and not theme["usesCurrentColor"], "expected full-color Aurora 1.1")
    require(len(rules) == 28 and set(rules.values()) <= icons.keys(), "incomplete Aurora path rules")
    for key in ("file", "folder", "folderExpanded", "rootFolder", "rootFolderExpanded"):
        require(theme[key] in icons, f"missing {key}")
    pairs = {name: icon + "-open" for name, icon in theme["folderNames"].items()}
    require(len(pairs) == 681 and pairs == theme["folderNamesExpanded"], "broken folder pairs")
    for key in ("folderNames", "folderNamesExpanded", "fileNames", "fileExtensions", "languageIds"):
        require(set(theme[key].values()) <= icons.keys(), f"unknown icon in {key}")

    # FileIconTheme resolves the winning association first, then substitutes
    # light artwork. Check the source still follows this naming convention.
    require(theme["light"]["file"] == "light-" + theme["file"], "incorrect light default")
    for key in ("fileNames", "fileExtensions", "languageIds"):
        light = {k: "light-" + v for k, v in theme[key].items() if "light-" + v in icons}
        require(light == theme["light"][key], f"unexpected light overrides in {key}")

    assets = {}
    for icon, definition in icons.items():
        require(re.fullmatch(r"[a-zA-Z0-9_-]+", icon), f"invalid icon ID {icon}")
        path = f"aurora-light/{icon[6:]}.svg" if icon.startswith("light-") else f"aurora/{icon}.svg"
        require(definition == {"iconPath": "./" + path}, f"unexpected icon path for {icon}")
        data = (KIT / path).read_bytes()
        svg = ET.fromstring(data)
        require(svg.get("viewBox") == "0 0 24 24", f"incorrect bounds for {icon}")
        assets[path] = data

    # Keep the author's glob precedence. The Rust loader reads this field only
    # for jde-aurora. No separate file is needed to look up icons at runtime.
    theme["jdePathIcons"] = rules
    assets[AURORA] = (json.dumps(theme, ensure_ascii=False, indent=2) + "\n").encode()
    return assets


def prepare(output):
    output = output.resolve()
    if KIT == output or KIT in output.parents or output in KIT.parents:
        raise ValueError("Choose a staging directory outside the design kit")
    files = pebble()
    files.update(aurora())
    files["LINGUIST-LICENSE.txt"] = (KIT / "LINGUIST-LICENSE.txt").read_bytes()
    for name in ("LICENSE.txt", "NOTICE.txt"):
        files[name] = (ROOT / name).read_bytes()

    # Validate all inputs before publishing anything. Leave the extension
    # manifest and any themes staged in the same folder alone.
    for name in files:
        path = output / name
        if path.is_symlink() or path.parent.is_symlink():
            raise ValueError(f"Refusing to overwrite symlink: {path}")
    for name, data in files.items():
        path = output / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    print(f"JDE Icons 1.1: {len(files)} files, {sum(map(len, files.values())):,} bytes in {output}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    prepare(parser.parse_args().output)
