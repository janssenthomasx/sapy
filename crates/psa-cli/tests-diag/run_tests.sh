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
# (col must be a number; a JSON null col fails the pin).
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
        if len(fields) == 3:
            want.append((int(fields[0]), int(fields[1]), fields[2]))
        else:
            ln, role = part.split(":", 1)
            want.append((int(ln), None, role))
    got = [(s["line"], s.get("col"), s["role"]) for s in d["sites"]]
    want_lr = [(ln, role) for (ln, _c, role) in want]
    got_lr = [(ln, role) for (ln, _c, role) in got]
    if got_lr != want_lr:
        print("sites", got_lr, "!=", want_lr); sys.exit(1)
    for (ln, col, role), g in zip(want, got):
        if col is not None and g[1] != col:
            print("site col", g, "!=", (ln, col, role)); sys.exit(1)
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
# Like check_one_negative but without the hint assertions:
# for unclassified diagnostics (PSA-E9000 & friends), which
# carry no hint by design (no registry entry). Pins the
# code/kind and the exact sites (line:col:role) in JSON and
# error[<code>]: in text. Used by the block-3 desugar
# section (desugar_cases.txt), which pins positions of
# closure-conversion rejections.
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

# ---- block 3 slice 2: desugar-stage (closure-conversion)
# negatives (desugar_cases.txt). The messages are
# unclassified (PSA-E9000 -- no registry entry, hence no
# hint by design), so this section pins position only:
# code/kind/exact sites with columns, in both formats,
# plus each legal twin emitting cleanly.
while IFS='|' read -r tag name code kind spec; do
  [ -z "${tag:-}" ] && continue
  case "$tag" in \#*) continue;; esac
  if [ "$tag" = "neg" ]; then
    check_one_negative_nohint "cases/neg_${name}.psa" "desugar $name" "$code" "$kind" "$spec"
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
