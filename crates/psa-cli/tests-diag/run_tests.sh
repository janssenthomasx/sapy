#!/bin/bash
# psa structured-diagnostics contrast tests (batch 1 + batch 2).
#
# Batch 1: every registered compile-time code in cases.txt has:
#   - one negative .psa that must be rejected at the emit (check)
#     level with exactly that code, in BOTH text and JSON formats;
#   - one legal twin .psa that must emit cleanly (rc=0, no
#     diagnostic on stderr in either format).
# Batch 2 strengthens the negative checks: the JSON form must
# also carry a non-empty hint and exactly the pinned sites
# (line + role, in order) from the cases.txt site-spec column,
# and the text form must carry a `hint:` line. Batch 2 adds:
#   - corpus_cases.txt: the bench corpus' eight compile-time
#     rejects pinned against the corpus files themselves, plus
#     the four historical reject_* names re-judged legal in the
#     batch-2 audit (KNOWN-GAPS.md) pinned as clean emits;
#   - runtime_cases.txt: runtime negatives (exc2_uncaught,
#     t_argparse_bad, static int overflow, argparse no-args)
#     pinned at the level the design section 7.2 fallback
#     prescribes when the on-site code cannot be observed:
#     emit succeeds, the emitted program / runtime module
#     carries panic(<code>) at the checked path, and
#     `psa explain <code>` renders the frozen rule/summary.
#     With PSA_E2E=1 the outcome column is additionally
#     asserted end-to-end through the bench host (e2e_build.sh):
#     the run must fail with `PANIC: code=<code>` on stderr, or
#     succeed printing the pinned text (overflow1, whose
#     dynamic overflow now promotes to bigint).
# Plus host-level and `psa explain` checks (panic-code table).
#
# Usage: PSA=/path/to/psa ./run_tests.sh
# Corpus section: PSA_CORPUS=/path/to/corpus (default
# /media/vdb/psa-bench/corpus); skipped with a note when absent.
# Exit code 0 iff every check passes.
set -u
cd "$(dirname "$0")"
SELF_DIR="$PWD"
PSA="${PSA:?set PSA to the psa binary path}"
FAIL=0
PASSN=0
REPO_ROOT="$(cd ../../.. && pwd)"

note_fail() { echo "FAIL: $1"; FAIL=1; }
note_pass() { PASSN=$((PASSN+1)); echo "pass: $1"; }

# check_json_diag <stderr-file> <expected-code> <expected-kind> [min-sites] [site-spec] [hint]
# site-spec: "line:role,line:role" -- the sites array must match
# it exactly (count, order, line, role). Block 3: a part may be
# "line:col:role" to additionally pin the site's column exactly
# (col must be a number; a JSON null col fails the pin). G-24: a
# part may be "line:col:byte_offset:role" to additionally pin the
# site's 0-based byte offset exactly (a JSON null/missing
# byte_offset fails the pin).
# it exactly (count, order, line, role). The literal 6th arg
# "hint" requires a non-empty hint field.
check_json_diag() {
  python3 - "$1" "$2" "$3" "${4:-1}" "${5:-}" "${6:-}" <<'PYEOF'
import json, sys
path, code, kind = sys.argv[1], sys.argv[2], sys.argv[3]
min_sites = int(sys.argv[4])
site_spec = sys.argv[5]
want_hint = sys.argv[6] == "hint"
lines = [l for l in open(path).read().splitlines() if l.strip()]
if not lines:
    print("no JSON diagnostics on stderr"); sys.exit(1)
try:
    objs = [json.loads(l) for l in lines]
except Exception as e:
    print("stderr is not NDJSON:", e); sys.exit(1)
d = objs[0]
for field in ("code", "rule", "kind", "sites", "message"):
    if field not in d:
        print("missing field", field); sys.exit(1)
if d["code"] != code:
    print("code", d["code"], "!=", code); sys.exit(1)
if d["kind"] != kind:
    print("kind", d["kind"], "!=", kind); sys.exit(1)
if len(d["sites"]) < min_sites:
    print("sites below minimum", min_sites); sys.exit(1)
for s in d["sites"]:
    if "line" not in s or "role" not in s:
        print("site missing line/role:", s); sys.exit(1)
if site_spec:
    want = []
    for part in site_spec.split(","):
        fields = part.split(":")
        if len(fields) == 4:
            want.append((int(fields[0]), int(fields[1]), int(fields[2]), fields[3]))
        elif len(fields) == 3:
            want.append((int(fields[0]), int(fields[1]), None, fields[2]))
        else:
            ln, role = part.split(":", 1)
            want.append((int(ln), None, None, role))
    got = [(s["line"], s.get("col"), s.get("byte_offset"), s["role"]) for s in d["sites"]]
    want_lr = [(ln, role) for (ln, _c, _b, role) in want]
    got_lr = [(ln, role) for (ln, _c, _b, role) in got]
    if got_lr != want_lr:
        print("sites", got_lr, "!=", want_lr); sys.exit(1)
    for (ln, col, boff, role), g in zip(want, got):
        if col is not None and g[1] != col:
            print("site col", g, "!=", (ln, col, role)); sys.exit(1)
        if boff is not None and g[2] != boff:
            print("site byte_offset", g, "!=", (ln, col, boff, role)); sys.exit(1)
if want_hint and not d.get("hint"):
    print("hint missing or empty"); sys.exit(1)
sys.exit(0)
PYEOF
}

# check_one_negative <psa-file> <label> <code> <kind> <site-spec>
# Runs the negative in a scratch dir (emit writes a sibling
# psa_runtime.sla on success paths; rejects write nothing, but
# keep the source dirs clean anyway). Asserts: rejected in
# both formats; text first line carries error[<code>]: and a
# hint: line exists; JSON matches code/kind/sites/hint.
check_one_negative() {
  local src="$1" label="$2" code="$3" kind="$4" spec="$5"
  local tmp; tmp="$(mktemp -d)"
  cp "$src" "$tmp/case.psa"
  if (cd "$tmp" && "$PSA" emit case.psa >/dev/null 2>t.err); then
    note_fail "$label: negative accepted in text mode"
  elif ! head -1 "$tmp/t.err" | grep -qF "error[$code]:"; then
    note_fail "$label: text first line lacks error[$code]: $(head -1 "$tmp/t.err")"
  elif ! grep -q "^hint:" "$tmp/t.err"; then
    note_fail "$label: text form lacks a hint: line"
  else
    note_pass "$label text"
  fi
  if (cd "$tmp" && "$PSA" --error-format=json emit case.psa >/dev/null 2>j.err); then
    note_fail "$label: negative accepted in JSON mode"
  elif ! check_json_diag "$tmp/j.err" "$code" "$kind" 1 "$spec" hint; then
    note_fail "$label: JSON diagnostic mismatch ($(head -c 200 "$tmp/j.err"))"
  else
    note_pass "$label json"
  fi
  rm -rf "$tmp"
}

# check_one_negative_nohint <psa-file> <label> <code> <kind> <site-spec>
# Like check_one_negative but without the hint assertions.
# Pins the code/kind and the exact sites (line:col:role) in JSON
# and error[<code>]: in text. (Kept for sections that pin
# positions without asserting a hint; currently unused -- the
# desugar section uses check_one_negative since batch 3.)
check_one_negative_nohint() {
  local src="$1" label="$2" code="$3" kind="$4" spec="$5"
  local tmp; tmp="$(mktemp -d)"
  cp "$src" "$tmp/case.psa"
  if (cd "$tmp" && "$PSA" emit case.psa >/dev/null 2>t.err); then
    note_fail "$label: negative accepted in text mode"
  elif ! head -1 "$tmp/t.err" | grep -qF "error[$code]:"; then
    note_fail "$label: text first line lacks error[$code]: $(head -1 "$tmp/t.err")"
  else
    note_pass "$label text"
  fi
  if (cd "$tmp" && "$PSA" --error-format=json emit case.psa >/dev/null 2>j.err); then
    note_fail "$label: negative accepted in JSON mode"
  elif ! check_json_diag "$tmp/j.err" "$code" "$kind" 1 "$spec"; then
    note_fail "$label: JSON diagnostic mismatch ($(head -c 200 "$tmp/j.err"))"
  else
    note_pass "$label json"
  fi
  rm -rf "$tmp"
}

# check_one_clean <psa-file> <label>
# Asserts the file emits cleanly (rc=0, empty stderr) in both
# formats, run in a scratch dir.
check_one_clean() {
  local src="$1" label="$2"
  local tmp; tmp="$(mktemp -d)"
  cp "$src" "$tmp/case.psa"
  if ! (cd "$tmp" && "$PSA" emit case.psa >/dev/null 2>o.err); then
    note_fail "$label: rejected in text mode: $(head -1 "$tmp/o.err")"
  elif [ -s "$tmp/o.err" ]; then
    note_fail "$label: wrote to stderr in text mode"
  elif ! (cd "$tmp" && "$PSA" --error-format=json emit case.psa >/dev/null 2>o2.err); then
    note_fail "$label: rejected in JSON mode"
  elif [ -s "$tmp/o2.err" ]; then
    note_fail "$label: wrote to stderr in JSON mode"
  else
    note_pass "$label"
  fi
  rm -rf "$tmp"
}

while read -r _tag name code kind spec; do
  [ -z "${_tag:-}" ] && continue
  case "$_tag" in \#*) continue;; esac
  neg="cases/neg_${name}.psa"
  ok="cases/ok_${name}.psa"
  check_one_negative "$neg" "$name" "$code" "$kind" "${spec:-}"
  check_one_clean "$ok" "$name legal-twin"
done < cases.txt

# ---- desugar-stage (closure-conversion) negatives
# (desugar_cases.txt). Block 3 slice 2 pinned these at
# PSA-E9000 (unregistered, position only); the
# DIAG-REGISTRY batch registered every desugar message,
# so this section now uses the standard hint-asserting
# check like every other section.
while IFS='|' read -r tag name code kind spec; do
  [ -z "${tag:-}" ] && continue
  case "$tag" in \#*) continue;; esac
  if [ "$tag" = "neg" ]; then
    check_one_negative "cases/neg_${name}.psa" "desugar $name" "$code" "$kind" "$spec"
    check_one_clean "cases/ok_${name}.psa" "desugar $name legal-twin"
  fi
done < desugar_cases.txt

# ---- batch 2: bench corpus rejects, pinned at the corpus files
CORPUS="${PSA_CORPUS:-/media/vdb/psa-bench/corpus}"
if [ -d "$CORPUS" ]; then
  while IFS='|' read -r tag file code kind spec; do
    [ -z "${tag:-}" ] && continue
    case "$tag" in \#*) continue;; esac
    if [ "$tag" = "neg" ]; then
      check_one_negative "$CORPUS/$file" "corpus $file" "$code" "$kind" "$spec"
    elif [ "$tag" = "legal" ]; then
      check_one_clean "$CORPUS/$file" "corpus $file (re-judged legal)"
    fi
  done < corpus_cases.txt
else
  echo "skip: corpus section (corpus dir not found: $CORPUS)"
fi

# ---- batch 2: runtime negatives (design 7.2 fallback level,
# plus an opt-in end-to-end layer)
# rt|<repo-relative path>|<panic code or ->|<explain rule or ->[|<outcome>]
# outcome: panic:<code> (run must fail with that PANIC line) or
# ok:<stdout substring> (run must succeed printing it). The
# end-to-end layer runs only with PSA_E2E=1 and a bench host
# env (see e2e_build.sh); without it the outcome column is
# skipped with a note and the emit-level pins stand alone.
E2E_NOTED=0
while IFS='|' read -r tag rel code rule outcome; do
  [ -z "${tag:-}" ] && continue
  case "$tag" in \#*) continue;; esac
  src="$REPO_ROOT/$rel"
  label="runtime $rel"
  tmp="$(mktemp -d)"
  cp "$src" "$tmp/case.psa"
  ok_rt=1
  if ! (cd "$tmp" && "$PSA" emit case.psa > prog.sla 2>e.err); then
    note_fail "$label: emit rejected a runtime negative: $(head -1 "$tmp/e.err")"
    ok_rt=0
  elif [ "$code" != "-" ] && ! grep -q "panic($code)" "$tmp/prog.sla" "$tmp/psa_runtime.sla" 2>/dev/null; then
    note_fail "$label: panic($code) not found in emitted program/runtime module"
    ok_rt=0
  elif [ "$code" != "-" ] && ! "$PSA" --error-format=json explain "$code" 2>/dev/null | python3 -c "
