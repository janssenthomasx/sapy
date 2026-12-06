#!/usr/bin/env python3
"""Registry <-> emit-site agreement check (G-32, muse 35827 item 1).

Every compile-time diagnostic code in diag_registry.rs must have at
least one emit site whose message matches its pattern, and every
literal message at an emit site must match some registry entry --
otherwise the diagnostic falls back to L900 / P900 / E9000 and the
registry has drifted from the code. Drift fails the suite (exit 1).

Reviewed exceptions (G-31 census, kept explicit here so a new drift
cannot hide behind them):
  - RETIRED entries: RegistryEntry.note containing "retired" (kept
    as documentation: E5002 / E1028 / E5087). They have no emit
    site by design.
  - VARIABLE_MSG_CODES: entries whose message is passed via a
    variable at the call site, so no literal skeleton exists:
    P064 (bump_depth, parser.rs), E2067-E2071 (cond_code, emit.rs).
  - INTERNAL_PREFIXES: emit-site messages starting with
    "internal error:" / "internal:" are routed by classify() to
    PSA-E6009, not to the registry.

Sources scanned (same call families as the G-31 census):
  - emit.rs    eerr / eerr_ctx / eerr_at   (Kind::Emit)
  - parser.rs  perr / perr_at             (Kind::Parse)
  - lexer.rs   err / err_at               (Kind::Lex)
  - diag.rs    message: format!(...)      (Kind::Emit, E1001/E1002 only)

Usage: python3 check_registry_agreement.py <repo-root>
Exit 0 iff both directions hold.
"""
import collections
import re
import sys
from pathlib import Path


def segments(pat):
    out = []
    rest = pat
    while True:
        i = rest.find("{")
        if i < 0:
            out.append(rest)
            break
        j = rest[i:].find("}")
        if j < 0:
            out.append(rest)
            break
        out.append(rest[:i])
        rest = rest[i + j + 1:]
    return out


def match_template(pattern, msg):
    """Port of diag.rs match_template: exact match when the pattern
    has no {} placeholder, else segment match with {} capturing."""
    segs = segments(pattern)
    if len(segs) == 1:
        return segs[0] == msg
    pos = 0
    for idx, seg in enumerate(segs):
        if not seg:
            continue
        if idx == 0:
            if not msg.startswith(seg):
                return False
            pos = len(seg)
            continue
        if idx == len(segs) - 1 and not pattern.endswith("}"):
            if not msg.endswith(seg):
                return False
            end = len(msg) - len(seg)
            if end < pos:
                return False
            pos = len(msg)
            continue
        off = msg[pos:].find(seg)
        if off < 0:
            return False
        pos += off + len(seg)
    if pos != len(msg) and not pattern.endswith("}"):
        return False
    return True


def extract_structs(text, name):
    out = []
    i = 0
    while True:
        j = text.find(name + " {", i)
        if j < 0:
            break
        k = j + len(name) + 1
        depth = 0
        in_str = False
        esc = False
        start = k
        while k < len(text):
            c = text[k]
            if in_str:
                if esc:
                    esc = False
                elif c == "\\":
                    esc = True
                elif c == '"':
                    in_str = False
            else:
                if c == '"':
                    in_str = True
                elif c == "{":
                    depth += 1
                elif c == "}":
                    depth -= 1
                    if depth == 0:
                        out.append(text[start + 1:k])
                        break
            k += 1
        i = k + 1
    return out


def find_calls(text, fname, calls):
    """Find name(...) call sites (balanced parens, string-aware),
    skipping the fn definitions themselves."""
    out = []
    for name, kind in calls.get(fname, []):
        i = 0
        while True:
            j = text.find(name + "(", i)
            if j < 0:
                break
            before = text[max(0, j - 3):j]
            if before.endswith("fn "):
                i = j + 1
                continue
            k = j + len(name)
            depth = 0
            in_str = False
            esc = False
            while k < len(text):
                c = text[k]
                if in_str:
                    if esc:
                        esc = False
                    elif c == "\\":
                        esc = True
                    elif c == '"':
                        in_str = False
                else:
                    if c == '"':
                        in_str = True
                    elif c == "(":
                        depth += 1
                    elif c == ")":
                        depth -= 1
                        if depth == 0:
                            break
                k += 1
            out.append((name, kind, text[j:k + 1], j))
            i = k + 1
    return out


def msg_literal(call):
    """Prefer a format!("...") literal; else the first plain "..."
    literal in the call. Returns (kind, literal) or (None, None)."""
    m = re.search(r'format!\s*\(\s*"((?:[^"\\]|\\.)*)"', call)
    if m:
        return ("format", m.group(1))
    lits = re.findall(r'"((?:[^"\\]|\\.)*)"', call)
    if lits:
        return ("lit", lits[0])
    return (None, None)


# Registry codes whose message reaches classify() via a variable, so
# no literal skeleton exists at any call site (G-31 §2, reviewed).
VARIABLE_MSG_CODES = {
    "PSA-P064",  # parser.rs bump_depth passes the message via a variable
    "PSA-E2067", "PSA-E2068", "PSA-E2069", "PSA-E2070", "PSA-E2071",
    # emit.rs cond_code passes the bool-condition message straight through
}

# Emit-site messages routed to PSA-E6009 by classify(), not to the
# registry (diag.rs: internal-error prefix).
INTERNAL_PREFIXES = ("internal error:", "internal:")

# Call-site skeletons reviewed in G-31 as not reaching classify()
# with a registry code (kept explicit; add a comment when extending).
# Empty today: after G-32 every literal emit-site message must match
# the registry or carry the internal-error prefix.
SKELETON_ALLOWLIST = set()


