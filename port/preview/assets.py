#!/usr/bin/env python3
"""Freeze the approved artwork once. A local package then needs no mockups, gallery or web resources."""

import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile


HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
ASSETS = HERE / "Halo-Aurora-Pebble.zip"
HASH = ASSETS.with_suffix(".sha256")


def freeze():
    with tempfile.TemporaryDirectory() as temp:
        stage = Path(temp)
        subprocess.run([sys.executable, "-B", HERE / "icons/prepare.py", stage / "icons"], check=True)
        fonts = REPO / ".omx/design/JDE-Gallery-02/media/Halo/TTF"
        (stage / "fonts").mkdir()
        for family in ("Sans", "Mono", "Display"):
            for face in ("Regular", "Italic", "Medium", "MediumItalic", "SemiBold", "SemiBoldItalic", "Bold", "BoldItalic"):
                path = fonts / f"JDEHalo{family}-{face}.ttf"
                if b"Version 0.901" not in path.read_bytes():
                    raise ValueError(f"Unexpected Halo font version: {path.name}")
                shutil.copyfile(path, stage / "fonts" / path.name)
        with zipfile.ZipFile(ASSETS, "w") as archive:
            for path in sorted(stage.rglob("*")):
                if path.is_file():
                    info = zipfile.ZipInfo(path.relative_to(stage).as_posix())
                    info.external_attr = 0o100644 << 16
                    archive.writestr(info, path.read_bytes(), compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
    HASH.write_text(hashlib.sha256(ASSETS.read_bytes()).hexdigest() + "  " + ASSETS.name + "\n")


def install(target):
    if hashlib.sha256(ASSETS.read_bytes()).hexdigest() != HASH.read_text().split()[0]:
        raise ValueError("Unexpected preview kit digest")
    if any((target / name).exists() or (target / name).is_symlink() for name in ("fonts", "icons")):
        raise ValueError("The design extension needs an empty staging directory")
    with zipfile.ZipFile(ASSETS) as archive:
        for entry in archive.infolist():
            parts = Path(entry.filename).parts
            if not parts or parts[0] not in ("fonts", "icons") or ".." in parts:
                raise ValueError(f"Invalid asset path: {entry.filename}")
            archive.extract(entry, target)
    icons = target / "icons"
    if len(list((target / "fonts").glob("*.ttf"))) != 24:
        raise ValueError("Expected 24 Halo faces")
    aurora = json.loads((icons / "aurora-icon-theme.json").read_text())
    pebble = json.loads((icons / "pebble-product-icon-theme.json").read_text())
    if len(aurora["iconDefinitions"]) != 1506 or len(pebble["iconDefinitions"]) != 1203:
        raise ValueError("Incomplete icon mappings")
    if not all((icons / definition["iconPath"]).is_file() for definition in aurora["iconDefinitions"].values()):
        raise ValueError("Missing Aurora image")
    if not (icons / "JDE-Pebble.ttf").is_file():
        raise ValueError("Missing Pebble font")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    action = parser.add_mutually_exclusive_group(required=True)
    action.add_argument("--freeze", action="store_true")
    action.add_argument("--install", type=Path)
    args = parser.parse_args()
    if args.freeze:
        freeze()
    else:
        install(args.install)
