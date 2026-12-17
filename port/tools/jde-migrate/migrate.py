#!/usr/bin/env python3
"""Preview or copy selected VS Code-style User files into a new, empty JDE profile."""
import argparse
from contextlib import contextmanager, ExitStack
import json
import os
from pathlib import Path
import re
import stat
import sys
import unicodedata

MAX_FILES = 512
MAX_BYTES = 8 * 1024 * 1024
MAX_TOTAL = 32 * 1024 * 1024
# Match strings as indivisible tokens so URLs, escaped quotes and comment markers survive.
JSONC = re.compile(r'"(?:[^"\\\r\n]|\\.)*"|//[^\r\n]*|/\*.*?\*/', re.DOTALL)
# Preserve a leading or repeated comma for the strict parser to reject.
TRAILING = re.compile(r'"(?:[^"\\\r\n]|\\.)*"|(?:[\[{,]\s*)?,(?=\s*[}\]])')
SENSITIVE_KEY = re.compile(
    r"password|passwd|passphrase|secret|credential|privatekey|apikey|accesskey|auth(?:orization|entication)?$|"
    r"authheader|cookie|(?:access|refresh|auth|personal|bearer|session|github|api|identity|client|security)token|"
    r"tokens?$|connectionstring|sessionid|headers?$|workspacetrust|securityworkspace|settingssync|terminalintegratedenv|history$"
)
SENSITIVE_VALUE = re.compile(
    r"-----BEGIN [^-\r\n]*PRIVATE KEY-----|[a-z][a-z0-9+.-]{0,20}://[^/\s]+@|"
    r"\b(?:bearer|basic)\s+[a-z0-9._+/=-]{5,}|"
    r"\b(?:gh[pousr]_|github_pat_|sk[-_]|xox[baprs]-|glpat-|AIza|AKIA|ASIA)[a-z0-9_-]{4,}|"
    r"\beyJ[\w-]{5,}\.[\w-]+\.[\w-]+|"
    r"""(?:token|password|passwd|passphrase|secret|api[._ -]?key|authorization|cookie|credential)["']?\s*[=:]\s*\S|"""
    r"(?<![a-z0-9])[a-f0-9]{32,}(?![a-z0-9])",
    re.IGNORECASE,
)
OPAQUE = re.compile(r"(?<![\w/])[A-Za-z0-9+/_-]{48,}={0,2}(?!\w)")
# Slashes are also Base64 characters. A complete local executable path made of
# short, ordinary components is not by itself evidence of a token. Known
# credential patterns and sensitive keys are still checked independently.
TOOL_PATH = re.compile(r"/(?:Users|Applications|Library|opt|usr|private|var|tmp)(?:/[A-Za-z0-9_-]{1,31})+/bin/[A-Za-z][A-Za-z0-9_-]{0,30}")


class Refusal(Exception):
    """A message safe to print without echoing any source data."""


def pairs(items):
    result = {}
    for key, value in items:
        if key in result:
            raise Refusal("duplicate JSON key")
        result[key] = value
    return result


def nonfinite(_value):
    raise Refusal("invalid JSON number")


def screen(value):
    if isinstance(value, dict):
        for key, item in value.items():
            normalized = re.sub("[^a-z0-9]", "", unicodedata.normalize("NFKC", key).casefold())
            if SENSITIVE_KEY.search(normalized) or re.search(r"(^|[. _-])tokens?([. _-]|$)", key, re.IGNORECASE):
                raise Refusal("sensitive or machine-specific setting")
            screen(key)
            screen(item)
    elif isinstance(value, list):
        for item in value:
            screen(item)
    elif isinstance(value, str):
        if SENSITIVE_VALUE.search(value):
            raise Refusal("possible embedded credential")
        for match in OPAQUE.finditer(value):
            whole_value = (match.start() == 0 and match.end() == len(value))
            quoted = (match.start() > 0 and value[match.start() - 1] == '"' and value[match.end():match.end() + 1] == '"')
            if not ((whole_value or quoted) and TOOL_PATH.fullmatch(match[0])):
                raise Refusal("possible embedded credential")


def validate(data, kind):
    try:
        text = data.decode("utf-8-sig")
        screen(text)  # Includes tokens in comments that a JSON parser would discard.
        text = JSONC.sub(lambda m: m[0] if m[0].startswith('"') else " ", text)
        text = TRAILING.sub(lambda m: "" if m[0] == "," else m[0], text)
        value = json.loads(text, object_pairs_hook=pairs, parse_constant=nonfinite)
        if kind == "keybindings.json":
            if not isinstance(value, list) or not all(isinstance(item, dict) for item in value):
                raise Refusal("expected a list of keybindings")
        elif not isinstance(value, dict):
            raise Refusal("expected a JSON object")
        screen(value)  # Also check JSON escapes and nested objects.
    except (UnicodeError, ValueError, RecursionError):
        raise Refusal("invalid UTF-8 or JSONC") from None


def identity(info):
    return info.st_dev, info.st_ino


@contextmanager
def directory(path, forbidden=None):
    """Open one component at a time without resolving links, including links in ancestors."""
    if ".." in path.parts:
        raise Refusal("parent traversal is not supported")
    flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
    fd = os.open("/", flags)
    try:
        for part in path.absolute().parts[1:]:
            child = os.open(part, flags, dir_fd=fd)
            os.close(fd)
            fd = child
            if identity(os.fstat(fd)) == forbidden:
                raise Refusal("destination cannot be inside the source profile")
        yield fd
    finally:
        os.close(fd)