import json,sys
d=json.load(sys.stdin)
assert d['rule']=='$rule', d
assert d['code']=='PSA-R$code', d
"; then
    note_fail "$label: explain $code JSON rule mismatch"
    ok_rt=0
  elif [ "$code" != "-" ] && ! "$PSA" explain "$code" 2>/dev/null | grep -qF "panic $code -"; then
    note_fail "$label: explain $code text form mismatch"
    ok_rt=0
  fi
  if [ "$ok_rt" = 1 ]; then
    note_pass "$label"
  fi
  # opt-in end-to-end layer: build + run through the bench host
  if [ -n "${outcome:-}" ]; then
    if [ "${PSA_E2E:-}" = "1" ]; then
      e2e_label="$label e2e"
      if ! (cd "$tmp" && bash "$SELF_DIR/e2e_build.sh" prog.sla prog.bin > build.log 2>&1); then
        note_fail "$e2e_label: host build failed: $(tail -1 "$tmp/build.log")"
      else
        (cd "$tmp" && ./prog.bin > run.out 2> run.err)
        rrc=$?
        case "$outcome" in
          panic:*)
            want="${outcome#panic:}"
            if [ "$rrc" = 0 ]; then
              note_fail "$e2e_label: expected panic $want, run succeeded"
            elif ! grep -qF "PANIC: code=$want" "$tmp/run.err"; then
              note_fail "$e2e_label: stderr lacks PANIC: code=$want: $(head -c 120 "$tmp/run.err")"
            else
              note_pass "$e2e_label"
            fi
            ;;
          ok:*)
            want="${outcome#ok:}"
            if [ "$rrc" != 0 ]; then
              note_fail "$e2e_label: expected clean run, rc=$rrc: $(head -c 120 "$tmp/run.err")"
            elif ! grep -qF "$want" "$tmp/run.out"; then
              note_fail "$e2e_label: stdout lacks '$want'"
            else
              note_pass "$e2e_label"
            fi
            ;;
        esac
      fi
    elif [ "$E2E_NOTED" = 0 ]; then
      echo "skip: runtime e2e outcomes (set PSA_E2E=1 with a bench host env to enable)"
      E2E_NOTED=1
    fi
  fi
  rm -rf "$tmp"
done < runtime_cases.txt

# host-level negative: missing input file -> PSA-H002, both formats
if "$PSA" emit cases/__no_such_file__.psa >/dev/null 2>/tmp/diag_h.err; then
  note_fail "host-missing-file: accepted"
elif ! head -1 /tmp/diag_h.err | grep -qF "error[PSA-H002]:"; then
  note_fail "host-missing-file: text lacks PSA-H002: $(head -1 /tmp/diag_h.err)"
elif "$PSA" --error-format=json emit cases/__no_such_file__.psa >/dev/null 2>/tmp/diag_hj.err; then
  note_fail "host-missing-file: accepted in JSON mode"
elif ! check_json_diag /tmp/diag_hj.err "PSA-H002" "host" 0; then
  note_fail "host-missing-file: JSON mismatch"
else
  note_pass "host-missing-file"
fi

# explain: panic-code table lookups (text + JSON) and loud failure.
# explain_cases.txt rows are pipe-separated:
#   exp|<arg>|<rule expected in JSON>|<summary expected in text>[|<note>[|<hint>]]
# The 6th field, when present, pins the hint in both formats
# (G-32: explain hints share one source with the runtime).
while IFS='|' read -r _tag arg rule summary note hint; do
  [ -z "${_tag:-}" ] && continue
  case "$_tag" in \#*) continue;; esac
  if [ "$rule" = "LOUDFAIL" ]; then
    if "$PSA" explain "$arg" >/dev/null 2>&1; then
      note_fail "explain $arg: expected loud failure, got rc=0"
    else
      note_pass "explain $arg loud-fail"
    fi
    continue
  fi
  if ! "$PSA" explain "$arg" 2>/dev/null | grep -qF "$summary"; then
    note_fail "explain $arg: text output lacks summary '$summary'"
  elif ! "$PSA" --error-format=json explain "$arg" 2>/dev/null | python3 -c "
import json,sys
d=json.load(sys.stdin)
assert d['rule']=='$rule', d
want_code = 'PSA-R$arg' if '$arg'.isdigit() else '$arg'
assert d['code']==want_code, d
want_note = '$note' or None
assert d.get('note')==want_note, d
want_hint = '$hint' or None
if want_hint: assert d.get('hint')==want_hint, d
"; then
    note_fail "explain $arg: JSON form mismatch"
  elif [ -n "$note" ] && ! "$PSA" explain "$arg" 2>/dev/null | grep -qF "note: $note"; then
    note_fail "explain $arg: text output lacks note '$note'"
  elif [ -n "$hint" ] && ! "$PSA" explain "$arg" 2>/dev/null | grep -qF "hint: $hint"; then
    note_fail "explain $arg: text output lacks hint '$hint'"
  else
    note_pass "explain $arg"
  fi
done < explain_cases.txt

# ---- explain paths (G-20 / G18-02 + G18-07)
# G18-02: unknown explain codes are usage-class failures
# (PSA-H001, rc=2), rendered as one diagnostic in both formats --
# the old bare eprintln gave JSON consumers non-JSON stderr.
# The message text is unchanged from the old eprintln; only the
# rendering and the exit code changed (1 -> 2). The four calls
# live with the other usage failures below (check_usage_fail is
# defined there); they pin text first line + substring + hint
# line + no usage text, and the JSON single object + rc=2.
# G18-07a: a reserved panic code prints a JSON object in JSON mode
# (was plain text); text mode is unchanged.
if ! "$PSA" explain 77137 2>/dev/null | grep -qF "panic 77137 - reserved: unassigned in the psa-std segment (77137-77139)"; then
  note_fail "explain 77137: text form changed"
elif ! "$PSA" --error-format=json explain 77137 2>/dev/null | python3 -c '
import json,sys
d=json.load(sys.stdin)
assert d["code"]=="PSA-R77137", d
assert d["rule"]=="reserved", d
assert d["kind"]=="runtime", d
assert d["message"].startswith("reserved:"), d
assert d.get("category")=="reserved", d
assert "cp_surface" not in d, d
'; then
  note_fail "explain 77137: JSON form mismatch"
else
  note_pass "explain 77137 reserved json"
fi
# G18-07b: panic JSON carries category + CPython surface (text
# already prints them); a code with no CPython surface omits it.
if ! "$PSA" --error-format=json explain 77069 2>/dev/null | python3 -c '
import json,sys
d=json.load(sys.stdin)
assert d["code"]=="PSA-R77069", d
assert d["rule"]=="attribute-not-found", d
assert d["kind"]=="runtime", d
assert d.get("category")=="runtime-core", d
assert d.get("cp_surface")=="AttributeError", d
assert d.get("hint"), d
'; then
  note_fail "explain 77069: JSON fields mismatch"
else
  note_pass "explain 77069 json fields"
fi
if ! "$PSA" --error-format=json explain 77030 2>/dev/null | python3 -c '
import json,sys
d=json.load(sys.stdin)
assert d["code"]=="PSA-R77030", d
assert d.get("category")=="runtime-core", d
assert "cp_surface" not in d, d
'; then
  note_fail "explain 77030: JSON fields mismatch"
else
  note_pass "explain 77030 json fields"
fi
# G18-07c: registry JSON carries shown_as (the text `shown as:`
# line); the message keeps the raw template.
check_explain_shown_as() {
  local code="$1" msg="$2" shown="$3"
  if ! "$PSA" explain "$code" 2>/dev/null | grep -qF "shown as: $shown"; then
    note_fail "explain $code: text form lacks shown as"
  elif ! "$PSA" --error-format=json explain "$code" 2>/dev/null | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d["message"]==sys.argv[1], d; assert d.get("shown_as")==sys.argv[2], d' "$msg" "$shown"; then
    note_fail "explain $code: JSON shown_as mismatch"
  else
    note_pass "explain $code shown_as"
  fi
}
check_explain_shown_as PSA-E5003 'function `{}` has defaults or *args/**kwargs parameters and cannot be used as a value yet (D3 v1 callable slice)' 'function `{}` has defaults or *args/**kwargs parameters and cannot be used as a value yet'
check_explain_shown_as PSA-P001 'expected {:?}, found {:?}' 'expected {}, found {}'
# G18-07d: SPECIAL_CODES explain carries the hint from the same
# source as the runtime diagnostic (HOST_RULES for H004-H010, the
# call-site string for H011, the usage-fail string for H001).
# G-32 / G31-02: the other six special codes now read the same
# shared constants the runtime uses (diag.rs) -- pin the hints,
# not their absence (the old no-hint pins are superseded).
check_special_hint() {
  local code="$1" want="$2"
  if ! "$PSA" explain "$code" 2>/dev/null | grep -qF "hint: $want"; then
    note_fail "explain $code: text form lacks hint"
  elif ! "$PSA" --error-format=json explain "$code" 2>/dev/null | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d.get("hint")==sys.argv[1], d' "$want"; then
    note_fail "explain $code: JSON hint mismatch"
  else
    note_pass "explain $code hint"
  fi
}
check_special_hint PSA-H001 'run `psa help` for usage'
check_special_hint PSA-H004 'break the cycle: move the shared definition into a third module and import it from both sides'
check_special_hint PSA-H005 'keep module top levels to defs, classes and literal assignments; move other statements into a function'
check_special_hint PSA-H006 'rename one of the two classes so the names no longer collide'
check_special_hint PSA-H007 'rename the from-import or the existing definition so the names no longer collide'
check_special_hint PSA-H008 'import the class by its plain name, or import the module and qualify the class'
check_special_hint PSA-H009 'rename the from-import or the earlier imported name so they no longer collide'
check_special_hint PSA-H010 'use `import <module>` and call its functions through the module instead of a from-import'
check_special_hint PSA-H011 'check that the module defines this name'
check_special_hint PSA-E1001 're-bind `name` before line use-line, or bind a copy at line move-line'
check_special_hint PSA-E1002 're-bind `name` before line use-line'
check_special_hint PSA-E6009 'please report this with the source file'
check_special_hint PSA-E9000 'this error is not in the diagnostic registry yet; please report it with the source file'
check_special_hint PSA-L900 'this error is not in the diagnostic registry yet; please report it with the source file'
check_special_hint PSA-P900 'this error is not in the diagnostic registry yet; please report it with the source file'

# ---- import diagnostics (G-19 / G18-01): H004-H010 carry a hint
# (HOST_RULES) in both formats. An import negative needs its module
# files next to the main file, so these run in a scratch dir with
# the modules copied in; the site is the import anchor (line:col,
# role "import").
check_import_negative() {
  local src="$1" label="$2" code="$3" spec="$4"; shift 4
  local tmp; tmp="$(mktemp -d)"
  cp "$src" "$tmp/case.psa"
  for m in "$@"; do cp "cases/$m" "$tmp/"; done
  if (cd "$tmp" && "$PSA" emit case.psa >/dev/null 2>t.err); then
    note_fail "$label: negative accepted in text mode"
  elif ! head -1 "$tmp/t.err" | grep -qF "error[$code]:"; then
    note_fail "$label: text first line lacks error[$code]: $(head -1 "$tmp/t.err")"
  elif ! grep -q "^hint:" "$tmp/t.err"; then
    note_fail "$label: text form lacks a hint: line"
  else
    note_pass "$label text"
  fi
  if (cd "$tmp" && "$PSA" --error-format=json emit case.psa >/dev/null 2>j.err); then
    note_fail "$label: negative accepted in JSON mode"
  elif ! check_json_diag "$tmp/j.err" "$code" "host" 1 "$spec" hint; then
    note_fail "$label: JSON diagnostic mismatch ($(head -c 200 "$tmp/j.err"))"
  else
    note_pass "$label json"
  fi
  rm -rf "$tmp"
}

