#!/usr/bin/env python3
"""Audit fixed-string interface translation calls against InterfaceLanguage catalogs.

This deliberately reports only literal app-owned call arguments. Dynamic text,
book/user content, and values passed through formatters are outside this audit.
Per-locale fallback candidates are conservative review queues, not runtime proof.
"""

from __future__ import annotations

import json
import re
from collections import defaultdict
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
LANGUAGE_FILE = ROOT / "src/app/interface_language.rs"
LANGUAGE_DATA_FILES = sorted((ROOT / "src/app/interface_language").glob("*.rs"))
REPORT_FILE = ROOT / "docs/interface-language-audit.md"
FALLBACK_REPORT_FILE = ROOT / "docs/interface-language-fallback-candidates.md"

LOCALE_TABLE_PREFIXES = {
    "Vietnamese": ("VIETNAMESE_",),
    "Catalan": ("CATALAN_",),
    "Arabic": ("ARABIC_",),
    "Spanish": ("SPANISH_",),
    "Japanese": ("JAPANESE_",),
}


def rust_string(value: str) -> str:
    """Decode the ordinary escaped Rust string literals used by the catalogs."""
    return json.loads('"' + value + '"')


def catalog_tables(source: str) -> dict[str, dict[str, str]]:
    tables: dict[str, dict[str, str]] = {}
    declaration = re.compile(
        r"const\s+(\w+)\s*:\s*&\[\(&str,\s*&str\)\]\s*=\s*&\[(.*?)\];",
        re.DOTALL,
    )
    pair = re.compile(r'\(\s*"((?:\\.|[^"\\])*)"\s*,\s*"((?:\\.|[^"\\])*)"\s*,?\s*\)')
    for match in declaration.finditer(source):
        entries: dict[str, str] = {}
        for key, translated in pair.findall(match.group(2)):
            entries[rust_string(key)] = rust_string(translated)
        tables[match.group(1)] = entries
    return tables


def methods(source: str) -> dict[str, str]:
    starts = list(
        re.finditer(
            r"\n    (?:pub(?:\([^)]*\))?\s+)?fn\s+(\w+)(?:<[^>]*>)?\s*\(",
            source,
        )
    )
    result: dict[str, str] = {}
    for index, match in enumerate(starts):
        end = starts[index + 1].start() if index + 1 < len(starts) else len(source)
        result[match.group(1)] = source[match.start():end]
    return result


def methods_catalogs(
    method_source: dict[str, str], tables: dict[str, dict[str, str]]
) -> dict[str, set[str]]:
    known_tables = set(tables)
    call = re.compile(r"\b(\w+)\s*\.\s*iter\s*\(")
    forward = re.compile(r"\b(?:self\s*\.\s*|Self\s*::\s*)(\w+)\s*\(")

    def resolve(name: str, active: set[str]) -> set[str]:
        if name in active or name not in method_source:
            return set()
        active.add(name)
        body = method_source[name]
        found = {table for table in call.findall(body) if table in known_tables}
        # Locale modules keep their keyed arrays outside this file and expose
        # them through one small helper per language.
        if "spanish_label" in body or name == "spanish_label":
            found.update(table for table in known_tables if table.startswith("SPANISH_"))
        if "japanese_label" in body or name == "japanese_label":
            found.update(table for table in known_tables if table.startswith("JAPANESE_"))
        # Some helpers select one of several catalogs into a local (`let
        # labels = match ... { ... => TABLE }`) and then iterate that alias.
        # Recognize the table references in those match arms so key coverage
        # follows the selected catalogs instead of reporting false gaps.
        for table in known_tables:
            if re.search(rf"=>\s*{re.escape(table)}\b", body):
                found.add(table)
        for target in forward.findall(body):
            found.update(resolve(target, active))
        active.remove(name)
        return found

    return {name: resolve(name, set()) for name in method_source}


def callsite_literals(method_names: set[str]) -> list[tuple[str, str, str, int]]:
    pattern = re.compile(
        r"\.\s*(" + "|".join(map(re.escape, sorted(method_names, key=len, reverse=True)))
        + r")\s*\(\s*\"((?:\\.|[^\"\\])*)\"",
        re.DOTALL,
    )
    rows: list[tuple[str, str, str, int]] = []
    source_files = [ROOT / "src/app.rs", *sorted((ROOT / "src/app").rglob("*.rs"))]
    for path in source_files:
        if path == LANGUAGE_FILE:
            continue
        text = path.read_text(encoding="utf-8")
        for match in pattern.finditer(text):
            line = text.count("\n", 0, match.start()) + 1
            rows.append(
                (
                    match.group(1),
                    rust_string(match.group(2)),
                    path.relative_to(ROOT).as_posix(),
                    line,
                )
            )
    return rows