def read_bytes(folder, name):
    before = os.stat(name, dir_fd=folder, follow_symlinks=False)
    if not stat.S_ISREG(before.st_mode) or before.st_nlink != 1 or before.st_size > MAX_BYTES:
        raise Refusal("expected a single regular file up to 8 MiB")
    fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=folder)
    with os.fdopen(fd, "rb") as stream:
        opened = os.fstat(fd)
        if identity(opened) != identity(before) or not stat.S_ISREG(opened.st_mode):
            raise Refusal("source changed while opening")
        data = stream.read(MAX_BYTES + 1)
        after = os.fstat(fd)
        if (len(data) != before.st_size or after.st_nlink != 1 or
                after.st_mtime_ns != before.st_mtime_ns or after.st_ctime_ns != before.st_ctime_ns):
            raise Refusal("source changed while reading")
    return data


def collect(profile):
    user = os.open("User", os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=profile)
    try:
        files = collect_user(user)
    finally:
        os.close(user)
    if not files:
        raise Refusal("no supported files found")
    return files


def collect_user(user):
    """Read the three portable resources of a User or named profile directory."""
    files = {}
    total = 0

    def add(folder, name, kind):
        nonlocal total
        try:
            data = read_bytes(folder, name)
            validate(data, kind)
            total += len(data)
            if total > MAX_TOTAL or len(files) >= MAX_FILES:
                raise Refusal("profile exceeds 32 MiB or 512 files")
        except Refusal as error:
            raise Refusal(f"{kind} rejected ({error})") from None
        files[("snippets", name) if kind == "snippets" else (name,)] = data

    flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
    for name in ("settings.json", "keybindings.json"):
        try:
            os.stat(name, dir_fd=user, follow_symlinks=False)
        except FileNotFoundError:
            continue
        add(user, name, name)
    try:
        snippets = os.open("snippets", flags, dir_fd=user)
    except FileNotFoundError:
        return files
    try:
        seen = set()
        with os.scandir(snippets) as entries:
            for entry in entries:
                name = entry.name
                key = unicodedata.normalize("NFC", name).casefold()
                if (name.startswith(".") or not name.endswith((".json", ".code-snippets"))
                        or any(not ch.isprintable() or ch in "/\\:" for ch in name) or key in seen):
                    raise Refusal("unexpected or ambiguous entry in snippets")
                seen.add(key)
                add(snippets, name, "snippets")
    finally:
        os.close(snippets)
    return files


def install(parent, leaf, files, *, receipt=None):
    """Exclusively create the destination. On error remove only entries we actually created."""
    created = []
    with ExitStack() as opened:
        def make_directory(parent_fd, name):
            os.mkdir(name, 0o700, dir_fd=parent_fd)
            fd = os.open(name, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=parent_fd)
            opened.callback(os.close, fd)
            created.append((parent_fd, name, identity(os.fstat(fd)), os.rmdir))
            return fd

        def write(folder, name, data):
            fd = os.open(name, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600, dir_fd=folder)
            with os.fdopen(fd, "wb") as stream:
                created.append((folder, name, identity(os.fstat(fd)), os.unlink))
                stream.write(data)
                stream.flush()
                os.fsync(fd)

        try:
            target = make_directory(parent, leaf)
            root = ".jde-import-staging" if receipt else "User"
            folders = {(): make_directory(target, root)}
            for path, data in files.items():
                if any(part in ("", ".", "..") or "/" in part for part in path):
                    raise Refusal("invalid profile path")
                folder = ()
                for part in path if data is None else path[:-1]:
                    child = (*folder, part)
                    if child not in folders:
                        folders[child] = make_directory(folders[folder], part)
                    folder = child
                if data is not None:
                    write(folders[folder], path[-1], data)
            if receipt:
                name, data = receipt(target)
                write(target, name, data)
                if set(os.listdir(target)) != {root, name}:
                    raise Refusal("destination changed during migration")
                os.rename(root, "User", src_dir_fd=target, dst_dir_fd=target)
        except BaseException:
            for folder, name, original, remove in reversed(created):
                try:
                    if identity(os.stat(name, dir_fd=folder, follow_symlinks=False)) == original:
                        remove(name, dir_fd=folder)
                except OSError:
                    pass
            raise


def migrate(source, destination, apply=False):
    if os.name != "posix" or not hasattr(os, "O_NOFOLLOW"):
        raise Refusal("this tool requires POSIX file descriptor operations")
    if not source.name or destination.name in ("", ".", ".."):
        raise Refusal("provide explicit profile directories")
    with directory(source) as profile, directory(destination.parent, identity(os.fstat(profile))) as parent:
        try:
            os.stat(destination.name, dir_fd=parent, follow_symlinks=False)
        except FileNotFoundError:
            pass
        else:
            raise Refusal("destination already exists")
        files = collect(profile)
        if apply:
            install(parent, destination.name, files)
        return len(files), sum(map(len, files.values()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, required=True, help="existing profile containing User/")
    parser.add_argument("--destination", type=Path, required=True, help="new profile under an existing directory")
    parser.add_argument("--apply", action="store_true", help="write the validated files (default is preview only)")
    args = parser.parse_args()
    try:
        count, size = migrate(args.source, args.destination, args.apply)
    except (OSError, Refusal) as error:
        # Filesystem exceptions may include file names that contain sensitive information.
        reason = error.strerror if isinstance(error, OSError) else str(error)
        print(f"Migration stopped ({reason})", file=sys.stderr)
        return 1
    print("Copied" if args.apply else "Preview only", count, "files,", size, "bytes")
    return 0


if __name__ == "__main__":
    sys.exit(main())
