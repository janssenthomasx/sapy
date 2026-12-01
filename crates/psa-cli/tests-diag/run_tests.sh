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
#     t_argparse_bad, static int overflow) pinned at the level
#     the design section 7.2 fallback prescribes when the
#     on-site code
#     cannot be observed: emit succeeds, the emitted program /
#     runtime module carries panic(<code>) at the checked path,
#     and `psa explain <code>` renders the frozen rule/summary.
# Plus host-level and `psa explain` checks (panic-code table).
#
# Usage: PSA=/path/to/psa ./run_tests.sh
# Corpus section: PSA_CORPUS=/path/to/corpus (default
# /media/vdb/psa-bench/corpus); skipped with a note when absent.
# Exit code 0 iff every check passes.
set -u
cd "$(dirname "$0")"
PSA="${PSA:?set PSA to the psa binary path}"
FAIL=0
PASSN=0
REPO_ROOT="$(cd ../../.. && pwd)"

note_fail() { echo "FAIL: $1"; FAIL=1; }
note_pass() { PASSN=$((PASSN+1)); echo "pass: $1"; }

# check_json_diag <stderr-file> <expected-code> <expected-kind> [min-sites] [site-spec] [hint]
# site-spec: "line:role,line:role" -- the sites array must match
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
        ln, role = part.split(":", 1)
        want.append((int(ln), role))
    got = [(s["line"], s["role"]) for s in d["sites"]]
    if got != want:
        print("sites", got, "!=", want); sys.exit(1)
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

# ---- batch 2: runtime negatives (design 7.2 fallback level)
# rt|<repo-relative path>|<panic code>|<explain rule>
while IFS='|' read -r tag rel code rule; do
  [ -z "${tag:-}" ] && continue
  case "$tag" in \#*) continue;; esac
  src="$REPO_ROOT/$rel"
  label="runtime $rel"
  tmp="$(mktemp -d)"
  cp "$src" "$tmp/case.psa"
  if ! (cd "$tmp" && "$PSA" emit case.psa > prog.sla 2>e.err); then
    note_fail "$label: emit rejected a runtime negative: $(head -1 "$tmp/e.err")"
  elif ! grep -q "panic($code)" "$tmp/prog.sla" "$tmp/psa_runtime.sla" 2>/dev/null; then
    note_fail "$label: panic($code) not found in emitted program/runtime module"
  elif ! "$PSA" --error-format=json explain "$code" 2>/dev/null | python3 -c "
import json,sys
d=json.load(sys.stdin)
assert d['rule']=='$rule', d
assert d['code']=='PSA-R$code', d
"; then
    note_fail "$label: explain $code JSON rule mismatch"
  elif ! "$PSA" explain "$code" 2>/dev/null | grep -qF "panic $code -"; then
    note_fail "$label: explain $code text form mismatch"
  else
    note_pass "$label"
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
#   exp|<arg>|<rule expected in JSON>|<summary expected in text>
while IFS='|' read -r _tag arg rule summary note; do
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
"; then
    note_fail "explain $arg: JSON form mismatch"
  elif [ -n "$note" ] && ! "$PSA" explain "$arg" 2>/dev/null | grep -qF "note: $note"; then
    note_fail "explain $arg: text output lacks note '$note'"
  else
    note_pass "explain $arg"
  fi
done < explain_cases.txt

echo "----"
if [ "$FAIL" = 0 ]; then
  echo "ALL PASS ($PASSN checks)"
else
  echo "FAILURES PRESENT ($PASSN checks passed)"
fi
exit $FAIL