def main() -> int:
    root = Path(sys.argv[1] if len(sys.argv) > 1 else ".")
    src = root / "crates" / "psa-cli" / "src"
    reg = (src / "diag_registry.rs").read_text()
    entries = []
    for e in extract_structs(reg, "RegistryEntry"):
        kind = re.search(r"kind:\s*Kind::(\w+)", e).group(1)
        code = re.search(r'code:\s*"([^"]+)"', e).group(1)
        pat = re.search(r'pattern:\s*"((?:[^"\\]|\\.)*)"', e).group(1)
        note_m = re.search(r'note:\s*Some\("((?:[^"\\]|\\.)*)"\)', e)
        note = note_m.group(1) if note_m else None
        entries.append((kind, code, pat, note))
    print(f"registry entries: {len(entries)}")

    calls = {
        "emit.rs": [("eerr", "Emit"), ("eerr_ctx", "Emit"), ("eerr_at", "Emit")],
        "parser.rs": [("perr", "Parse"), ("perr_at", "Parse")],
        "lexer.rs": [("err", "Lex"), ("err_at", "Lex")],
    }
    skeletons = collections.defaultdict(list)  # kind -> [(skel, where)]
    unresolvable = collections.Counter()
    format_sites = 0  # G-35: format! call sites seen in the call loop
    format_hits = 0   # ... of which msg_literal() took the format branch
    for fname in ("emit.rs", "parser.rs", "lexer.rs"):
        text = (src / fname).read_text()
        for name, kind, call, pos in find_calls(text, fname, calls):
            typ, lit = msg_literal(call)
            if re.search(r'format!\s*\(', call):
                format_sites += 1
                if typ == "format":
                    format_hits += 1
            if lit is None:
                lineno = text.count("\n", 0, pos) + 1
                unresolvable[(fname, name, lineno)] += 1
                continue
            if typ == "format":
                skel = re.sub(r"\{[^}]*\}", "X", lit)
            else:
                skel = lit
            skeletons[kind].append((skel, f"{fname}:{name}"))
    # G-34 (muse 36109): diag.rs hand-built multi-site diagnostics
    # (E1001/E1002). Their messages are `message: format!("...")`
    # fields, not eerr/perr/err call sites, so scan those lines
    # directly; only two such lines exist in diag.rs.
    diag_text = (src / "diag.rs").read_text()
    diag_sites = len(re.findall(r'message:\s*format!\s*\(', diag_text))
    diag_hits = 0
    for m in re.finditer(r'message:\s*format!\(\s*"((?:[^"\\]|\\.)*)"', diag_text):
        diag_hits += 1
        lit = m.group(1)
        skel = re.sub(r"\{[^}]*\}", "X", lit)
        skeletons["Emit"].append((skel, "diag.rs:message"))
    for k, v in sorted(skeletons.items()):
        print(f"call-site skeletons kind={k}: {len(v)} "
              f"(unique {len(set(s for s, _ in v))})")
    print(f"unresolvable (variable-message) call sites: "
          f"{sum(unresolvable.values())}")
    print(f"format branch: call-loop sites={format_sites} "
          f"hits={format_hits}; diag.rs sites={diag_sites} "
          f"hits={diag_hits}")

    ok = True
    # G-35 second commit (muse 36294): self-check. A dead format branch
    # reporting clean is silent failure -- in the first G-35 commit all
    # 234 format! sites fell through to the fallback lit branch while
    # both directions still read clean. If a format! call site exists,
    # the format branch must fire at least once, else fail loudly.
    if format_sites > 0 and format_hits == 0:
        ok = False
        print(f"SELF-CHECK FAILED: {format_sites} format! call sites "
              f"scanned but format branch hit 0 (msg_literal regex dead?)")
    if diag_sites > 0 and diag_hits == 0:
        ok = False
        print(f"SELF-CHECK FAILED: {diag_sites} diag.rs message: format! "
              f"sites but 0 matched (diag scan regex dead?)")
    # Direction 1: every live registry entry needs a call site.
    dead = []
    for kind, code, pat, note in entries:
        if note and "retired" in note:
            continue
        if code in VARIABLE_MSG_CODES:
            continue
        if not any(match_template(pat, skel)
                   for skel, _ in skeletons.get(kind, [])):
            dead.append((kind, code))
    if dead:
        ok = False
        print("REGISTRY ENTRY WITH NO EMIT SITE (dead/stale):",
              " ".join(f"{k}:{c}" for k, c in dead))
    else:
        print("direction 1 (registry -> emit site): clean")

    # Direction 2: every literal call-site message needs a registry entry.
    nofb = []
    for kind, skels in skeletons.items():
        for skel, where in skels:
            if skel in SKELETON_ALLOWLIST:
                continue
            if skel.startswith(INTERNAL_PREFIXES):
                continue
            if not any(match_template(pat, skel)
                       for k, code, pat, note in entries if k == kind):
                nofb.append((kind, skel, where))
    if nofb:
        ok = False
        print(f"CALL-SITE MESSAGE WITH NO REGISTRY ENTRY "
              f"(would fall back): {len(nofb)}")
        for kind, skel, where in sorted(set(nofb))[:40]:
            print(f"  NOFB? kind={kind} where={where} msg={skel[:120]!r}")
    else:
        print("direction 2 (emit site -> registry): clean")

    if unresolvable:
        print("unresolvable call sites (message via variable; "
              "reviewed: bump_depth P064, cond_code E2067-E2071, "
              "Ctx::declare E1028, emit_dyn_store pass-through):")
        for (fname, name, lineno), n in sorted(unresolvable.items()):
            print(f"  {fname}:{lineno} {name} x{n}")
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