check_import_negative cases/neg_import_circ.psa "import circular" PSA-H004 "1:1:import" mod_a.psa mod_b.psa
check_import_negative cases/neg_import_toplevel.psa "import module-top-level" PSA-H005 "1:1:import" mod_top.psa
check_import_negative cases/neg_import_classcoll.psa "import module-class-collision" PSA-H006 "2:1:import" mod_c1.psa mod_c2.psa
check_import_negative cases/neg_import_fromcoll.psa "import from-import-collision" PSA-H007 "4:1:import" mod_m.psa
check_import_negative cases/neg_import_classalias.psa "import from-import-class-alias" PSA-H008 "1:1:import" mod_cls.psa
check_import_negative cases/neg_import_namecoll.psa "import from-import-name-collision" PSA-H009 "2:1:import" mod_lit.psa
check_import_negative cases/neg_import_fromstd.psa "import from-import-std-module" PSA-H010 "1:1:import"
# G-34: module-carried emit negatives. E1027 needs a module file
# next to the main file (the borrow analysis only misses the
# callee when it is called through the module, not by plain name),
# so it cannot live in cases.txt -- check_one_negative copies a
# single file. Same shape as the import section, kind emit.
check_module_negative() {
  local src="$1" label="$2" code="$3" spec="$4"; shift 4
  local tmp; tmp="$(mktemp -d)"
  cp "$src" "$tmp/case.psa"
  for m in "$@"; do cp "cases/$m" "$tmp/"; done
  if (cd "$tmp" && "$PSA" emit case.psa >/dev/null 2>t.err); then
    note_fail "$label: negative accepted in text mode"
  elif ! head -1 "$tmp/t.err" | grep -qF "error[$code]:"; then
    note_fail "$label: text first line lacks error[$code]: $(head -1 "$tmp/t.err")"
  elif ! grep -q "^hint:" "$tmp/t.err"; then
    note_fail "$label: text form lacks a hint: line"
  else
    note_pass "$label text"
  fi
  if (cd "$tmp" && "$PSA" --error-format=json emit case.psa >/dev/null 2>j.err); then
    note_fail "$label: negative accepted in JSON mode"
  elif ! check_json_diag "$tmp/j.err" "$code" "emit" 1 "$spec" hint; then
    note_fail "$label: JSON diagnostic mismatch ($(head -c 200 "$tmp/j.err"))"
  else
    note_pass "$label json"
  fi
  rm -rf "$tmp"
}

check_module_clean() {
  local src="$1" label="$2"; shift 2
  local tmp; tmp="$(mktemp -d)"
  cp "$src" "$tmp/case.psa"
  for m in "$@"; do cp "cases/$m" "$tmp/"; done
  if ! (cd "$tmp" && "$PSA" emit case.psa >/dev/null 2>o.err); then
    note_fail "$label: rejected in text mode: $(head -1 "$tmp/o.err")"
  elif [ -s "$tmp/o.err" ]; then
    note_fail "$label: wrote to stderr in text mode"
  elif ! (cd "$tmp" && "$PSA" --error-format=json emit case.psa >/dev/null 2>o2.err); then
    note_fail "$label: rejected in JSON mode"
  elif [ -s "$tmp/o2.err" ]; then
    note_fail "$label: wrote to stderr in JSON mode"
  else
    note_pass "$label"
  fi
  rm -rf "$tmp"
}

check_module_negative cases/neg_move_borrowed_param_import.psa "e1027 move borrowed param into imported fn" PSA-E1027 "3:5:error" mod_move.psa
check_module_clean cases/ok_move_borrowed_param_import.psa "e1027 move borrowed param into imported fn legal-twin" mod_move.psa


# E1028 is retired (G-19): re-binding is legal, so the three shapes
# must emit cleanly in both formats.
check_one_clean cases/ok_e1028_rebind.psa "e1028 rebind module-level"
check_one_clean cases/ok_e1028_rebind_fn.psa "e1028 rebind function-local"
check_one_clean cases/ok_e1028_rebind_list.psa "e1028 rebind list"
# E5049 / E5050 are retired: literal arguments are general expressions.
check_one_clean cases/ok_call_list_literal_arg.psa "e5049 list literal argument"
check_one_clean cases/ok_call_dict_literal_arg.psa "e5050 dict literal argument"

# G-45 (muse 37138): the capturing lambda is legal (G-44 voided
# neg_lambda_capture.psa), but the suite had zero positive cases
# for the capturing shape -- ok_lambda_capture.psa held a
# non-capturing lambda and was not wired in. It cannot live in
# cases.txt: the loop above derives neg+ok from one stem, and
# neg_lambda_capture.psa is void, so a cases.txt line would fail
# the negative check. Enrolled here instead, same explicit
# check_one_clean precedent as the e1028 rebind shapes above.
# The file content is now the capturing shape (x = 5;
# f = lambda y: x + y; print(f(1))), identical to the void neg
# file it replaces as the positive case.
check_one_clean cases/ok_lambda_capture.psa "lambda_capture capturing lambda"

# G-19 / G18-01: the seven import rules live in HOST_RULES, so a
# rule name resolves to its code with the hint (the runtime
# diagnostic and the rule-name explain share the same table).
for pair in circular-import:PSA-H004 module-top-level:PSA-H005 module-class-collision:PSA-H006 from-import-collision:PSA-H007 from-import-class-alias:PSA-H008 from-import-name-collision:PSA-H009 from-import-std-module:PSA-H010; do
  rule="${pair%%:*}"; code="${pair##*:}"
  if ! "$PSA" explain "$rule" 2>/dev/null | grep -qF "$code ($rule)"; then
    note_fail "explain $rule: text form lacks $code ($rule)"
  elif ! "$PSA" --error-format=json explain "$rule" 2>/dev/null | python3 -c "
import json,sys
d=json.load(sys.stdin)
assert d['code']=='$code', d
assert d['rule']=='$rule', d
assert d['kind']=='host', d
assert d.get('hint'), d
"; then
    note_fail "explain $rule: JSON form mismatch"
  else
    note_pass "explain $rule"
  fi
done

# host explain (G-01): PSA-H002/PSA-H003 list their real rules
# (the old host-file-error / host-pipeline-error names are gone),
# and a rule name resolves to its code.
for rule in cannot-read-file invalid-utf8 cannot-write-file cannot-copy-file cannot-read-module not-a-psa-file runtime-file-foreign; do
  if ! "$PSA" explain "$rule" 2>/dev/null | grep -qF "PSA-H002 ($rule)"; then
    note_fail "explain $rule: text form lacks PSA-H002 ($rule)"
  elif ! "$PSA" --error-format=json explain "$rule" 2>/dev/null | python3 -c "
import json,sys
d=json.load(sys.stdin)
assert d['code']=='PSA-H002', d
assert d['rule']=='$rule', d
assert d['kind']=='host', d
assert d.get('hint'), d
"; then
    note_fail "explain $rule: JSON form mismatch"
  else
    note_pass "explain $rule"
  fi
done
for rule in cannot-run-host host-output-missing host-pipeline-failed; do
  if ! "$PSA" explain "$rule" 2>/dev/null | grep -qF "PSA-H003 ($rule)"; then
    note_fail "explain $rule: text form lacks PSA-H003 ($rule)"
  elif ! "$PSA" --error-format=json explain "$rule" 2>/dev/null | python3 -c "
import json,sys
d=json.load(sys.stdin)
assert d['code']=='PSA-H003', d
assert d['rule']=='$rule', d
assert d['kind']=='host', d
assert d.get('hint'), d
"; then
    note_fail "explain $rule: JSON form mismatch"
  else
    note_pass "explain $rule"
  fi
done
for rule in io-error bad-map unsupported-version stale-map not-in-map source-index-out-of-range; do
  if ! "$PSA" explain "$rule" 2>/dev/null | grep -qF "PSA-H012 ($rule)"; then
    note_fail "explain $rule: text form lacks PSA-H012 ($rule)"
  elif ! "$PSA" --error-format=json explain "$rule" 2>/dev/null | python3 -c "
import json,sys
d=json.load(sys.stdin)
assert d['code']=='PSA-H012', d
assert d['rule']=='$rule', d
assert d['kind']=='host', d
assert d.get('hint'), d
"; then
    note_fail "explain $rule: JSON form mismatch"
  else
    note_pass "explain $rule"
  fi
done
# code-level: the whole rule list, text + JSON (NDJSON, one object per rule)
if ! "$PSA" explain PSA-H002 2>/dev/null | grep -qF "PSA-H002 (7 rules)"; then
  note_fail "explain PSA-H002: text form lacks rule list"
elif ! "$PSA" explain PSA-H002 2>/dev/null | grep -qF "cannot-read-file: a file could not be read"; then
  note_fail "explain PSA-H002: text form lacks cannot-read-file"
elif ! "$PSA" --error-format=json explain PSA-H002 2>/dev/null | python3 -c "
import json,sys
rows=[json.loads(l) for l in sys.stdin if l.strip()]
assert [r['rule'] for r in rows]==['cannot-read-file','invalid-utf8','cannot-write-file','cannot-copy-file','cannot-read-module','not-a-psa-file','runtime-file-foreign'], rows
assert all(r['code']=='PSA-H002' and r.get('hint') for r in rows), rows
"; then
  note_fail "explain PSA-H002: JSON rule list mismatch"
else
  note_pass "explain PSA-H002 rule list"
fi
if ! "$PSA" explain PSA-H003 2>/dev/null | grep -qF "PSA-H003 (3 rules)"; then
  note_fail "explain PSA-H003: text form lacks rule list"
elif ! "$PSA" explain PSA-H003 2>/dev/null | grep -qF "host-output-missing: the host reported success but produced no output.bin"; then
  note_fail "explain PSA-H003: text form lacks host-output-missing"
elif ! "$PSA" --error-format=json explain PSA-H003 2>/dev/null | python3 -c "
import json,sys
rows=[json.loads(l) for l in sys.stdin if l.strip()]
assert [r['rule'] for r in rows]==['cannot-run-host','host-output-missing','host-pipeline-failed'], rows
assert all(r['code']=='PSA-H003' and r.get('hint') for r in rows), rows
"; then
  note_fail "explain PSA-H003: JSON rule list mismatch"
else
  note_pass "explain PSA-H003 rule list"
fi
if ! "$PSA" explain PSA-H012 2>/dev/null | grep -qF "PSA-H012 (6 rules)"; then
  note_fail "explain PSA-H012: text form lacks rule list"
elif ! "$PSA" explain PSA-H012 2>/dev/null | grep -qF "stale-map: the source map is stale"; then
  note_fail "explain PSA-H012: text form lacks stale-map"
elif ! "$PSA" --error-format=json explain PSA-H012 2>/dev/null | python3 -c "
import json,sys
rows=[json.loads(l) for l in sys.stdin if l.strip()]
assert [r['rule'] for r in rows]==['io-error','bad-map','unsupported-version','stale-map','not-in-map','source-index-out-of-range'], rows
assert all(r['code']=='PSA-H012' and r.get('hint') for r in rows), rows
"; then
  note_fail "explain PSA-H012: JSON rule list mismatch"
else
  note_pass "explain PSA-H012 rule list"
fi
# G-17: the size guardrail has its own code PSA-H013 (one rule).
if ! "$PSA" explain map-too-large 2>/dev/null | grep -qF "PSA-H013 (map-too-large)"; then
  note_fail "explain map-too-large: text form lacks PSA-H013 (map-too-large)"
elif ! "$PSA" --error-format=json explain map-too-large 2>/dev/null | python3 -c "
import json,sys
d=json.load(sys.stdin)
assert d['code']=='PSA-H013', d
assert d['rule']=='map-too-large', d
assert d['kind']=='host', d
assert d.get('hint'), d
"; then
  note_fail "explain map-too-large: JSON form mismatch"
else
  note_pass "explain map-too-large"
fi
if ! "$PSA" explain PSA-H013 2>/dev/null | grep -qF "PSA-H013 (1 rules)"; then
  note_fail "explain PSA-H013: text form lacks rule list"
elif ! "$PSA" explain PSA-H013 2>/dev/null | grep -qF "map-too-large: the source map file exceeds the 16 MiB size limit"; then
  note_fail "explain PSA-H013: text form lacks map-too-large"
elif ! "$PSA" --error-format=json explain PSA-H013 2>/dev/null | python3 -c "
import json,sys
rows=[json.loads(l) for l in sys.stdin if l.strip()]
assert [r['rule'] for r in rows]==['map-too-large'], rows
assert all(r['code']=='PSA-H013' and r.get('hint') for r in rows), rows
"; then
  note_fail "explain PSA-H013: JSON rule list mismatch"
else
  note_pass "explain PSA-H013 rule list"
fi
# the old made-up rule names fail loudly now
if "$PSA" explain host-file-error >/dev/null 2>&1; then
  note_fail "explain host-file-error: expected loud failure, got rc=0"
