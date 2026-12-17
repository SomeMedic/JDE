"""Generate JDE's offline settings metadata from the approved gallery and the bundled English manifests."""
import argparse
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[3]
OUTPUT = ROOT / "native/crates/app/src/settings_editor/ru.json"
GALLERY = ROOT / ".omx/design/JDE-Gallery-02/kits/Settings-04/source/settings.json"
DESIGN = ROOT / "port/preview"


def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def originals(bundle):
    # A running extension may already have resolved its manifest in Russian. Keep its
    # English description too, so switching the native UI never requires a host restart.
    manifests = sorted((bundle / "Contents/Resources/app/extensions").glob("*/package.json"))
    # The installed JDE used as the runtime seed predates the preview design extension.
    if not any(path.parent.name == "jde-design" for path in manifests):
        manifests.append(DESIGN / "package.json")
    for path in manifests:
        pkg = read(path)
        owner = pkg.get("publisher", "") + "." + pkg["name"]
        source = path.with_name("package.nls.json")
        labels = read(source) if source.is_file() else {}
        blocks = pkg.get("contributes", {}).get("configuration", [])
        for block in blocks if isinstance(blocks, list) else [blocks]:
            for key, schema in block.get("properties", {}).items():
                description = (schema.get("markdownDescription") or schema.get("description")
                               or schema.get("markdownDeprecationMessage") or schema.get("deprecationMessage", ""))
                if description.startswith("%") and description.endswith("%"):
                    description = labels[description[1:-1]]
                if isinstance(description, dict):
                    description = description["message"]
                yield owner, key, description, schema


def audit_schemas(rows, extensions):
    """Compare the stable macOS snapshot to the source schemas before extension activation."""
    config = ROOT / "native/crates/config"
    core = read(config / "core-settings.json")
    core.update(read(config / "core-settings-stable.json"))
    core.update(read(config / "port-settings.json"))
    core["update.releaseChannel"] = {"type": "string", "default": "latest", "scope": 1}
    schemas = {key: ("", item) for key, item in core.items() if item and item.get("included", True)}
    for owner, key, _, item in extensions:
        if item.get("included", True):
            schemas.setdefault(key, (owner, item))
    scopes = {"application": 1, "machine": 2, "resource": 5,
              "language-overridable": 6, "machine-overridable": 7}
    expected = {item["key"] for item in rows}
    for key in sorted(schemas.keys() - expected):
        print(f"Pending review: {key}")
    for row in rows:
        key = row["key"]
        owner, schema = schemas[key]
        assert row["source"] == owner, (key, owner)
        scope = schema.get("scope")
        if owner:
            scope = scopes.get(scope, 4)
        assert scope == row["scope"], (key, scope, row["scope"])
        for field in ("type", "minimum", "maximum", "default", "pattern"):
            assert row.get(field) == schema.get(field), (key, field)
        if "restricted" in row:
            assert row["restricted"] == schema.get("restricted", False), (key, "restricted")
    print(f"Matched {len(rows)} schemas, {len(schemas) - len(rows)} additions")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bundle", type=Path, default=ROOT / "output/JDE.app")
    parser.add_argument("--gallery", type=Path, default=GALLERY)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--audit", action="store_true", help="also check stable macOS source schemas")
    args = parser.parse_args()
    extensions = list(originals(args.bundle))
    english = {(owner, key): text for owner, key, text, _ in extensions}
    records = {}
    rows = read(args.gallery)["records"]
    # Add native preview preferences without mutating the approved gallery snapshot.
    labels = read(DESIGN / "package.nls.ru.json")
    for key, name, properties in (
        ("jde.winter.snow", "Падающий снег", dict(type="boolean", default=True)),
        ("jde.ui.fontFamily", "Шрифт интерфейса", dict(type="string", default="")),
        ("jde.ui.fontSize", "Размер шрифта интерфейса", dict(type="integer", default=14, minimum=12, maximum=18)),
    ):
        description = labels[key + ".description"]
        rows.append({"key": key, "source": "jde.jde-design", "scope": 2, "name": name,
                     "desc": description, "help": description, **properties})
    if args.audit:
        audit_schemas(rows, extensions)
    for item in rows:
        key, owner = item["key"], item["source"]
        assert key not in records, key
        for field in ("name", "desc", "help"):
            assert re.search(r"[а-яА-ЯёЁ]", item[field]) and "�" not in item[field], key
        entry = {"title": item["name"], "description": item["desc"]}
        if item["help"] != item["desc"]:
            entry["help"] = item["help"]
        if owner:
            entry["extension"] = owner
            entry["english"] = english[(owner, key)]
        if item.get("enumItemLabels") and item.get("enum"):
            # Labels are paired to their registered value. Dynamic enum additions stay intact.
            entry["options"] = [[v, label] for v, label in zip(item["enum"], item["enumItemLabels"]) if label and label != v]
            if not entry["options"]:
                del entry["options"]
        records[key] = entry
    # The approved gallery predates JDE's independent version and local update policy.
    records["update.releaseChannel"]["description"] = (
        "Выбор канала JDE для сборок с подключённым источником обновлений. Локальные сборки обновляются вручную."
    )
    records["window.appIcon"]["description"] = "Выберите значок JDE в Dock. В Finder и Launchpad сохраняется стандартный значок."
    assert len(records) == 2151
    encoded = json.dumps(records, ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    if args.check:
        assert OUTPUT.read_text() == encoded, "Regenerate " + str(OUTPUT)
    else:
        OUTPUT.write_text(encoded, encoding="utf-8")
    print(f"{len(records)} reviewed settings including {sum('extension' in e for e in records.values())} extension keys")


if __name__ == "__main__":
    main()
