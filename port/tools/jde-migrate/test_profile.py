"""End-to-end import checks using only synthetic editor homes."""
import contextlib
import fcntl
import io
import json
import os
from pathlib import Path
import runpy
import socket
import tempfile
import unittest
from unittest.mock import patch

import migrate

tool = runpy.run_path(str(Path(__file__).resolve().parents[1] / "jde-migrate-profile"))


class ProfileTransfer(unittest.TestCase):
    def setUp(self):
        # Keep Unix socket paths below Darwin's sockaddr_un limit.
        tmp = tempfile.TemporaryDirectory(dir="/tmp")
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name).resolve()
        self.source = self.home / ".jde-preview-15"
        self.target = self.home / ".jde"
        self.user = self.source / "User"
        self.named = self.user / "profiles" / "-1ab"
        self.named.mkdir(parents=True)
        self.storage = self.user / "globalStorage/storage.json"
        self.storage.parent.mkdir()
        self.settings = self.user / "settings.json"
        self.settings.write_text('{ /* migrated */ "editor.fontSize": 14, }')
        self.record = {"name": "Пишу код", "icon": "rocket", "location": "-1ab",
                       "useDefaultFlags": {"settings": True, "extensions": True}, "other": "ignored"}
        self.registry([self.record])

    def registry(self, profiles):
        self.storage.write_text(json.dumps({"userDataProfiles": profiles, "profileAssociations": {"workspaces": {}},
                                           "telemetry.machineId": "ignore", "workspace.trust": "ignore"}))

    def command(self, *args, success=True):
        message = io.StringIO()
        with patch.dict(os.environ, {"HOME": str(self.home)}), contextlib.redirect_stderr(message), contextlib.redirect_stdout(message):
            result = tool["main"](list(args))
        self.assertEqual(result, 0 if success else 1, message.getvalue())
        return message.getvalue()

    def migrate(self, *extra, success=True):
        return self.command("--source", "preview15", "--apply", *extra, success=success)

    def test_import_only_portable_resources(self):
        (self.named / "keybindings.json").write_text('[{"key":"ctrl+k", "command":"x"}]')
        (self.named / "snippets").mkdir()
        (self.named / "snippets" / "rs.json").write_text('{"item":{"body":["let x = 1"]}}')
        for name in ("extensions/config", "User/globalStorage/state.vscdb", "User/workspaceStorage/one",
                     "User/profiles/-1ab/tasks.json", "User/profiles/-1ab/extensions.json", "Backups/draft"):
            file = self.source / name
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text("ignored")
        self.assertIn("Dry run", self.command("--source", "preview15"))
        self.assertEqual(list(self.home.iterdir()), [self.source])
        self.assertIn("3 portable files", self.migrate())
        expected = {"User/settings.json", "User/profiles/-1ab/keybindings.json", "User/profiles/-1ab/snippets/rs.json"}
        actual = {str(p.relative_to(self.target)) for p in self.target.rglob("*") if p.is_file()}
        self.assertEqual(actual, expected | {"User/globalStorage/storage.json", ".jde-profile-import.json"})
        for filename in expected:
            self.assertEqual((self.target / filename).read_bytes(), (self.source / filename).read_bytes())
        allowed = {"name": "Пишу код", "icon": "rocket", "location": "-1ab", "useDefaultFlags": {"settings": True}}
        state = json.loads((self.target / "User/globalStorage/storage.json").read_text())
        self.assertEqual(state, {"userDataProfiles": [allowed]})
        for item in self.target.rglob("*"):
            self.assertEqual(item.stat().st_mode & 0o077, 0)

    def test_rollback_preserves_later_edits_and_rejects_unrelated_targets(self):
        self.migrate()
        self.assertTrue((self.target / "User/profiles/-1ab").is_dir())
        output = self.target / "User/settings.json"
        output.write_text('{"editor.fontSize": 24}')
        self.migrate(success=False)
        self.command("--rollback")
        self.assertTrue(output.exists())
        copy = self.home / ".other"
        (copy / "User").mkdir(parents=True)
        receipt = tool["RECEIPT"]
        (copy / receipt).write_bytes((self.target / receipt).read_bytes())
        self.command("--rollback", "--destination", str(copy), "--apply", success=False)
        self.assertTrue(copy.exists())
        self.command("--rollback", "--apply")
        self.assertFalse(self.target.exists())
        backup, = self.home.glob(".jde-rollback-*/profile")
        self.assertEqual((backup / "User/settings.json").read_text(), '{"editor.fontSize": 24}')
        self.assertIn("migrated", self.settings.read_text())

    def test_explicit_legacy_source_and_custom_destination(self):
        self.storage.unlink()
        self.source.rename(self.home / ".rscode")
        self.target.mkdir()
        self.command("--source", "rscode", "--apply", success=False)
        dest = self.home / "other"
        self.command("--source", "rscode", "--destination", str(dest), "--apply")
        self.assertTrue((dest / "User/settings.json").exists())
        self.assertEqual(list(self.target.iterdir()), [])

    def test_rejects_escaping_link_ambiguous_invalid_and_incomplete_sources(self):
        for records in ([{**self.record, "location": "../../other"}], [self.record, self.record],
                        [{**self.record, "location": "/tmp"}], [None],
                        [{**self.record, "location": "missing"}], "not a list"):
            with self.subTest(records=records):
                self.registry(records)
                self.migrate(success=False)
                self.assertFalse(self.target.exists())
        self.registry([self.record])
        self.named.rmdir()
        self.named.symlink_to(self.home)
        self.migrate(success=False)
        self.named.unlink()
        self.named.mkdir()
        (self.source / ".jde-import-staging").mkdir()
        self.migrate(success=False)
        self.assertFalse(self.target.exists())

    def test_detects_busy_unix_sockets_and_permits_closed_editor(self):
        with socket.socket(socket.AF_UNIX) as active:
            active.bind(str(self.source / "1-main.sock"))
            active.listen()
            self.migrate(success=False)
            self.assertFalse(self.target.exists())
        self.migrate()
        with socket.socket(socket.AF_UNIX) as active:
            active.bind(str(self.target / "2-main.sock"))
            active.listen()
            self.command("--rollback", "--apply", success=False)
            self.assertTrue(self.target.exists())

    def test_held_lease_and_write_failure_leave_no_partial_profile(self):
        with migrate.directory(self.home) as owner:
            fcntl.flock(owner, fcntl.LOCK_EX)
            self.migrate(success=False)
        with patch.object(migrate.os, "fsync", side_effect=[None, None, OSError("no space")]):
            self.migrate(success=False)
        self.assertFalse(self.target.exists())
        self.assertTrue(self.settings.exists())

    def test_secrets_and_trust_in_named_files_abort_without_echoing_source(self):
        for content in ('{"security.workspace.trust.enabled":false}', '{"api.token":"private-data"}'):
            (self.named / "settings.json").write_text(content)
            output = self.migrate(success=False)
            self.assertNotIn("private-data", output)
            self.assertFalse(self.target.exists())


if __name__ == "__main__":
    unittest.main()