elif "$PSA" explain host-pipeline-error >/dev/null 2>&1; then
  note_fail "explain host-pipeline-error: expected loud failure, got rc=0"
else
  note_pass "explain host-file-error/host-pipeline-error loud-fail"
fi

# usage failures (G-08/G-09): PSA-H001, rc=2, text + JSON.
# check_usage_fail <label> <substring> <usage-0/1> [psa args...]
# Text: first line error[PSA-H001]:, the substring, a hint: line,
# and the usage text iff usage=1. JSON (--error-format=json
# prepended): exactly one object, code PSA-H001, rule usage-error,
# kind host, non-empty hint, no usage text.
check_usage_fail() {
  local label="$1" want="$2" want_usage="$3"; shift 3
  "$PSA" "$@" >/dev/null 2>/tmp/diag_u.err; local rc=$?
  if [ "$rc" != 2 ]; then
    note_fail "$label: rc=$rc, want 2"
  elif ! head -1 /tmp/diag_u.err | grep -qF "error[PSA-H001]:"; then
    note_fail "$label: text first line lacks error[PSA-H001]: $(head -1 /tmp/diag_u.err)"
  elif ! grep -qF -- "$want" /tmp/diag_u.err; then
    note_fail "$label: text lacks '$want'"
  elif ! grep -q "^hint:" /tmp/diag_u.err; then
    note_fail "$label: text form lacks a hint: line"
  elif [ "$want_usage" = 1 ] && ! grep -q "^usage: psa" /tmp/diag_u.err; then
    note_fail "$label: text form lacks the usage text"
  elif [ "$want_usage" = 0 ] && grep -q "^usage: psa" /tmp/diag_u.err; then
    note_fail "$label: text form unexpectedly carries the usage text"
  elif ! { "$PSA" --error-format=json "$@" >/dev/null 2>/tmp/diag_uj.err; [ "$?" = 2 ]; }; then
    note_fail "$label: JSON rc is not 2"
  elif ! python3 -c "
import json,sys
raw=open('/tmp/diag_uj.err').read()
lines=[l for l in raw.splitlines() if l.strip()]
assert len(lines)==1, lines
d=json.loads(lines[0])
assert d['code']=='PSA-H001', d
assert d['rule']=='usage-error', d
assert d['kind']=='host', d
assert d.get('hint'), d
assert 'usage: psa' not in raw, 'usage text leaked into JSON mode'
"; then
    note_fail "$label: JSON form mismatch ($(head -c 200 /tmp/diag_uj.err))"
  else
    note_pass "$label"
  fi
}
check_usage_fail "usage no-args" "missing command" 1
check_usage_fail "usage unknown-command" 'unknown command `frobnicate`' 1 frobnicate
check_usage_fail "usage missing-file" "missing .psa file" 0 emit
check_usage_fail "usage bad-format" "bad --error-format value" 0 --error-format=xml emit x.psa
check_usage_fail "usage format-needs-value" "--error-format needs a value" 0 --error-format
check_usage_fail "usage explain-missing-code" "missing code" 0 explain
# G-20 / G18-02: unknown explain codes are usage-class failures
# (PSA-H001, rc=2) -- see the G-20 section above for the rest of
# the explain-path checks. The message text is unchanged from the
# old bare eprintln; only the rendering and rc changed (1 -> 2).
check_usage_fail "explain unknown-code" 'unknown code `PSA-ZZZZ`' 0 explain PSA-ZZZZ
check_usage_fail "explain unknown-panic-code" "unknown panic code 99999" 0 explain 99999
check_usage_fail "explain invalid-panic-code" "is not a valid panic code" 0 explain 99999999999999999999
check_usage_fail "explain unknown-code-no-prefix" 'unknown code `P001`' 0 explain P001
check_usage_fail "usage map-loc-missing-map" "missing <map.json>" 1 map-loc
check_usage_fail "usage map-loc-both" "mutually exclusive" 0 map-loc m.json --psa a:1 --sla 2
check_usage_fail "usage map-loc-need-one" "need exactly one of" 1 map-loc m.json
check_usage_fail "usage map-loc-bad-col" "--col needs a positive integer" 0 map-loc m.json --psa a:1 --col 0
check_usage_fail "usage map-loc-col-sla" "--col only applies to --psa" 0 map-loc m.json --sla 2 --col 3
# a real map for the --psa shape checks: map-loc validates the
# --psa format only after the map is read and verified.
printf 'x = 1\n' > /tmp/diag_map.psa
"$PSA" emit /tmp/diag_map.psa --map-out /tmp/diag_map.json >/dev/null 2>&1
check_usage_fail "usage map-loc-bad-psa" "--psa needs <file>:<line>" 0 map-loc /tmp/diag_map.json --psa foo
check_usage_fail "usage map-loc-bad-line" "bad psa line" 0 map-loc /tmp/diag_map.json --psa a:0
# G-15 / DEF-PSA-SLA-BADVALUE-BARE-RC2: bad --sla values are usage
# failures like bad --col values (PSA-H001, rc=2); the map must be
# valid first, since --sla is validated after the map is read.
check_usage_fail "usage map-loc-bad-sla-zero" "--sla needs a positive integer" 0 map-loc /tmp/diag_map.json --sla 0
check_usage_fail "usage map-loc-bad-sla-alpha" "--sla needs a positive integer" 0 map-loc /tmp/diag_map.json --sla abc
# G-21 / G18-04: unknown flags, extra positionals and missing
# values are loud usage failures (PSA-H001, rc=2), never silent
# ignores. Each shape was verified fail-before on the c737407
# binary (rc=0, no output) -- see repro/g21/failbefore/; the
# flag-like file-slot shapes failed before with a misleading
# H002 (the flag reported as a missing file) instead of H001.
# Fixture: emit writes the runtime sibling next to the source,
# and the worktree cases/ dir is root-owned (ctyun cannot write
# there) -- run the emit-shape checks against a temp-dir copy.
mkdir -p /tmp/diag_g21
cp cases/ok_lambda_capture.psa /tmp/diag_g21/ok.psa
check_usage_fail "usage emit-unknown-flag" "unknown flag" 0 emit /tmp/diag_g21/ok.psa --bogus-flag
check_usage_fail "usage emit-extra-positional" "unexpected argument" 0 emit /tmp/diag_g21/ok.psa extra-positional
check_usage_fail "usage emit-map-out-missing" "--map-out needs a value" 0 emit /tmp/diag_g21/ok.psa --map-out
check_usage_fail "usage emit-map-out-flag-value" "--map-out needs a value" 0 emit /tmp/diag_g21/ok.psa --map-out --embed-sources
check_usage_fail "usage emit-map-out-empty" "--map-out needs a value" 0 emit /tmp/diag_g21/ok.psa --map-out=
check_usage_fail "usage emit-embed-eq" "takes no value" 0 emit /tmp/diag_g21/ok.psa --embed-sources=x
check_usage_fail "usage emit-bogus-eq" "unknown flag" 0 emit /tmp/diag_g21/ok.psa --bogus=x
check_usage_fail "usage build-o-missing" "-o needs a value" 0 build-exe /tmp/diag_g21/ok.psa -o
check_usage_fail "usage build-o-flag-value" "-o needs a value" 0 build-exe /tmp/diag_g21/ok.psa -o --embed-sources
check_usage_fail "usage build-o-eq" "unknown flag" 0 build-exe /tmp/diag_g21/ok.psa -o=out
check_usage_fail "usage emit-flag-as-file" "expected a .psa file" 0 emit --bogus-flag /tmp/diag_g21/ok.psa
check_usage_fail "usage emit-no-cach-typo" "unknown flag" 0 emit /tmp/diag_g21/ok.psa --no-cach
check_usage_fail "usage explain-extra" "unexpected argument" 0 explain PSA-H002 extra
check_usage_fail "usage version-extra" "unexpected argument" 0 version extra
check_usage_fail "usage help-extra" "unexpected argument" 0 help extra
check_usage_fail "usage map-loc-unknown-flag" "unknown flag" 0 map-loc /tmp/diag_map.json --psa /tmp/diag_map.psa:1 --bogus
check_usage_fail "usage map-loc-psa-missing" "--psa needs a value" 0 map-loc /tmp/diag_map.json --psa
check_usage_fail "usage map-loc-col-missing" "--col needs a value" 0 map-loc /tmp/diag_map.json --psa /tmp/diag_map.psa:1 --col
check_usage_fail "usage map-loc-sla-missing" "--sla needs a value" 0 map-loc /tmp/diag_map.json --sla
check_usage_fail "usage map-loc-flag-as-file" "expected a map file" 0 map-loc --psa /tmp/diag_map.psa:1
# G-21 / G18-05: a set-but-invalid PSA_ERROR_FORMAT value is a
# loud usage failure (PSA-H001, rc=2), never a silent fallback
# to text. There is no JSON form to pin for this failure: it
# renders in text because no valid format is selected yet.
# check_env_bad_format <label> <env-assignment> <substring>:
# text first line error[PSA-H001]:, the substring, a hint: line,
# no usage text.
check_env_bad_format() {
  local label="$1" envv="$2" want="$3"
  env "$envv" "$PSA" emit /tmp/diag_g21/ok.psa >/dev/null 2>/tmp/diag_ue.err; local rc=$?
  if [ "$rc" != 2 ]; then
    note_fail "$label: rc=$rc, want 2"
  elif ! head -1 /tmp/diag_ue.err | grep -qF "error[PSA-H001]:"; then
    note_fail "$label: text first line lacks error[PSA-H001]: $(head -1 /tmp/diag_ue.err)"
  elif ! grep -qF -- "$want" /tmp/diag_ue.err; then
    note_fail "$label: text lacks '$want'"
  elif ! grep -q "^hint:" /tmp/diag_ue.err; then
    note_fail "$label: text form lacks a hint: line"
  elif grep -q "^usage: psa" /tmp/diag_ue.err; then
    note_fail "$label: text form unexpectedly carries the usage text"
  else
    note_pass "$label"
  fi
}
check_env_bad_format "usage env-bad-format" "PSA_ERROR_FORMAT=xml" "bad PSA_ERROR_FORMAT value"
check_env_bad_format "usage env-bad-format-empty" "PSA_ERROR_FORMAT=" "bad PSA_ERROR_FORMAT value"
# G-21 / G18-05: a CLI --error-format flag overrides a bad env
# value (the env is only a fallback); the command runs normally.
env PSA_ERROR_FORMAT=xml "$PSA" --error-format=json emit /tmp/diag_g21/ok.psa >/dev/null 2>/tmp/diag_eo.err; eo_rc=$?
if [ "$eo_rc" != 0 ]; then
  note_fail "env-bad-format cli-overrides: rc=$eo_rc, want 0"
elif [ -s /tmp/diag_eo.err ]; then
  note_fail "env-bad-format cli-overrides: unexpected stderr: $(head -c 200 /tmp/diag_eo.err)"
else
  note_pass "env-bad-format cli-overrides"
