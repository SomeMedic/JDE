"""Check the upgrade fixture without opening an editor or using a real profile."""
import json
from pathlib import Path
import runpy
import shutil
import socket
import sys
import tempfile
import unittest
from unittest.mock import patch

tools = Path(__file__).resolve().parents[1]
with patch.object(sys, "path", [str(tools), *sys.path]):
    tool = runpy.run_path(str(tools / "jde-beta-upgrade"))


class BetaUpgrade(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir="/tmp")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.base = self.root / "fixture"
        self.old = {"version": "0.1.0", "build": 1, "commit": "old"}
        self.new = {"version": "0.1.0-beta.1", "build": 2, "commit": "new"}

    def draft(self, name, content="draft-old"):
        meta = {"jdeBase": tool["recovery"]["BASE_DIGEST"]}
        tool["write"](self.base / "profile/Backups/folder/file" / name,
                      f"file:///{name}.txt {json.dumps(meta)}\n{content}")

    def seed(self):
        for name in tool["recovery"]["FILES"]:
            self.draft(name)
        (self.base / "sample/before.txt").write_text("two")
        (self.base / "sample/after.txt").write_text("longer-external")

    def test_refuses_same_build_downgrade_and_version_reuse(self):
        for pair in [(self.old, self.old), (self.new, self.old), (self.old, {**self.old, "build": 2})]:
            with self.subTest(pair=pair), self.assertRaises(RuntimeError):
                tool["validate_pair"](*pair)

    def test_catches_lost_draft_overwrite_and_preference_reset(self):
        tool["setup"](self.base)
        self.seed()
        tool["check_data"](self.base, 7)
        with self.assertRaisesRegex(RuntimeError, "profile settings"):
            tool["check_data"](self.base, 3)
        self.draft("before", "stale")
        with self.assertRaisesRegex(RuntimeError, "stale draft"):
            tool["check_data"](self.base, 7)
        self.draft("before")
        (self.base / "sample/before.txt").write_text("draft-old")
        with self.assertRaisesRegex(RuntimeError, "Working file changed"):
            tool["check_data"](self.base, 7)

    def test_backup_copies_the_extension_but_no_socket_or_project(self):
        tool["setup"](self.base)
        saved = self.root / "saved"
        with socket.socket(socket.AF_UNIX) as endpoint:
            endpoint.bind(str(self.base / "profile/main.sock"))
            tool["backup"](self.base, saved)
        self.assertFalse((saved / "profile/main.sock").exists())
        self.assertFalse((saved / "sample").exists())
        self.assertTrue((saved / "extensions/jde.recovery-0.0.1/upgrade.js").is_file())

    def test_rollback_restores_both_copies_and_keeps_newer_preferences(self):
        previous, candidate = self.root / "old.app", self.root / "new.app"
        for app, version in ((previous, self.old), (candidate, self.new)):
            tool["write"](app / "identity", version)
        seen = []

        def identity(app):
            return json.loads((app / "identity").read_text())

        def launch(app, expected, base, phase, _timeout):
            self.assertEqual(identity(app), expected)
            seen.append((phase, expected["build"]))
            if phase == "edit":
                self.seed()
            tool["check_data"](base, 7)
            if phase == "upgrade":
                tool["write"](base / "profile/User/settings.json", {"editor.tabSize": 3})

        def copy(args, **_kwargs):
            shutil.copytree(*args[-2:])

        run = tool["rehearse"]
        with patch.dict(run.__globals__, identity=identity, launch=launch), patch("subprocess.run", copy):
            run(self.base, previous, candidate, 1)
        self.assertEqual(seen, [("edit", 1), ("before", 1), ("upgrade", 2), ("rollback", 1)])
        self.assertEqual(identity(previous), self.old)
        self.assertEqual(identity(candidate), self.new)
        self.assertEqual(identity(self.base / "newer/JDE.app"), self.new)
        settings = self.base / "newer/profile/User/settings.json"
        self.assertEqual(json.loads(settings.read_text())["editor.tabSize"], 3)
