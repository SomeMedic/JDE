# Migrate settings to a new JDE profile

This tool runs locally on macOS and Linux with Python 3.10 or later and its standard library. It accesses only the two paths you specify. It does not look for installed editors, start JDE, or connect to the network.

## Migrate your settings

Close the editor that owns the source profile. Choose a profile containing a `User` directory and a new destination outside the source. The destination's parent directory must already exist. Use real paths with no symbolic links in any component, including parent directories. On macOS, use `/private/tmp` for temporary profiles.

From the repository root, run the following command with your own paths for a dry run. It reports the file count and total size without creating any directories.

```sh
python3 port/tools/jde-migrate/migrate.py --source "/path/to/profile" --destination "/path/to/new-jde"
```

Review the source files, especially extension settings, keybindings that run commands, and snippets that use variables. To copy the files, rerun the command with `--apply`. The tool repeats all checks before copying.

```sh
python3 port/tools/jde-migrate/migrate.py --source "/path/to/profile" --destination "/path/to/new-jde" --apply
```

After the copy succeeds, pass the new directory to JDE with `--user-data-dir`. To revert, close JDE and launch the previous build with the original data directory. The tool leaves the source files intact.

## What gets copied

- `User/settings.json` and `User/keybindings.json`, if present.
- Regular `*.json` and `*.code-snippets` files directly inside `User/snippets`.
- The original bytes, including any UTF-8 BOM, JSONC comments, trailing commas, and line endings. Permissions are at most `0700` for new directories and `0600` for new files.

The tool excludes extensions, nested profiles, backups, history, workspace and extension storage, trusted project lists, the system keychain, and authentication files. To migrate a different profile, prepare a separate source containing the relevant `User` directory.

## When migration stops

- The destination already exists, even as an empty directory or a broken symbolic link. The tool never merges or overwrites profiles.
- The selection includes a symbolic link, a file with multiple hard links, a special file, a nested directory, or an unrecognized file in `snippets`.
- The tool finds no eligible files, invalid UTF-8 or JSONC, duplicate keys, or an incompatible structure. It also stops if the selection exceeds 512 files, 8 MiB per file, or 32 MiB in total.
- The tool detects setting names associated with secrets, trust settings, authorization headers, recognizable token formats, private keys, URLs containing credentials, or other suspicious strings. It also checks comments and decoded JSON strings. Error messages omit the values.

Secret detection uses heuristics. It may flag harmless content or miss unusual or disguised values. The tool cannot assess whether commands or code in snippets are safe. Migrate only data you have reviewed from a trusted source. If a check fails, prepare a separate, sanitized copy of your source files and retry.

The tool checks all files before creating the destination. If a write fails, it tries to remove only the files and empty directories it created. A crash or cleanup failure may leave a partial profile on disk. Inspect it and choose a new destination before retrying.

Exit code `0` indicates success, `1` indicates a failed check or filesystem error, and `2` indicates invalid arguments.

## Automated tests

The tests use only synthetic profiles in temporary directories.

```sh
python3 -B -m unittest discover -s port/tools/jde-migrate -v
```