fi
# map-loc failures (G-15 / DEF-PSA-MAPLOC-NO-DIAG-CODE): PSA-H012, rc=1, text + JSON.
# check_map_error <label> <rule> <substring> [psa args...] pins code PSA-H012;
# check_map_error_code <label> <code> <rule> <substring> [psa args...] pins
# any code (G-17: the size guardrail is PSA-H013, not H012).
# Text: first line error[<code>]:, the substring, a hint: line.
# JSON (--error-format=json prepended): exactly one object, code <code>,
# rule <rule>, kind host, non-empty hint.
# NOTE (G-24): the sixth H012 rule (source-index-out-of-range) used to
# have no black-box case here (a map with more than 65535 sources was
# considered out of scope to generate; G-16 fixed the parser spin that
# used to make a 3.6 MB / 65537-source probe hang). The G-24 section
# below now covers it black-box with a generated 65537-source fixture
# (empty sha256 entries, so verify_sources skips them) plus its query
# site; the explain PSA-H012 rule-list check below still pins the rule.
check_map_error_code() {
  local label="$1" code="$2" rule="$3" want="$4"; shift 4
  "$PSA" "$@" >/dev/null 2>/tmp/diag_m.err; local rc=$?
  if [ "$rc" != 1 ]; then
    note_fail "$label: rc=$rc, want 1"
  elif ! head -1 /tmp/diag_m.err | grep -qF "error[$code]:"; then
    note_fail "$label: text first line lacks error[$code]: $(head -1 /tmp/diag_m.err)"
  elif ! grep -qF -- "$want" /tmp/diag_m.err; then
    note_fail "$label: text lacks '$want'"
  elif ! grep -q "^hint:" /tmp/diag_m.err; then
    note_fail "$label: text form lacks a hint: line"
  elif ! { "$PSA" --error-format=json "$@" >/dev/null 2>/tmp/diag_mj.err; [ "$?" = 1 ]; }; then
    note_fail "$label: JSON rc is not 1"
  elif ! python3 -c "
import json,sys
raw=open('/tmp/diag_mj.err').read()
lines=[l for l in raw.splitlines() if l.strip()]
assert len(lines)==1, lines
d=json.loads(lines[0])
assert d['code']=='$code', d
assert d['rule']=='$rule', d
assert d['kind']=='host', d
assert d.get('hint'), d
"; then
    note_fail "$label: JSON form mismatch ($(head -c 200 /tmp/diag_mj.err))"
  else
    note_pass "$label"
  fi
}
check_map_error() {
  local label="$1" rule="$2" want="$3"; shift 3
  check_map_error_code "$label" "PSA-H012" "$rule" "$want" "$@"
}
check_map_error "map-loc io-error" "io-error" "cannot read" map-loc /tmp/diag_nope.json --psa ok.psa:1
printf 'not json{' > /tmp/diag_badmap.json
check_map_error "map-loc bad-map" "bad-map" "map JSON parse error" map-loc /tmp/diag_badmap.json --psa ok.psa:1
python3 -c "
import json
m=json.load(open('/tmp/diag_map.json'))
m['version']=2
json.dump(m,open('/tmp/diag_ver2.json','w'))
"
check_map_error "map-loc unsupported-version" "unsupported-version" "unsupported map version 2" map-loc /tmp/diag_ver2.json --psa ok.psa:1
cp /tmp/diag_map.psa /tmp/diag_stale.psa
"$PSA" emit /tmp/diag_stale.psa --map-out /tmp/diag_stale.json >/dev/null 2>&1
printf 'x = 2\n' >> /tmp/diag_stale.psa
check_map_error "map-loc stale-map" "stale-map" "sha256 mismatch" map-loc /tmp/diag_stale.json --psa /tmp/diag_stale.psa:1
check_map_error "map-loc not-in-map" "not-in-map" "is not in this map" map-loc /tmp/diag_map.json --psa /tmp/diag_other.psa:1
# G-16 (DEF-PSA-SRCMAP-QUADRATIC-UTF8): illegal UTF-8 in a map is still
# rejected loudly as bad-map (H012, rc=1), with the byte offset of the
# first invalid byte. The probe file is built byte-exact: the 0xFF byte
# sits at offset 46, so the position is pinned, not approximate.
python3 -c 'open("/tmp/diag_badutf8.json","wb").write(b"{\"version\": 1, \"sources\": [\"ok.psa\"], \"bad\": \"\xff\"}")'
check_map_error "map-loc bad-utf8" "bad-map" "map JSON parse error at byte 46" map-loc /tmp/diag_badutf8.json --psa ok.psa:1
# G-17: a map over the size guardrail is rejected loudly under its own
# code PSA-H013 (rule map-too-large, rc=1) instead of being parsed.
# MAX_MAP_BYTES is 16 MiB; the fixture is one byte over. Content is
# NUL bytes (valid UTF-8); the size check fires before any parsing.
# The message states the actual size and the limit, pinned exactly.
head -c 16777217 /dev/zero > /tmp/diag_bigmap.json
check_map_error_code "map-loc map-too-large" "PSA-H013" "map-too-large" "map file is too large (16777217 bytes, limit 16777216 bytes)" map-loc /tmp/diag_bigmap.json --psa ok.psa:1
# G-24 (muse 34726): map failures carry structured sites for real
# positions, or honestly empty sites where no position exists.
# Fixtures mirror the G-24 survey probes (repro/g24): one minimal
# valid map (single-line JSON, embedded content, matching sha) plus
# one mutation per shape. The suite directory is /tmp/diag_g24t/
# (fresh name: the survey's /tmp/diag_g24/ is root-owned and this
# suite runs as ctyun). The p14 shape reuses /tmp/diag_bigmap.json
# from the G-17 check above (same whole-file refusal, same rule).
# check_map_sites <label> <code> <rule> <site-spec> [psa args...]
# site-spec: "" pins sites == []; else the check_json_diag spec
# ("line:role" / "line:col:role" / "line:col:byte_offset:role",
# comma-separated, in order). Runs text + JSON, asserts rc=1, the
# text first line, a hint: line, the text site line exactly when a
# site is expected (and no site line when sites are honestly empty),
# and the exact JSON sites content (code + rule + kind + hint too).
check_map_sites() {
  local label="$1" code="$2" rule="$3" spec="$4"; shift 4
  "$PSA" "$@" >/dev/null 2>/tmp/diag_g24t.err; local rc=$?
  if [ "$rc" != 1 ]; then
    note_fail "$label: rc=$rc, want 1"
  elif ! head -1 /tmp/diag_g24t.err | grep -qF "error[$code]:"; then
    note_fail "$label: text first line lacks error[$code]: $(head -1 /tmp/diag_g24t.err)"
  elif ! grep -q "^hint:" /tmp/diag_g24t.err; then
    note_fail "$label: text form lacks a hint: line"
  elif [ -n "$spec" ] && ! grep -q "^  --> line " /tmp/diag_g24t.err; then
    note_fail "$label: text form lacks the site line"
  elif [ -z "$spec" ] && grep -q "^  --> line " /tmp/diag_g24t.err; then
    note_fail "$label: text form unexpectedly carries a site line"
  elif ! { "$PSA" --error-format=json "$@" >/dev/null 2>/tmp/diag_g24tj.err; [ "$?" = 1 ]; }; then
    note_fail "$label: JSON rc is not 1"
  elif ! check_json_diag /tmp/diag_g24tj.err "$code" host 0 "$spec" hint; then
    note_fail "$label: JSON diagnostic mismatch ($(head -c 300 /tmp/diag_g24tj.err))"
  elif ! python3 - "$rule" "$spec" <<'PYEOF'
import json, sys
rule, spec = sys.argv[1], sys.argv[2]
d = json.loads(open('/tmp/diag_g24tj.err').read().splitlines()[0])
assert d['rule'] == rule, d
if spec == '':
    assert d['sites'] == [], d
PYEOF
  then
    note_fail "$label: JSON rule/sites mismatch ($(head -c 300 /tmp/diag_g24tj.err))"
  else
    note_pass "$label"
  fi
}
mkdir -p /tmp/diag_g24t
python3 - <<'PYEOF'
import json, hashlib, os, copy
D = "/tmp/diag_g24t"
os.makedirs(D, exist_ok=True)
def sha(b): return hashlib.sha256(b).hexdigest()
content = b"x = 1\n"
base = {
  "version": 1,
  "generator": "psa-g24-probe",
  "sources": [{"path": "ok.psa", "sha256": sha(content), "content": "x = 1\n"}],
  "generated": {"path": "ok.sla", "sha256": sha(b"dummy-sla\n"), "lines": 1},
  "segments": [{"gen": {"line": 1, "col_start": 0, "col_end": 5, "line_end": 1},
                "src": {"source": 0, "line": 1, "col_start": 0, "col_end": 5},
                "origin": "user", "kind": "stmt", "name": None, "precision": "exact"}],
  "panic_sites": []
}
def w(name, obj):
    with open(os.path.join(D, name), "w") as f:
        json.dump(obj, f)
w("base.json", base)
b = copy.deepcopy(base); b["version"] = 2; w("bad-version.json", b)
b = copy.deepcopy(base); del b["version"]; w("no-version.json", b)
b = copy.deepcopy(base); del b["sources"]; w("no-sources.json", b)
b = copy.deepcopy(base); del b["segments"]; w("no-segments.json", b)
b = copy.deepcopy(base); b["segments"][0]["gen"]["line"] = 3; b["segments"][0]["gen"]["col_start"] = 5; b["segments"][0]["gen"]["col_end"] = 2; w("seg-inverted.json", b)
b = copy.deepcopy(base); b["segments"][0]["gen"]["line"] = 5; b["segments"][0]["gen"]["line_end"] = 5; b["segments"][0]["src"]["source"] = 70000; w("seg-bad-src.json", b)
b = copy.deepcopy(base); del b["segments"][0]["gen"]["line"]; w("seg-missing-field.json", b)
b = copy.deepcopy(base); b["sources"][0]["content"] = "x = 2\n"; w("stale-sha.json", b)
b = copy.deepcopy(base); b["sources"] = [{"path": "gone.psa", "sha256": sha(b"y = 1\n"), "content": None}]; b["segments"] = []; w("stale-missing.json", b)
b = copy.deepcopy(base)
b["sources"] = [
  {"path": "a/dup.psa", "sha256": sha(b"x = 1\n"), "content": "x = 1\n"},
  {"path": "b/dup.psa", "sha256": sha(b"x = 1\n"), "content": "x = 1\n"},
]
b["segments"] = []; w("ambiguous.json", b)
srcs = [{"path": "s%d.psa" % i, "sha256": "", "content": None} for i in range(65537)]
b = copy.deepcopy(base); b["sources"] = srcs; b["segments"] = []; w("many-sources.json", b)
raw = open(os.path.join(D, "base.json"), "rb").read()
open(os.path.join(D, "json-syntax.json"), "wb").write(raw[:40])
open(os.path.join(D, "json-empty.json"), "wb").write(b"")
open(os.path.join(D, "json-non-object.json"), "wb").write(b"[1,2]")
prefix = raw[:46]
assert len(prefix) == 46
open(os.path.join(D, "bad-utf8.json"), "wb").write(prefix + b"\xff" + raw[46:])
open(os.path.join(D, "ok.psa"), "wb").write(content)
PYEOF
# Controls: valid map queries are answers (rc=0, status mapped).
"$PSA" map-loc /tmp/diag_g24t/base.json --psa ok.psa:1 >/tmp/diag_g24t.out 2>/tmp/diag_g24t.err; c_rc=$?
if [ "$c_rc" != 0 ]; then
  note_fail "map-loc valid psa query: rc=$c_rc, want 0"
elif ! grep -q '"status":"mapped"' /tmp/diag_g24t.out; then
  note_fail "map-loc valid psa query: not mapped"
else
  note_pass "map-loc valid psa query"
fi
"$PSA" map-loc /tmp/diag_g24t/base.json --sla 1 >/tmp/diag_g24t.out 2>/tmp/diag_g24t.err; c_rc=$?
if [ "$c_rc" != 0 ]; then
  note_fail "map-loc valid sla query: rc=$c_rc, want 0"
elif ! grep -q '"status":"mapped"' /tmp/diag_g24t.out; then
  note_fail "map-loc valid sla query: not mapped"
else
  note_pass "map-loc valid sla query"
