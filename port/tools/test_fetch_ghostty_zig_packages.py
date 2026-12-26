"""A prepopulated Zig package must have a manifest at its archive root."""
import io
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile
import unittest

SCRIPT = Path(__file__).with_name('fetch-ghostty-zig-packages').resolve()


class GhosttyCacheTests(unittest.TestCase):
    def test_prefetch_archives_have_flat_package_roots_and_are_reused(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            archive = root / 'source.tar.gz'
            with tarfile.open(archive, 'w:gz') as package:
                for name, contents in [('build.zig.zon', b'.{ .name = .fixture }'), ('build.zig', b'// fixture')]:
                    entry = tarfile.TarInfo('original-root/' + name)
                    entry.size = len(contents)
                    package.addfile(entry, io.BytesIO(contents))
            commands = root / 'bin'
            commands.mkdir()
            curl = commands / 'curl'
            curl.write_text('#!/bin/sh\ncat "$GHOSTTY_TEST_ARCHIVE"\n')
            curl.chmod(0o755)
            env = dict(os.environ, PATH=str(commands) + os.pathsep + os.environ['PATH'],
                       ZIG_GLOBAL_CACHE_DIR=str(root / 'cache'), GHOSTTY_TEST_ARCHIVE=str(archive))
            subprocess.run([str(SCRIPT)], env=env, check=True, capture_output=True)
            packages = list((root / 'cache/p').glob('*.tar.gz'))
            self.assertEqual(len(packages), 5)
            timestamps = {p.name: p.stat().st_mtime_ns for p in packages}
            for path in packages:
                with tarfile.open(path) as package:
                    names = {name.removeprefix('./') for name in package.getnames()}
                    self.assertIn('build.zig.zon', names, path.name)
                    self.assertIn('build.zig', names, path.name)
            curl.write_text('#!/bin/sh\nexit 99\n')
            subprocess.run([str(SCRIPT)], env=env, check=True, capture_output=True)
            self.assertEqual(timestamps, {p.name: p.stat().st_mtime_ns for p in packages})


if __name__ == '__main__':
    unittest.main()
