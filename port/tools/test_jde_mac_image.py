"""Inspect Finder's on-disk records without mounting a volume or opening Finder."""
from pathlib import Path
import plistlib
import runpy
from struct import unpack_from
import subprocess
import sys
import unittest
from unittest.mock import patch


image = runpy.run_path(str(Path(__file__).with_name("jde-mac-image")))


def read_store(data):
    magic, root, size, mirror = unpack_from(">4sIII", data, 4)
    if (magic, size, mirror) != (b"Bud1", 2048, root):
        raise ValueError("Invalid Finder allocator")

    def block(index):
        addr, = unpack_from(">I", data, 4 + root + 8 + 4 * index)
        return 4 + (addr & ~31)

    key, index = unpack_from(">4sI", data, 4 + root + 1037)
    tree, depth, count, pages, page_size = unpack_from(">5I", data, block(index))
    start = block(tree)
    if ((key, depth, pages) != (b"DSDB", 0, 1)
            or unpack_from(">II", data, start) != (0, count)):
        raise ValueError("Expected one Finder leaf page")
    pos = start + 8
    result = {}
    for _ in range(count):
        length, = unpack_from(">I", data, pos)
        end = pos + 4 + length * 2
        name = data[pos + 4:end].decode("utf-16be")
        key, kind, value = unpack_from(">4s4sI", data, end)
        pos = end + 12
        if kind == b"blob":
            value, pos = data[pos:pos + value], pos + value
        result[name, key] = value
    if pos > start + page_size or len(result) != count:
        raise ValueError("Overflow or duplicate Finder key")
    return result


class FinderTests(unittest.TestCase):
    @unittest.skipUnless(sys.platform == "darwin", "Requires macOS tiffutil")
    def test_retina_background(self):
        info = subprocess.check_output(["/usr/bin/tiffutil", "-info", image["BACKGROUND"]],
                                       text=True, stderr=subprocess.STDOUT)
        self.assertIn("Image Width: 760 Image Length: 460", info)
        self.assertIn("Image Width: 1520 Image Length: 920", info)
        self.assertIn("Resolution: 144, 144", info)

    def test_channels_require_distinct_signatures(self):
        for flags, app, identifier in (([], "JDE.app", "dev.somemedic.jde"),
                                       (["--preview"], "JDE Preview.app", "dev.somemedic.jde.preview")):
            argv = ["jde-mac-image", *flags, app, "installer.dmg"]
            with self.subTest(app=app), patch.object(sys, "argv", argv), \
                    patch.object(Path, "resolve", return_value=Path(app)), \
                    patch.object(Path, "exists", return_value=False), \
                    patch.object(subprocess, "run", side_effect=PermissionError) as run:
                with self.assertRaises(PermissionError):
                    image["main"]()
                run.assert_called_once_with(("/usr/bin/codesign", "--verify", "--deep", "--strict",
                                             "-R", f'=identifier "{identifier}"', Path(app)), check=True)

    def test_installer(self):
        for volume in ("JDE", "JDE Preview"):
            with self.subTest(volume=volume):
                alias = image["background_alias"](volume, 777, 123, 456)
                self.assertEqual(unpack_from(">HH", alias, 4), (len(alias), 2))
                self.assertEqual(unpack_from(">28p", alias, 10), (volume.encode(),))
                self.assertEqual(unpack_from(">I64pI", alias, 46), (2, b".background.tiff", 777))
                self.assertIn(b"/Volumes/" + volume.encode(), alias)
                store = image["finder_layout"](volume, alias)
                self.assertEqual(store, image["finder_layout"](volume, alias))
                records = read_store(store)
                self.assertEqual(records[".", b"icvl"], int.from_bytes(b"icnv", "big"))
                window = plistlib.loads(records[".", b"bwsp"])
                self.assertIn("{760, 492}", window["WindowBounds"])
                for key in ("ShowStatusBar", "ShowPathbar", "ShowToolbar", "ShowSidebar"):
                    self.assertFalse(window[key])
                options = plistlib.loads(records[".", b"icvp"])
                self.assertEqual(options["backgroundImageAlias"], alias)
                self.assertEqual(options["backgroundType"], 2)
                # Without the three fallback components Finder reverts the entire
                # icon view to its defaults, including the size and coordinates.
                for channel in ("Red", "Green", "Blue"):
                    self.assertEqual(options["backgroundColor" + channel], 1.0)
                self.assertEqual(options["iconSize"], 112)
                self.assertEqual(options["arrangeBy"], "none")
                self.assertTrue(options["labelOnBottom"])
                self.assertFalse(options["showItemInfo"])
                for name, x in ((volume + ".app", 190), ("Applications", 570)):
                    self.assertEqual(unpack_from(">II", records[name, b"Iloc"]), (x, 224))
                for name in (".DS_Store", ".fseventsd", ".VolumeIcon.icns", ".background.tiff"):
                    self.assertGreater(unpack_from(">I", records[name, b"Iloc"])[0], 760 + 112)


if __name__ == "__main__":
    unittest.main()