fi
# Map-file parse positions (G24-01): byte offset + converted line/col.
# base.json is single-line JSON, so byte N sits at line 1, column N+1.
check_map_sites "map-loc bad-map truncated sites" "PSA-H012" "bad-map" "1:41:40:map-file" map-loc /tmp/diag_g24t/json-syntax.json --psa ok.psa:1
check_map_sites "map-loc bad-map empty sites" "PSA-H012" "bad-map" "1:1:0:map-file" map-loc /tmp/diag_g24t/json-empty.json --psa ok.psa:1
check_map_sites "map-loc bad-map bad-utf8 sites" "PSA-H012" "bad-map" "1:47:46:map-file" map-loc /tmp/diag_g24t/bad-utf8.json --psa ok.psa:1
# Segment structure errors (G24-01): generated line + span-start column
# (map columns are 0-based, Site columns 1-based, so col = col_start+1).
check_map_sites "map-loc bad-map inverted-span sites" "PSA-H012" "bad-map" "3:6:generated-segment" map-loc /tmp/diag_g24t/seg-inverted.json --psa ok.psa:1
check_map_sites "map-loc bad-map bad-src sites" "PSA-H012" "bad-map" "5:1:generated-segment" map-loc /tmp/diag_g24t/seg-bad-src.json --psa ok.psa:1
# Query positions (G24-03/G24-04): the queried file:line, role query.
check_map_sites "map-loc not-in-map sites" "PSA-H012" "not-in-map" "1:query" map-loc /tmp/diag_g24t/base.json --psa nosuch.psa:1
check_map_sites "map-loc not-in-map ambiguous sites" "PSA-H012" "not-in-map" "1:query" map-loc /tmp/diag_g24t/ambiguous.json --psa dup.psa:1
check_map_sites "map-loc source-index-out-of-range sites" "PSA-H012" "source-index-out-of-range" "1:query" map-loc /tmp/diag_g24t/many-sources.json --psa s65536.psa:1
# Honestly empty sites (muse 34726): io errors, file-level rejections,
# missing fields, stale maps — no position exists to structure.
check_map_sites "map-loc io-error missing sites" "PSA-H012" "io-error" "" map-loc /tmp/diag_g24t/nope.json --psa ok.psa:1
check_map_sites "map-loc io-error is-dir sites" "PSA-H012" "io-error" "" map-loc /tmp/diag_g24t --psa ok.psa:1
check_map_sites "map-loc bad-map non-object sites" "PSA-H012" "bad-map" "" map-loc /tmp/diag_g24t/json-non-object.json --psa ok.psa:1
check_map_sites "map-loc bad-map no-version sites" "PSA-H012" "bad-map" "" map-loc /tmp/diag_g24t/no-version.json --psa ok.psa:1
check_map_sites "map-loc unsupported-version sites" "PSA-H012" "unsupported-version" "" map-loc /tmp/diag_g24t/bad-version.json --psa ok.psa:1
check_map_sites "map-loc bad-map no-sources sites" "PSA-H012" "bad-map" "" map-loc /tmp/diag_g24t/no-sources.json --psa ok.psa:1
check_map_sites "map-loc bad-map no-segments sites" "PSA-H012" "bad-map" "" map-loc /tmp/diag_g24t/no-segments.json --psa ok.psa:1
check_map_sites "map-loc bad-map missing-field sites" "PSA-H012" "bad-map" "" map-loc /tmp/diag_g24t/seg-missing-field.json --psa ok.psa:1
check_map_sites "map-loc map-too-large sites" "PSA-H013" "map-too-large" "" map-loc /tmp/diag_bigmap.json --psa ok.psa:1
check_map_sites "map-loc stale-map sha sites" "PSA-H012" "stale-map" "" map-loc /tmp/diag_g24t/stale-sha.json --psa ok.psa:1
check_map_sites "map-loc stale-map missing sites" "PSA-H012" "stale-map" "" map-loc /tmp/diag_g24t/stale-missing.json --psa ok.psa:1
# Usage failures (H001, rc=2) and the emit --map-out write failure
# (H002, rc=1) keep honestly empty sites by design (G-21 / G-15).
"$PSA" --error-format=json map-loc /tmp/diag_g24t/base.json --sla abc >/dev/null 2>/tmp/diag_g24tu.err; u_rc=$?
if [ "$u_rc" != 2 ]; then
  note_fail "map-loc bad-sla sites: rc=$u_rc, want 2"
elif ! python3 -c "import json; d=json.loads(open('/tmp/diag_g24tu.err').read().splitlines()[0]); assert d['code']=='PSA-H001' and d['sites']==[], d"; then
  note_fail "map-loc bad-sla sites: JSON mismatch ($(head -c 200 /tmp/diag_g24tu.err))"
else
  note_pass "map-loc bad-sla sites empty"
fi
"$PSA" --error-format=json map-loc /tmp/diag_g24t/base.json >/dev/null 2>/tmp/diag_g24tu.err; u_rc=$?
if [ "$u_rc" != 2 ]; then
  note_fail "map-loc missing query sites: rc=$u_rc, want 2"
elif ! python3 -c "import json; d=json.loads(open('/tmp/diag_g24tu.err').read().splitlines()[0]); assert d['code']=='PSA-H001' and d['sites']==[], d"; then
  note_fail "map-loc missing query sites: JSON mismatch ($(head -c 200 /tmp/diag_g24tu.err))"
else
  note_pass "map-loc missing query sites empty"
fi
"$PSA" --error-format=json emit /tmp/diag_g24t/ok.psa --map-out /nonexistent-dir/m.json >/dev/null 2>/tmp/diag_g24tu.err; u_rc=$?
if [ "$u_rc" != 1 ]; then
  note_fail "map-out write failure sites: rc=$u_rc, want 1"
elif ! python3 -c "import json; d=json.loads(open('/tmp/diag_g24tu.err').read().splitlines()[0]); assert d['code']=='PSA-H002' and d['rule']=='cannot-write-file' and d['sites']==[], d"; then
  note_fail "map-out write failure sites: JSON mismatch ($(head -c 200 /tmp/diag_g24tu.err))"
else
  note_pass "map-out write failure sites empty"
fi
# Explain output (G-20 design): every rule object carries empty sites.
if ! "$PSA" --error-format=json explain PSA-H012 2>/dev/null | python3 -c "
import json,sys
objs=[json.loads(l) for l in sys.stdin if l.strip()]
assert len(objs)==6, objs
assert all(o['sites']==[] for o in objs), objs
"; then
  note_fail "explain PSA-H012 sites: not all empty"
else
  note_pass "explain PSA-H012 sites empty"
fi
if ! "$PSA" --error-format=json explain PSA-H013 2>/dev/null | python3 -c "
import json,sys
objs=[json.loads(l) for l in sys.stdin if l.strip()]
assert len(objs)==1, objs
assert all(o['sites']==[] for o in objs), objs
"; then
  note_fail "explain PSA-H013 sites: not all empty"
else
  note_pass "explain PSA-H013 sites empty"
fi

# --no-cache refusal is NOT a usage failure (contract, rc=1).
# G-32 / G31-03 (supersedes the G-19 text form): the text form
# now carries the stable code (error[PSA-H001]: ...) like the
# JSON form; the contract message template is unchanged.
"$PSA" --no-cache emit cases/ok_lambda_capture.psa >/dev/null 2>/tmp/diag_nc.err; nc_rc=$?
if [ "$nc_rc" != 1 ]; then
  note_fail "no-cache emit: rc=$nc_rc, want 1"
elif ! head -1 /tmp/diag_nc.err | grep -qF "error[PSA-H001]: Error: --no-cache only applies to commands that compile"; then
  note_fail "no-cache emit: text form changed: $(head -1 /tmp/diag_nc.err)"
elif ! grep -qF 'hint: run `psa help` for usage' /tmp/diag_nc.err; then
  note_fail "no-cache emit: text form lacks the hint line"
else
  note_pass "no-cache emit refusal carries H001"
fi
# G-19 / G18-03: in JSON mode the refusal is a parseable diagnostic
# object (H001 usage-error, rc=1) with no usage text; text mode
# carries the same H001 object (G-32 / G31-03, pinned above).
"$PSA" --error-format=json --no-cache emit cases/ok_lambda_capture.psa >/dev/null 2>/tmp/diag_nc_j.err; ncj_rc=$?
if [ "$ncj_rc" != 1 ]; then
  note_fail "no-cache emit json: rc=$ncj_rc, want 1"
elif grep -qF "usage: psa" /tmp/diag_nc_j.err; then
  note_fail "no-cache emit json: usage text leaked into JSON mode"
elif ! python3 -c "
import json,sys
d=json.load(open('/tmp/diag_nc_j.err'))
assert d['code']=='PSA-H001', d
assert d['rule']=='usage-error', d
assert d['kind']=='host', d
assert 'only applies to commands that compile' in d['message'], d
assert d.get('hint'), d
"; then
  note_fail "no-cache emit json: JSON object mismatch ($(head -c 200 /tmp/diag_nc_j.err))"
else
  note_pass "no-cache emit json refusal"
fi

# G-25 / muse 34873 (3): emit to a closed pipe exits silently with
# 141 (pipe convention), never a Rust panic (rc=101) and never a
# diagnostic: EPIPE is not an error to report, the reader just went
# away. (G-22 used to report PSA-H014 rc=1 here; the ruling
# supersedes that for EPIPE. Non-EPIPE write errors still report
# H014 rc=1 — see check_write_full below.)
# check_broken_pipe <label> [psa args...]: stdout is piped to
# `head -c 10`, which reads 10 bytes then exits. The fixture emits
# ~268 KiB of .sla, far over the 64 KiB pipe buffer, so the writer
# must block on a full buffer once the reader is gone and the next
# write fails with EPIPE deterministically. (A small fixture is NOT
# enough: the 587-byte ok.psa output can land whole in the buffer
# before the reader exits, and the old binary then returned rc=0.)
# Text and JSON alike: rc=141, stderr empty, no "panicked" text.
check_broken_pipe() {
  local label="$1"; shift
  "$PSA" "$@" 2>/tmp/diag_b.err | head -c 10 >/dev/null; local rc=${PIPESTATUS[0]}
  if [ "$rc" != 141 ]; then
    note_fail "$label: rc=$rc, want 141"
  elif [ -s /tmp/diag_b.err ]; then
    note_fail "$label: stderr not empty on EPIPE: $(head -c 200 /tmp/diag_b.err)"
  elif ! { "$PSA" --error-format=json "$@" 2>/tmp/diag_bj.err | head -c 10 >/dev/null; [ "${PIPESTATUS[0]}" = 141 ]; }; then
    note_fail "$label: JSON rc is not 141"
  elif [ -s /tmp/diag_bj.err ]; then
    note_fail "$label: JSON stderr not empty on EPIPE"
  else
    note_pass "$label"
  fi
}
mkdir -p /tmp/diag_g22
cp cases/ok_lambda_capture.psa /tmp/diag_g22/ok.psa
# Broken-pipe fixture: 10000 plain assignments emit ~268 KiB of .sla
# (see the check_broken_pipe comment); generated, not checked in.
python3 -c "open('/tmp/diag_g22/big.psa','w').write(''.join(f'v{i} = {i}\n' for i in range(10000)))"
check_broken_pipe "emit broken-pipe" emit /tmp/diag_g22/big.psa
check_broken_pipe "emit broken-pipe map-out" emit /tmp/diag_g22/big.psa --map-out /tmp/diag_g22/big.psa-map.json
# G-22 / ruling (3): a failed stdout write skips the runtime sibling
# and the --map-out file (fail-fast): no artifact may point at
# output that was never delivered. The control emit to a file proves
# the fixture would have produced both files on success.
rm -rf /tmp/diag_g22skip; mkdir -p /tmp/diag_g22skip
cp /tmp/diag_g22/big.psa /tmp/diag_g22skip/ok.psa
"$PSA" emit /tmp/diag_g22skip/ok.psa --map-out /tmp/diag_g22skip/ok.psa-map.json 2>/tmp/diag_bs.err | head -c 10 >/dev/null; bs_rc=${PIPESTATUS[0]}
if [ "$bs_rc" != 141 ]; then
  note_fail "emit broken-pipe skips sibling+map: rc=$bs_rc, want 141"
elif [ -e /tmp/diag_g22skip/psa_runtime.sla ]; then
  note_fail "emit broken-pipe skips sibling+map: runtime sibling was written"
elif [ -e /tmp/diag_g22skip/ok.psa-map.json ]; then
  note_fail "emit broken-pipe skips sibling+map: map file was written"
else
  "$PSA" emit /tmp/diag_g22skip/ok.psa --map-out /tmp/diag_g22skip/ok.psa-map.json >/tmp/diag_g22skip/ok.sla 2>/tmp/diag_bs2.err; bs2_rc=$?
  if [ "$bs2_rc" != 0 ]; then
    note_fail "emit broken-pipe skips sibling+map: control emit rc=$bs2_rc, want 0"
  elif [ ! -e /tmp/diag_g22skip/psa_runtime.sla ] || [ ! -e /tmp/diag_g22skip/ok.psa-map.json ]; then
    note_fail "emit broken-pipe skips sibling+map: control emit did not write sibling+map"
  else
    note_pass "emit broken-pipe skips sibling+map"
  fi
fi
# G-22: the broken-pipe diagnostic has its own code PSA-H014 (two rules since G-26).
if ! "$PSA" explain broken-pipe 2>/dev/null | grep -qF "PSA-H014 (broken-pipe)"; then
  note_fail "explain broken-pipe: text form lacks PSA-H014 (broken-pipe)"
elif ! "$PSA" --error-format=json explain broken-pipe 2>/dev/null | python3 -c "
import json,sys
d=json.load(sys.stdin)
assert d['code']=='PSA-H014', d
assert d['rule']=='broken-pipe', d
assert d['kind']=='host', d
assert d.get('hint'), d
"; then
  note_fail "explain broken-pipe: JSON form mismatch"
