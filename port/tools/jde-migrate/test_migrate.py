"""These tests use only synthetic, disposable profile directories."""
import contextlib
import io
import json
import os
from pathlib import Path
import stat
import tempfile
import unittest
from unittest.mock import patch

import migrate


class Migration(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="jde-migrate-")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        self.source = self.root / "sample"
        self.user = self.source / "User"
        self.user.mkdir(parents=True)
        self.target = self.root / "new"
        self.settings = self.user / "settings.json"
        self.settings.write_text('{"editor.fontSize": 14}', encoding="utf-8")

    def copy(self, source=None, target=None):
        return migrate.migrate(source or self.source, target or self.target, True)

    def rejected(self):
        with self.assertRaises((migrate.Refusal, OSError)):
            self.copy()
        self.assertFalse(os.path.lexists(self.target))

    def cli(self, *args):
        argv = ["migrate.py", "--source", str(self.source), "--destination", str(self.target), *args]
        output = io.StringIO()
        with patch("sys.argv", argv), contextlib.redirect_stdout(output), contextlib.redirect_stderr(output):
            status = migrate.main()
        return status, output.getvalue()

    def test_preview_then_apply_only_supported_bytes(self):
        files = {
            "settings.json": '\ufeff{ // comment\r\n"editor.fontSize": 13, "editor.tokenColorCustomizations": {},\r\n'
                             '"example": "https://example.invalid/path/*literal*/", /* note */ }',
            "keybindings.json": '[{"key":"ctrl+k", "command":"editor.action.commentLine",},]',
            "snippets/rust.json": '{"sample":{"prefix":"ex", "body":["// sample", "Привет"],},}',
            "snippets/Общие.code-snippets": '{"sample": {"prefix":"ab","body":"a,b}c"}}',
        }
        for name, value in files.items():
            path = self.user / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(value.encode())
        for excluded in ("History/log", "workspaceStorage/db", "globalStorage/state.vscdb", "profiles/a/settings.json",
                         "sync/settings", "credentials", "trust.json", "tasks.json"):
            path = self.user / excluded
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"fixture only")
        (self.source / "extensions").mkdir()
        (self.source / "storage.json").write_text("fixture only")
        self.assertEqual(self.cli()[0], 0)
        self.assertFalse(self.target.exists())
        self.assertEqual(self.cli("--apply")[0], 0)
        copied = {str(p.relative_to(self.target)): p.read_bytes() for p in self.target.rglob("*") if p.is_file()}
        self.assertEqual(copied, {"User/" + key: value.encode() for key, value in files.items()})
        for name, value in files.items():
            self.assertEqual((self.user / name).read_bytes(), value.encode())
        for path in [self.target, *self.target.rglob("*")]:
            self.assertFalse(stat.S_IMODE(path.stat().st_mode) & 0o077)
        self.assertEqual(self.cli("--apply")[0], 1)
        self.assertEqual((self.target / "User/settings.json").read_bytes(), files["settings.json"].encode())

    def test_absolute_tool_path_is_not_an_opaque_token(self):
        prefix = "/opt/development/tools/kotlin/current/server/bin/"
        self.settings.write_text(json.dumps({"kotlin.languageServer.path": prefix + "kotlin-language-server"}))
        self.copy()
        self.assertEqual((self.target / "User/settings.json").read_bytes(), self.settings.read_bytes())

    def test_sensitive_values_still_block_import_alongside_tool_paths(self):
        path = "/opt/development/tools/kotlin/current/server/bin/kotlin-language-server"
        for token in ("z" * 52, "ghp_fixturevalue", "token=fixture", "A" * 48 + "=="):
            self.settings.write_text(json.dumps({"kotlin.languageServer.path": path, "custom": token}))
            self.rejected()
            self.settings.write_text(json.dumps({"kotlin.languageServer.path": path.replace("current", token)}))
            self.rejected()
            self.settings.write_text(json.dumps({"kotlin.languageServer.path": path}) + " // " + token)
            self.rejected()

    def test_tokens_in_settings_and_comments_abort_without_echoing_data(self):
        for example in [
            '{"extension.apiKey": "fixture"}', '{"x": {"Authorization": "fixture"}}',
            r'{"github.\u0074oken":"fixture"}', '{"assistant.access_token": "fixture"}',
            '{"x":"https://user:fixture@example.invalid"}', '{"x": "ghp_fixturevalue"}',
            '{"x": "Bearer fixture"}', '{"x": "sk-proj-fixture"}',
            '{"x": "-----BEGIN PRIVATE KEY-----fixture"}', '{"x": "token=fixture"}',
            '{"x": "fixture"} // "password": "dont-copy"',
            '{"x":"fixture", "security.workspace.trust.enabled":false}',
            '{"terminal.integrated.env.osx":{"x":"fixture"}}',
            '{"x":"fixture","external":{"header":{"key":"dummy"}}}',
        ]:
            with self.subTest(example=example):
                self.settings.write_text(example)
                status, output = self.cli("--apply")
                self.assertEqual(status, 1)
                self.assertNotIn("fixture", output)
                self.assertFalse(self.target.exists())

    def test_no_tokens_in_keybindings_or_snippets(self):
        keys = self.user / "keybindings.json"
        keys.write_text('[{"args":{"text":"export API_TOKEN=fixture"}}]')
        self.rejected()
        keys.unlink()
        snippets = self.user / "snippets"
        snippets.mkdir()
        (snippets / "rust.json").write_text('{"s":{"body":["Bearer fixture"]}}')
        self.rejected()

    def test_invalid_empty_duplicated_or_oversized_input(self):
        for content in [b"\xff", b"[]", b"null", b"{bad", b"{,}", b'{"a":1,,}', b'{"a":1,"a":2}', b'{"a":NaN}']:
            self.settings.write_bytes(content)
            self.rejected()
        self.settings.write_text('{"size":12}')
        for limit in ("MAX_BYTES", "MAX_TOTAL", "MAX_FILES"):
            with patch.object(migrate, limit, 0):
                self.rejected()
        self.settings.unlink()
        self.rejected()

    def test_links_fifos_and_unknown_entries_are_refused(self):
        real = self.root / "other"
        self.settings.rename(real)
        self.settings.symlink_to(real)
        self.rejected()
        self.settings.unlink()
        os.link(real, self.settings)
        self.rejected()
        self.settings.unlink()
        os.mkfifo(self.settings)
        self.rejected()
        self.settings.unlink()
        real.rename(self.settings)
        snippets = self.user / "snippets"
        snippets.symlink_to(self.root, target_is_directory=True)
        self.rejected()
        snippets.unlink()
        snippets.mkdir()
        (snippets / "bad.json").symlink_to(self.settings)
        self.rejected()
        (snippets / "bad.json").unlink()
        for name in ("script.sh", ".hidden.json", "odd\\path.json"):
            (snippets / name).write_text("{}")
            self.rejected()
            (snippets / name).unlink()
        (snippets / "nested.json").mkdir()
        self.rejected()

    def test_profile_user_and_parent_symlinks_are_refused(self):
        link = self.root / "link"
        link.symlink_to(self.root, target_is_directory=True)
        with self.assertRaises(OSError):
            self.copy(source=link / self.source.name)
        with self.assertRaises(OSError):
            self.copy(target=link / self.target.name)
        real = self.root / "real"
        self.user.rename(real)
        self.user.symlink_to(real, target_is_directory=True)
        self.rejected()

    def test_destination_must_be_new_and_outside_source(self):
        with self.assertRaises(migrate.Refusal):
            self.copy(target=self.user / "new")
        self.target.symlink_to(self.root / "missing")
        with self.assertRaises(migrate.Refusal):
            self.copy()
        self.assertTrue(self.target.is_symlink())
        self.target.unlink()
        self.target.mkdir()
        with self.assertRaises(migrate.Refusal):
            self.copy()
        self.assertEqual(list(self.target.iterdir()), [])

    def test_destination_appearing_after_validation_is_not_replaced(self):
        original = migrate.collect

        def race(profile):
            files = original(profile)
            self.target.mkdir()
            (self.target / "keep").write_text("existing")
            return files

        with patch.object(migrate, "collect", race), self.assertRaises(FileExistsError):
            self.copy()
        self.assertEqual((self.target / "keep").read_text(), "existing")

    def test_failed_write_rolls_back_only_owned_files(self):
        (self.user / "keybindings.json").write_text("[]")
        with patch.object(migrate.os, "fsync", side_effect=[None, OSError("disk full")]):
            self.rejected()

        def unrelated_change(_fd):
            (self.target / "keep").write_text("independent")
            raise OSError("disk full")

        with patch.object(migrate.os, "fsync", unrelated_change), self.assertRaises(OSError):
            self.copy()
        self.assertEqual((self.target / "keep").read_text(), "independent")
        self.assertFalse((self.target / "User").exists())
        self.assertEqual(json.loads(self.settings.read_text()), {"editor.fontSize": 14})


if __name__ == "__main__":
    unittest.main()
