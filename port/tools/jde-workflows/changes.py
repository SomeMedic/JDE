"""Seed tracked and ignored files before the disposable project's first snapshot."""


def seed(root, write):
    # Keep eight stable lines between changes so Git reports three separate hunks.
    lines = ["original" if line % 9 == 0 else f"keep {line}" for line in range(19)]
    write(root / "hunks.txt", "\n".join(lines) + "\n")
    for index in range(8):
        newline = "\r\n" if index % 2 else "\n"
        lines = [f"{index}/{line} исходное" for line in range(32)]
        write(root / "пакет правок" / f"файл {index}.jde-edit", newline.join(lines) + newline)
    write(root / "пакет правок" / "поиск.jde-find", "before\r\nend\r\n")
    write(root / "skipped" / "ignored.jde-find", "JDE_SEARCH_MARK\n")
    write(root / "replace.jde", "выбор JDE_KEY\r\nJDE_KEY JDE_KEY_suffix\r\njde_key\r\n")