def covered_by_method(method: str, key: str, body: str, keys: set[str]) -> bool:
    if key in keys:
        return True
    escaped = re.escape(key)
    # Ad-hoc match arms are used for short fixed vocabularies and screen rows.
    if re.search(rf'"{escaped}"\s*\)?\s*=>', body):
        return True
    # Prefix-based methods intentionally translate a fixed prefix plus a value.
    prefixes = re.findall(r'\.strip_prefix\(\s*"((?:\\.|[^"\\])*)"\s*\)', body)
    return any(key.startswith(rust_string(prefix)) for prefix in prefixes)


def locale_candidate_fallbacks(
    locale: str,
    rows: list[tuple[str, str, str, int]],
    method_source: dict[str, str],
    method_tables: dict[str, set[str]],
    tables: dict[str, dict[str, str]],
) -> dict[str, set[tuple[str, str, int]]]:
    missing: dict[str, set[tuple[str, str, int]]] = defaultdict(set)
    prefixes = LOCALE_TABLE_PREFIXES[locale]
    for method, key, path, line in rows:
        body = method_source.get(method, "")
        names = method_tables.get(method, set())
        if locale == "Vietnamese":
            names = {
                name
                for name in names
                if name not in {"COMMON_LABELS"}
                and not name.startswith(("ARABIC_", "CATALAN_", "SPANISH_", "JAPANESE_"))
            }
        else:
            names = {name for name in names if name.startswith(prefixes)}
        if locale == "Catalan" and (
            "catalan_label" in body or "COMMON_LABELS" in method_tables.get(method, set())
        ):
            names.add("COMMON_LABELS")
        if locale == "Spanish" and "spanish_label" in body:
            names.update(name for name in tables if name.startswith("SPANISH_"))
        if locale == "Japanese" and "japanese_label" in body:
            names.update(name for name in tables if name.startswith("JAPANESE_"))
        # Supplementary tables (`supplement.rs`) back every English fallback of
        # a method that consults them, directly or through `text`.
        if locale != "Vietnamese" and any(
            call in body for call in ("supplement(", "self.text(", "chapter_navigation_fixed(")
        ):
            names.add(f"{locale.upper()}_SUPPLEMENT")
        keys = {key for name in names for key in tables.get(name, {})}
        arms = re.compile(
            rf"\(\s*Self::{re.escape(locale)}\s*,\s*\"((?:\\.|[^\"\\])*)\"\s*\)\s*=>"
        )
        keys.update(rust_string(match.group(1)) for match in arms.finditer(body))
        # Vietnamese text methods return early for other locales and then map
        # English with a plain `match english { "key" => ..., }`; count those arms.
        if locale == "Vietnamese" and "Self::Vietnamese" in body:
            plain = re.compile(r'"((?:\\.|[^"\\])*)"\s*(?:=>|\|)')
            keys.update(rust_string(match.group(1)) for match in plain.finditer(body))
        if key in keys:
            continue
        # Strings supplied through locale-specific data files are considered
        # above; leave dynamic descriptions and user-provided text out.
        missing[key].add((method, path, line))
    return missing