else
  note_pass "explain broken-pipe"
fi
# G-26 (G26-02): the second H014 rule, for a build-exe whose
# working directory vanished mid-build.
if ! "$PSA" explain current-dir-unknown 2>/dev/null | grep -qF "PSA-H014 (current-dir-unknown)"; then
  note_fail "explain current-dir-unknown: text form lacks PSA-H014 (current-dir-unknown)"
elif ! "$PSA" --error-format=json explain current-dir-unknown 2>/dev/null | python3 -c "
import json,sys
d=json.load(sys.stdin)
assert d['code']=='PSA-H014', d
assert d['rule']=='current-dir-unknown', d
assert d['kind']=='host', d
assert d.get('hint'), d
"; then
  note_fail "explain current-dir-unknown: JSON form mismatch"
else
  note_pass "explain current-dir-unknown"
fi
if ! "$PSA" explain PSA-H014 2>/dev/null | grep -qF "PSA-H014 (2 rules)"; then
  note_fail "explain PSA-H014: text form lacks rule list"
elif ! "$PSA" explain PSA-H014 2>/dev/null | grep -qF "broken-pipe: stdout output could not be written"; then
  note_fail "explain PSA-H014: text form lacks broken-pipe"
elif ! "$PSA" --error-format=json explain PSA-H014 2>/dev/null | python3 -c "
import json,sys
rows=[json.loads(l) for l in sys.stdin if l.strip()]
assert [r['rule'] for r in rows]==['broken-pipe', 'current-dir-unknown'], rows
assert all(r['code']=='PSA-H014' and r.get('hint') for r in rows), rows
"; then
  note_fail "explain PSA-H014: JSON rule list mismatch"
else
  note_pass "explain PSA-H014 rule list"
fi

# G-30 (route A): an assert with a message must pass `psa check`.
# Before the fix the emitted label code called sa_io_stderr /
# sa_io_write_all / STR_PTR / STR_LEN inline from main scope, where
# those names do not resolve, so every assert with a message failed
# check with H003 even when it passed. The label now goes through
# __psa_print_err, a helper defined in psa_runtime.sla itself.
# Needs a usable sla (PSA_SLA or `sla` on PATH): skipped with a
# note when absent, like the corpus section.
check_assert_msg() {
  local sla_bin="${PSA_SLA:-}"
  if [ -z "$sla_bin" ]; then sla_bin="$(command -v sla || true)"; fi
  if [ -z "$sla_bin" ] || [ ! -x "$sla_bin" ]; then
    echo "skip: assert-with-message check (no sla binary: set PSA_SLA)"
    return 0
  fi
  local td; td="$(mktemp -d /tmp/diag_g30_assert.XXXXXX)"
  cp "$SELF_DIR/cases/ok_assert_msg.psa" "$td/case.psa"
  (cd "$td" && PSA_SLA="$sla_bin" "$PSA" check case.psa >/dev/null 2>/tmp/diag_g30a.err); local rc=$?
  if [ "$rc" != 0 ]; then
    note_fail "assert-with-message check: rc=$rc, want 0 ($(head -c 300 /tmp/diag_g30a.err))"
  elif [ -s /tmp/diag_g30a.err ]; then
    note_fail "assert-with-message check: stderr not empty ($(head -c 300 /tmp/diag_g30a.err))"
  elif ! { (cd "$td" && PSA_SLA="$sla_bin" "$PSA" --error-format=json check case.psa >/dev/null 2>/tmp/diag_g30aj.err); [ "$?" = 0 ]; }; then
    note_fail "assert-with-message check (JSON): rc is not 0 ($(head -c 300 /tmp/diag_g30aj.err))"
  elif [ -s /tmp/diag_g30aj.err ]; then
    note_fail "assert-with-message check (JSON): stderr not empty ($(head -c 300 /tmp/diag_g30aj.err))"
  else
    note_pass "assert-with-message check"
  fi
  rm -rf "$td"
}
check_assert_msg

# G-30 (G26-A3): H014 current-dir-unknown must fire at runtime, not
# just in `psa explain`. Trigger: LD_PRELOAD a small shared object
# (getcwd_fail.c, compiled here with cc) that makes getcwd() fail
# with ENOENT, but only when the process image is the psa binary
# itself (it reads /proc/self/exe); the sla subprocess is therefore
# unaffected and the build reaches the current_dir() call in
# build-exe, which must fail cleanly with H014 current-dir-unknown
# (rc=1, host kind, hint) instead of the old rc=101 unwrap panic.
# The text form may carry a `psa: note:` line first (it depends on
# prior .sa_cache state in the work dir), so the error line is
# grepped, not pinned to line 1; the JSON form may carry the same
# note, so the JSON assertion skips non-JSON lines. Needs cc, a
# usable sla, and a usable sa (build-exe shells out to ):
# skipped with a note when any is absent.
check_current_dir_h014() {
  if ! command -v cc >/dev/null 2>&1; then
    echo "skip: H014 current-dir-unknown runtime check (no cc)"
    return 0
  fi
  local sla_bin="${PSA_SLA:-}"
  if [ -z "$sla_bin" ]; then sla_bin="$(command -v sla || true)"; fi
  if [ -z "$sla_bin" ] || [ ! -x "$sla_bin" ]; then
    echo "skip: H014 current-dir-unknown runtime check (no sla binary: set PSA_SLA)"
    return 0
  fi
  # build-exe shells out to `sa` (the sla runs `sa build-exe`); the
  # sci `sa` lives outside the normal PATH, so resolve it the same
  # way (SA_BIN or PATH) and put its dir first for the invocation.
  local sa_bin="${SA_BIN:-}"
  if [ -z "$sa_bin" ]; then sa_bin="$(command -v sa || true)"; fi
  if [ -z "$sa_bin" ] || [ ! -x "$sa_bin" ]; then
    echo "skip: H014 current-dir-unknown runtime check (no sa binary: set SA_BIN or put sa on PATH)"
    return 0
  fi
  local td; td="$(mktemp -d /tmp/diag_g30_h014.XXXXXX)"
  if ! cc -shared -fPIC -o "$td/getcwd_fail.so" "$SELF_DIR/getcwd_fail.c" -ldl 2>/tmp/diag_g30h.err; then
    note_fail "H014 current-dir-unknown: cc failed to build getcwd_fail.so ($(head -c 300 /tmp/diag_g30h.err))"
    rm -rf "$td"
    return 0
  fi
  mkdir -p "$td/t1" "$td/t2"
  printf 'print(1)\n' > "$td/t1/case.psa"
  printf 'print(1)\n' > "$td/t2/case.psa"
  (cd "$td/t1" && PATH="$(dirname "$sa_bin"):$PATH" LD_PRELOAD="$td/getcwd_fail.so" PSA_SLA="$sla_bin" "$PSA" build-exe case.psa >/dev/null 2>/tmp/diag_g30h.err); local rc=$?
  if [ "$rc" != 1 ]; then
    note_fail "H014 current-dir-unknown: rc=$rc, want 1"
  elif ! grep -qF "error[PSA-H014]:" /tmp/diag_g30h.err; then
    note_fail "H014 current-dir-unknown: text form lacks error[PSA-H014]: ($(head -c 300 /tmp/diag_g30h.err))"
  elif ! grep -qF "cannot determine the current working directory" /tmp/diag_g30h.err; then
    note_fail "H014 current-dir-unknown: text form lacks the message ($(head -c 300 /tmp/diag_g30h.err))"
  elif grep -q "panicked" /tmp/diag_g30h.err; then
    note_fail "H014 current-dir-unknown: panic text leaked into the diagnostic"
  elif ! grep -q "^hint:" /tmp/diag_g30h.err; then
    note_fail "H014 current-dir-unknown: text form lacks a hint: line"
  elif ! { (cd "$td/t2" && PATH="$(dirname "$sa_bin"):$PATH" LD_PRELOAD="$td/getcwd_fail.so" PSA_SLA="$sla_bin" "$PSA" --error-format=json build-exe case.psa >/dev/null 2>/tmp/diag_g30hj.err); [ "$?" = 1 ]; }; then
    note_fail "H014 current-dir-unknown: JSON rc is not 1 ($(head -c 300 /tmp/diag_g30hj.err))"
  elif ! python3 -c "
import json,sys
objs=[json.loads(l) for l in open('/tmp/diag_g30hj.err') if l.strip().startswith('{')]
assert len(objs)==1, objs
d=objs[0]
assert d['code']=='PSA-H014', d
assert d['rule']=='current-dir-unknown', d
assert d['kind']=='host', d
assert d['sites']==[], d
assert 'cannot determine the current working directory' in d['message'], d
assert d.get('hint'), d
"; then
    note_fail "H014 current-dir-unknown: JSON form mismatch ($(head -c 300 /tmp/diag_g30hj.err))"
  else
    note_pass "H014 current-dir-unknown runtime"
  fi
  rm -rf "$td"
}
check_current_dir_h014

# G-26 / muse 35038 (1): the expression-nesting depth limit
# (PSA-P064, 256 levels) turns the old stack-overflow aborts
# (rc=134) into clean parse diagnostics (rc=1); the map JSON
# parser bounds its nesting to the same limit (H012 bad-map,
# rc=1). The old binary aborted on every shape below; the new
# binary must reject all of them cleanly, and 256 levels must
# still emit (boundary). Deep calls bisect to the same 257
# boundary (see the fix result); statement and match-pattern
# nesting are not covered (KNOWN-GAPS.md).
# check_depth_shape <label> <code> <rule> <kind> <site-role> [psa args...]:
# rc=1, first stderr line error[<code>]:, a hint: line, no
# panic text; the JSON form carries the same code/rule/kind,
# a hint, and a site of the pinned role.
check_depth_shape() {
  local label="$1" code="$2" rule="$3" kind="$4" role="$5"; shift 5
  "$PSA" "$@" >/dev/null 2>/tmp/diag_d.err; local rc=$?
  if [ "$rc" != 1 ]; then
    note_fail "$label: rc=$rc, want 1"
  elif ! head -1 /tmp/diag_d.err | grep -qF "error[$code]:"; then
    note_fail "$label: text first line lacks error[$code]: $(head -1 /tmp/diag_d.err)"
  elif grep -q "panicked" /tmp/diag_d.err; then
    note_fail "$label: panic text leaked into the diagnostic"
  elif ! grep -q "^hint:" /tmp/diag_d.err; then
    note_fail "$label: text form lacks a hint: line"
  elif ! { "$PSA" --error-format=json "$@" >/dev/null 2>/tmp/diag_dj.err; [ "$?" = 1 ]; }; then
    note_fail "$label: JSON rc is not 1"
  elif ! python3 -c "
import json,sys
raw=open('/tmp/diag_dj.err').read()
lines=[l for l in raw.splitlines() if l.strip()]
assert len(lines)==1, lines
d=json.loads(lines[0])
assert d['code']=='$code', d
assert d['rule']=='$rule', d
assert d['kind']=='$kind', d
assert d.get('hint'), d
assert d['sites'] and d['sites'][0]['role']=='$role', d
"; then
    note_fail "$label: JSON form mismatch ($(head -c 200 /tmp/diag_dj.err))"
  else
    note_pass "$label"
  fi
}
mkdir -p /tmp/diag_g26t
python3 - <<'PYEOF'
import json
D = "/tmp/diag_g26t"
open(f"{D}/paren-300.psa", "w").write("x = " + "("*300 + "1" + ")"*300 + "\n")
open(f"{D}/paren-600.psa", "w").write("x = " + "("*600 + "1" + ")"*600 + "\n")
open(f"{D}/list-300.psa", "w").write("x = " + "["*300 + "1" + "]"*300 + "\n")
open(f"{D}/binop-300.psa", "w").write("x = " + "1+"*300 + "1\n")
open(f"{D}/attr-300.psa", "w").write("x = a" + ".b"*300 + "\n")
open(f"{D}/call-300.psa", "w").write("x = " + "f("*300 + "1" + ")"*300 + "\n")
open(f"{D}/fstr-1000.psa", "w").write("x = f\"" + "{f\""*1000 + "1" + "\"}"*1000 + "\"\n")
open(f"{D}/json-30000.json", "w").write("["*30000 + "1" + "]"*30000 + "\n")
open(f"{D}/paren-256.psa", "w").write("x = " + "("*256 + "1" + ")"*256 + "\n")
open(f"{D}/paren-257.psa", "w").write("x = " + "("*257 + "1" + ")"*257 + "\n")
PYEOF
check_depth_shape "deep paren 300" PSA-P064 expression-nesting-too-deep parse found-token emit /tmp/diag_g26t/paren-300.psa
check_depth_shape "deep paren 600" PSA-P064 expression-nesting-too-deep parse found-token emit /tmp/diag_g26t/paren-600.psa
check_depth_shape "deep list 300" PSA-P064 expression-nesting-too-deep parse found-token emit /tmp/diag_g26t/list-300.psa
check_depth_shape "deep binop 300" PSA-P064 expression-nesting-too-deep parse found-token emit /tmp/diag_g26t/binop-300.psa
check_depth_shape "deep attr 300" PSA-P064 expression-nesting-too-deep parse found-token emit /tmp/diag_g26t/attr-300.psa
check_depth_shape "deep call 300" PSA-P064 expression-nesting-too-deep parse found-token emit /tmp/diag_g26t/call-300.psa
check_depth_shape "deep f-string 1000" PSA-P064 expression-nesting-too-deep parse found-token emit /tmp/diag_g26t/fstr-1000.psa
check_depth_shape "deep JSON 30000" PSA-H012 bad-map host map-file map-loc /tmp/diag_g26t/json-30000.json --sla 1
# boundary: 256 parens still emit, 257 are refused with P064.
(cd /tmp/diag_g26t && "$PSA" emit paren-256.psa >/dev/null 2>/tmp/diag_d256.err); rc256=$?
"$PSA" emit /tmp/diag_g26t/paren-257.psa >/dev/null 2>/tmp/diag_d257.err; rc257=$?
if [ "$rc256" != 0 ]; then
  note_fail "deep paren 256: expected clean emit, got rc=$rc256 ($(head -1 /tmp/diag_d256.err))"
