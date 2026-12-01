#!/usr/bin/env python3
"""Mechanical check: the psa panic-code table vs the codes the tree emits.

Design: psa-std/ERROR-FORMAT-DESIGN.md section 5.1 maintenance rule --
the set of panic codes emitted in the source must equal the key set
of psa-std/PANIC-CODES.json minus its "reserved" placeholders, and a
reserved code must never be emitted. This script is that check; it
exits 0 when the table and the source agree and 1 (with the exact
difference sets printed) when they do not.

Scope: the authoritative scan covers psa's own emission surface --
crates/psa-cli/ (the emitter) and psa-std/ (the stdlib) -- over
.rs/.sla/.sa files, matching panic(<code>) and panic!(<code>) with a
5-digit code (the psa runtime domain is 77xxx; every registered code
is 5 digits). The remaining crates/* directories in this repo are
the host sla compiler's own crates; their codes (44xxx SAB-codegen
fixtures, 609xx codegen-text runtime) live in separate numbering
domains and are reported for information only -- the psa table must
not absorb them (design section 5 covers psa's codes; the host's
numbering is not psa's to register).

A fourth check guards the same-source rule of section 5.1: the
compiled-in master (crates/psa-cli/src/panic_codes.rs) and the
published JSON must carry identical data. After editing the master,
regenerate the JSON with the repo-root gen_panic_codes.py.
"""
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
JSON_PATH = ROOT / "psa-std" / "PANIC-CODES.json"
RS_PATH = ROOT / "crates" / "psa-cli" / "src" / "panic_codes.rs"
PSA_SCOPE = [ROOT / "crates" / "psa-cli", ROOT / "psa-std"]
SUFFIXES = {".rs", ".sla", ".sa"}
PANIC_RE = re.compile(r"panic!?\s*\(\s*(\d{5})\b")

STR = r'"((?:[^"\\]|\\.)*)"'
ENTRY = re.compile(
    r"PanicInfo \{ code: (\d+), rule: " + STR +
    r", category: " + STR +
    r", cp_surface: (?:None|Some\(" + STR + r"\))" +
    r", summary: " + STR +
    r", fix: (?:None|Some\(" + STR + r"\))" +
    r", reserved: (true|false) \}"
)


def unescape(s):
    out = []
    i = 0
    while i < len(s):
        c = s[i]
        if c == "\\" and i + 1 < len(s):
            nxt = s[i + 1]
            out.append({"n": "\n", "t": "\t", "r": "\r",
                        "\\": "\\", '"': '"', "0": "\0"}[nxt])
            i += 2
        else:
            out.append(c)
            i += 1
    return "".join(out)


def scan(base):
    """code -> set of files (repo-relative) emitting it under base."""
    found = {}
    for p in sorted(base.rglob("*")):
        if p.is_file() and p.suffix in SUFFIXES and "target" not in p.parts:
            for m in PANIC_RE.finditer(p.read_text(errors="replace")):
                found.setdefault(int(m.group(1)), set()).add(
                    str(p.relative_to(ROOT)))
    return found


def parse_rs(text):
    rows = {}
    for m in ENTRY.finditer(text):
        code, rule, cat, cp, summary, fix, reserved = m.groups()
        rows[int(code)] = {
            "rule": unescape(rule),
            "category": unescape(cat),
            "cp_surface": unescape(cp) if cp is not None else None,
            "summary": unescape(summary),
            "fix": unescape(fix) if fix is not None else None,
            "reserved": reserved == "true",
        }
    return rows


def main():
    failures = []

    table = json.loads(JSON_PATH.read_text(encoding="utf-8"))["codes"]
    keys = {int(k) for k in table}
    reserved = {int(k) for k, v in table.items() if v.get("reserved")}

    emitted = {}
    for base in PSA_SCOPE:
        for code, files in scan(base).items():
            emitted.setdefault(code, set()).update(files)

    print(f"table: {len(keys)} keys "
          f"({len(keys) - len(reserved)} active, {len(reserved)} reserved)")
    print(f"emitted in psa scope (crates/psa-cli, psa-std): {len(emitted)} codes")

    src_not_table = sorted(set(emitted) - keys)
    if src_not_table:
        failures.append("emitted but not in table")
        print("\nFAIL: emitted in source but missing from PANIC-CODES.json:")
        for c in src_not_table:
            print(f"  {c}  ({', '.join(sorted(emitted[c])[:3])})")

    table_not_src = sorted(keys - set(emitted) - reserved)
    if table_not_src:
        failures.append("in table but not emitted and not reserved")
        print("\nFAIL: in table but never emitted and not marked reserved:")
        for c in table_not_src:
            print(f"  {c}  ({table[str(c)]['rule']})")

    reserved_emitted = sorted(reserved & set(emitted))
    if reserved_emitted:
        failures.append("reserved but emitted")
        print("\nFAIL: marked reserved in the table but emitted in source:")
        for c in reserved_emitted:
            print(f"  {c}  ({', '.join(sorted(emitted[c])[:3])})")

    # Same-source rule: compiled-in master vs published JSON.
    rs_rows = parse_rs(RS_PATH.read_text(encoding="utf-8"))
    raw_entries = RS_PATH.read_text(encoding="utf-8").count("    PanicInfo { code:")
    drift = []
    if len(rs_rows) != raw_entries:
        drift.append(f"master parse: regex matched {len(rs_rows)} of "
                     f"{raw_entries} PanicInfo entries")
    for code in sorted(set(rs_rows) | keys):
        r = rs_rows.get(code)
        j = table.get(str(code))
        if r is None or j is None:
            drift.append(f"{code}: present in only one of master/JSON")
            continue
        want = {"rule": r["rule"], "category": r["category"],
                "cp_surface": r["cp_surface"], "summary": r["summary"],
                "fix": r["fix"]}
        if r["reserved"]:
            want["reserved"] = True
        if j != want:
            drift.append(f"{code}: master {want} != JSON {j}")
    if drift:
        failures.append("master/JSON drift")
        print("\nFAIL: panic_codes.rs and PANIC-CODES.json disagree "
              "(re-run gen_panic_codes.py):")
        for d in drift:
            print(f"  {d}")

    # Informational only: codes in the host sla crates (other domains).
    foreign = {}
    crates = ROOT / "crates"
    for child in sorted(crates.iterdir()):
        if child.is_dir() and child != crates / "psa-cli":
            for code, files in scan(child).items():
                foreign.setdefault(code, set()).update(files)
    if foreign:
        print(f"\nnote: {len(foreign)} codes in host crates (separate "
              f"numbering domains, out of scope): "
              f"{', '.join(str(c) for c in sorted(foreign))}")

    if failures:
        print(f"\nRESULT: FAIL ({'; '.join(failures)})")
        return 1
    print("\nRESULT: PASS (source emission set == table key set - reserved; "
          "no reserved code emitted; master == JSON)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