def main() -> int:
    source = LANGUAGE_FILE.read_text(encoding="utf-8")
    catalog_sources = [source, *(path.read_text(encoding="utf-8") for path in LANGUAGE_DATA_FILES)]
    tables: dict[str, dict[str, str]] = {}
    for catalog_source in catalog_sources:
        tables.update(catalog_tables(catalog_source))
    method_source = methods(source)
    lookup_tables = methods_catalogs(method_source, tables)
    rows = callsite_literals(set(method_source))

    uncovered: dict[tuple[str, str], set[tuple[str, int]]] = defaultdict(set)
    for method, key, path, line in rows:
        body = method_source.get(method, "")
        names = lookup_tables.get(method, set())
        keys = {key for name in names for key in tables[name]}
        if not covered_by_method(method, key, body, keys):
            # A method with no explicit catalog or match is also a missing key.
            uncovered[(method, key)].add((path, line))

    table_issues: list[str] = []
    declaration = re.compile(
        r"const\s+(\w+)\s*:\s*&\[\(&str,\s*&str\)\]\s*=\s*&\[(.*?)\];",
        re.DOTALL,
    )
    pair = re.compile(r'\(\s*"((?:\\.|[^"\\])*)"\s*,\s*"((?:\\.|[^"\\])*)"\s*,?\s*\)')
    for catalog_source in catalog_sources:
        for match in declaration.finditer(catalog_source):
            name, body = match.groups()
            keys: list[str] = []
            for raw_key, raw_value in pair.findall(body):
                key, value = rust_string(raw_key), rust_string(raw_value)
                keys.append(key)
                if not key.strip() or not value.strip():
                    table_issues.append(f"- `{name}` contains an empty source key or translation.")
            duplicates = sorted({key for key in keys if keys.count(key) > 1})
            if duplicates:
                table_issues.append(
                    f"- `{name}` repeats source keys: "
                    + ", ".join(f"`{key}`" for key in duplicates)
                    + "."
                )

    locale_missing = {
        locale: locale_candidate_fallbacks(
            locale,
            rows,
            method_source,
            lookup_tables,
            tables,
        )
        for locale in LOCALE_TABLE_PREFIXES
    }

    lines = [
        "# Interface language key audit",
        "",
        "Generated by `scripts/audit-interface-language.py` from fixed literal calls in `src/app.rs` and `src/app/`.",
        "Dynamic book/user text and values assembled at runtime are deliberately excluded.",
        "",
        f"- Catalog tables: **{len(tables)}**",
        f"- Catalog entries: **{sum(map(len, tables.values()))}**",
        f"- Fixed literal translation calls scanned: **{len(rows)}**",
        f"- Uncovered fixed keys: **{len(uncovered)}**",
        f"- Catalog structural issues: **{len(table_issues)}**",
        "- Fixed-key fallback candidates by locale: "
        + ", ".join(f"{locale} **{len(missing)}**" for locale, missing in locale_missing.items()),
        "- Per-locale candidate list: [interface-language-fallback-candidates.md](interface-language-fallback-candidates.md)",
        "",
        "## Missing-key report",
        "",
    ]
    if uncovered:
        for (method, key), locations in sorted(uncovered.items()):
            call_sites = ", ".join(f"`{path}:{line}`" for path, line in sorted(locations))
            lines.append(f"- `{method}`: {key} (call sites: {call_sites})")
    else:
        lines.append("No uncovered fixed literal keys were found.")
    lines.extend(["", "## Catalog structure", ""])
    for name, entries in tables.items():
        lines.append(f"- `{name}`: {len(entries)} keyed entries")
    lines.extend(["", "## Catalog defects", ""])
    lines.extend(table_issues or ["No empty entries or duplicate source keys were found."])
    fallback_lines = [
        "# Interface language fallback candidates",
        "",
        "Generated by `scripts/audit-interface-language.py` from fixed literal calls in `src/app.rs` and `src/app/`.",
        "",
        "These strings are absent from the matching locale's keyed catalogs and locale-specific tuple arms, so Reader may display them in English. The audit is static and exact-key based: dynamic formatting, delegated logic, screen states assembled at runtime, and whole-surface translation coverage are not fully modeled. Treat these lists as candidates to review, not proof that each string is visible or untranslated.",
        "",
    ]
    fallback_lines.extend(
        [
            "## Per-locale untranslated-key candidates",
            "",
        ]
    )
    for locale, missing in locale_missing.items():
        fallback_lines.extend(
            [
                f"### {locale}",
                "",
                f"- Candidate fallback keys: **{len(missing)}**",
                "",
            ]
        )
        if not missing:
            fallback_lines.append("No fixed literal fallback candidates were found.")
        else:
            for key, locations in sorted(missing.items()):
                call_sites = ", ".join(
                    f"`{method}` at `{path}:{line}`"
                    for method, path, line in sorted(locations)
                )
                fallback_lines.append(f"- {key} (call sites: {call_sites})")
        fallback_lines.append("")
    REPORT_FILE.write_text("\n".join(lines), encoding="utf-8")
    FALLBACK_REPORT_FILE.write_text("\n".join(fallback_lines), encoding="utf-8")
    print(f"Wrote {REPORT_FILE.relative_to(ROOT)}")
    print(f"Wrote {FALLBACK_REPORT_FILE.relative_to(ROOT)}")
    print(f"{len(tables)} catalogs, {sum(map(len, tables.values()))} entries, {len(uncovered)} uncovered keys")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