elif [ "$rc257" != 1 ] || ! grep -qF "error[PSA-P064]:" /tmp/diag_d257.err; then
  note_fail "deep paren 257: expected PSA-P064 rc=1 (rc=$rc257, $(head -1 /tmp/diag_d257.err))"
else
  note_pass "deep paren boundary 256/257"
fi
# the new code explains, by code and by rule name, in both forms.
if ! "$PSA" explain PSA-P064 2>/dev/null | grep -qF "PSA-P064 (expression-nesting-too-deep)"; then
  note_fail "explain PSA-P064: text form lacks PSA-P064 (expression-nesting-too-deep)"
elif ! "$PSA" explain PSA-P064 2>/dev/null | grep -qF "message template: nesting is too deep (depth {} exceeds the maximum of {})"; then
  note_fail "explain PSA-P064: text form lacks the message template"
# (rule names do not resolve for compile-time codes -- explain
# takes the code only; host rules are the exception. Verified
# against the old binary: `explain expected-token` is H001.)
elif ! "$PSA" --error-format=json explain PSA-P064 2>/dev/null | python3 -c "
import json,sys
d=json.load(sys.stdin)
assert d['code']=='PSA-P064', d
assert d['rule']=='expression-nesting-too-deep', d
assert d['kind']=='parse', d
assert d.get('hint'), d
assert d.get('note'), d
"; then
  note_fail "explain PSA-P064: JSON form mismatch"
else
  note_pass "explain PSA-P064"
fi

# G-25 / muse 34873 (3): a non-EPIPE stdout write error still
# reports PSA-H014 (rc=1). /dev/full fails every write with ENOSPC,
# deterministically and independent of output size — the small-output
# race that haunts `| head` cannot happen here.
# check_write_full <label> [psa args...]: stdout redirected to
# /dev/full. Text: rc=1, first line error[PSA-H014]:, the
# write-failure message with the ENOSPC cause, a hint: line, no
# "panicked" text. JSON: exactly one object, code PSA-H014, rule
# broken-pipe, kind host, non-empty hint.
check_write_full() {
  local label="$1"; shift
  "$PSA" "$@" >/dev/full 2>/tmp/diag_f.err; local rc=$?
  if [ "$rc" != 1 ]; then
    note_fail "$label: rc=$rc, want 1"
  elif ! head -1 /tmp/diag_f.err | grep -qF "error[PSA-H014]:"; then
    note_fail "$label: text first line lacks error[PSA-H014]: $(head -1 /tmp/diag_f.err)"
  elif ! grep -qF "No space left on device" /tmp/diag_f.err; then
    note_fail "$label: text lacks the ENOSPC cause"
  elif ! grep -q "^hint:" /tmp/diag_f.err; then
    note_fail "$label: text form lacks a hint: line"
  elif grep -q "panicked" /tmp/diag_f.err; then
    note_fail "$label: Rust panic leaked into stderr"
  else
    "$PSA" --error-format=json "$@" >/dev/full 2>/tmp/diag_fj.err; local jrc=$?
    if [ "$jrc" != 1 ]; then
      note_fail "$label: JSON rc=$jrc, want 1"
    elif ! python3 -c "
import json,sys
raw=open('/tmp/diag_fj.err').read()
lines=[l for l in raw.splitlines() if l.strip()]
assert len(lines)==1, lines
d=json.loads(lines[0])
assert d['code']=='PSA-H014', d
assert d['rule']=='broken-pipe', d
assert d['kind']=='host', d
assert d.get('hint'), d
"; then
      note_fail "$label: JSON form mismatch ($(head -c 200 /tmp/diag_fj.err))"
    else
      note_pass "$label"
    fi
  fi
}
check_write_full "emit write-full" emit /tmp/diag_g22/big.psa
check_write_full "emit write-full map-out" emit /tmp/diag_g22/big.psa --map-out /tmp/diag_g22/big.psa-map.json
check_write_full "version write-full" version
check_write_full "explain write-full" explain 77069
check_write_full "map-loc write-full" map-loc /tmp/diag_g24t/base.json --psa ok.psa:1
# G-25 (1): both streams broken still exits non-zero without a
# panic. emit to /dev/full (ENOSPC) while stderr is closed: the
# H014 diagnostic has nowhere to go, so the only observable is
# the exit code. (Note: with stderr closed, Rust reopens /dev/null
# for fd 2 at startup, so the render lands there; the probe pins
# rc=1 either way. The truly-both-broken shape — stderr to
# /dev/full — is covered by the d08 probe in the .result.)
"$PSA" emit /tmp/diag_g22/big.psa >/dev/full 2>&-; bb_rc=$?
if [ "$bb_rc" != 1 ]; then
  note_fail "emit both-streams-broken: rc=$bb_rc, want 1"
else
  note_pass "emit both-streams-broken"
fi

# G-23: a .psa source file that is not valid UTF-8 is rejected
# under PSA-H002/invalid-utf8 with the byte offset of the first
# invalid byte and its line/column (text + JSON, same numbers).
# Fixtures are generated here (printf, no quoting games):
#   bad1.psa: 0xFF at byte 6 (line 2, col 1)
#   bad2.psa: 0xFF at byte 4, after two 2-byte chars (line 1, col 3
#     in Unicode scalar values -- the byte offset and the column
#     deliberately differ, so the column counts characters)
#   mainmod.psa + badmod.psa: the bad byte is in the imported
#   module (byte 6, line 2, col 1); the import site is the second
#   site and the header names the module file.
mkdir -p /tmp/diag_g23
printf "x = 1\n\xff\ny = 2\n" > /tmp/diag_g23/bad1.psa
printf "\xc3\xa9\xc3\xa9\xff\n" > /tmp/diag_g23/bad2.psa
printf "import badmod\nprint(badmod.v)\n" > /tmp/diag_g23/mainmod.psa
printf "v = 1\n\xff\n" > /tmp/diag_g23/badmod.psa
# check_bad_utf8 <label> <file> <byte> <line> <col> <msg-substring>
#   <header-file> <second-site-or-empty> <psa args...>
# Pins: rc=1; text first line error[PSA-H002] with the offset
# wording; the --> header names the file the position belongs to;
# the conversion note; a hint line; no bare std UTF-8 text; JSON
# one object, rule invalid-utf8, message with the same numbers,
# sites[0] the UTF-8 position, optional sites[1] the second site.
check_bad_utf8() {
  local label="$1" file="$2" byte="$3" line="$4" col="$5" msgsub="$6" hdr="$7" secondsite="$8"; shift 8
  local want="invalid UTF-8 at byte $byte (line $line, column $col)"
  "$PSA" "$@" "$file" >/dev/null 2>/tmp/diag_u.err; local rc=$?
  if [ "$rc" != 1 ]; then
    note_fail "$label: rc=$rc, want 1"
  elif ! head -1 /tmp/diag_u.err | grep -qF "error[PSA-H002]:"; then
    note_fail "$label: text first line lacks error[PSA-H002]: $(head -1 /tmp/diag_u.err)"
  elif ! grep -qF "$want" /tmp/diag_u.err; then
    note_fail "$label: text lacks '$want': $(head -1 /tmp/diag_u.err)"
  elif ! grep -qF "$msgsub" /tmp/diag_u.err; then
    note_fail "$label: text lacks '$msgsub'"
  elif ! sed -n '2p' /tmp/diag_u.err | grep -qF "  --> $hdr:$line:$col"; then
    note_fail "$label: text header is not '  --> $hdr:$line:$col': $(sed -n '2p' /tmp/diag_u.err)"
  elif ! grep -qF "note: byte offset is 0-based" /tmp/diag_u.err; then
    note_fail "$label: text lacks the offset-conversion note"
  elif ! grep -q "^hint:" /tmp/diag_u.err; then
    note_fail "$label: text form lacks a hint: line"
  elif grep -q "stream did not contain valid UTF-8" /tmp/diag_u.err; then
    note_fail "$label: bare std UTF-8 text leaked into the message"
  elif ! { "$PSA" --error-format=json "$@" "$file" >/dev/null 2>/tmp/diag_uj.err; [ "$?" = 1 ]; }; then
    note_fail "$label: JSON rc is not 1"
  elif ! python3 -c "
import json,sys
raw=open('/tmp/diag_uj.err').read()
lines=[l for l in raw.splitlines() if l.strip()]
assert len(lines)==1, lines
d=json.loads(lines[0])
assert d['code']=='PSA-H002', d
assert d['rule']=='invalid-utf8', d
assert d['kind']=='host', d
assert 'invalid UTF-8 at byte $byte (line $line, column $col)' in d['message'], d
assert '$msgsub' in d['message'], d
assert d['sites'] and d['sites'][0]['line']==$line and d['sites'][0]['col']==$col and d['sites'][0]['role']=='error', d
if '$secondsite':
    ln, cl, role = '$secondsite'.split(':')
    assert len(d['sites'])==2 and d['sites'][1]['line']==int(ln) and d['sites'][1]['col']==int(cl) and d['sites'][1]['role']==role, d
assert d.get('note','').startswith('byte offset is 0-based'), d
assert d.get('hint'), d
"; then
    note_fail "$label: JSON form mismatch ($(head -c 300 /tmp/diag_uj.err))"
  else
    note_pass "$label"
  fi
}
check_bad_utf8 "bad-utf8 main file" /tmp/diag_g23/bad1.psa 6 2 1 "cannot read" /tmp/diag_g23/bad1.psa "" emit
check_bad_utf8 "bad-utf8 multibyte col" /tmp/diag_g23/bad2.psa 4 1 3 "cannot read" /tmp/diag_g23/bad2.psa "" emit
check_bad_utf8 "bad-utf8 check command" /tmp/diag_g23/bad1.psa 6 2 1 "cannot read" /tmp/diag_g23/bad1.psa "" check
check_bad_utf8 "bad-utf8 module" /tmp/diag_g23/mainmod.psa 6 2 1 "cannot import module \`badmod\`" /tmp/diag_g23/badmod.psa "1:1:import" emit

# G-32 / G31-01: the registry and the emit sites must agree --
# every registry entry needs an emit site and every emit-site
# message needs a registry entry (drift fails the suite).
if ! python3 "$SELF_DIR/check_registry_agreement.py" "$REPO_ROOT"; then
  note_fail "registry/emitter agreement check failed (see above)"
else
  note_pass "registry/emitter agreement"
fi

echo "----"
if [ "$FAIL" = 0 ]; then
  echo "ALL PASS ($PASSN checks)"
else
  echo "FAILURES PRESENT ($PASSN checks passed)"
fi
exit $FAIL
