#!/bin/bash
# Run one positive PSA / CPython fixture pair. Requires both programs to
# succeed and match on stdout AND stderr. Keeps a fresh evidence directory.
set -euo pipefail

if [[ $# -ne 1 || ! $1 =~ ^[A-Za-z0-9_][A-Za-z0-9_-]*$ ]]; then
    printf 'usage: bash %s <fixture-name>\n' "$0" >&2
    exit 2
fi
name=$1
fixture_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)

fail() {
    printf 'E2E-%s %s\n' "$name" "$*" >&2
    exit 1
}

resolve_tool() {
    local path
    if ! path=$(command -v -- "$1") || [[ ! -f "$path" || ! -x "$path" ]]; then
        fail "SETUP-FAIL: executable not found: $1"
    fi
    # Resolve relative executables before moving into the case directory.
    [[ "$path" == /* ]] || path="$PWD/$path"
    printf '%s\n' "$path"
}

[[ -f "$fixture_dir/$name.psa" && -f "$fixture_dir/$name.py" ]] ||
    fail 'SETUP-FAIL: need both .psa and .py fixtures'
psa=$(resolve_tool "${PSA:-psa}")
sa=$(resolve_tool "${SA:-sa}")
python=$(resolve_tool "${PYTHON:-python3}")
sla=
if [[ -n "${SLA:-}" ]]; then
    sla=$(resolve_tool "$SLA")
fi

work=$(mktemp -d "${TMPDIR:-/tmp}/psa-e2e-$name.XXXXXXXX")
cd -- "$work"
printf 'E2E-%s artifacts: %s\n' "$name" "$PWD"
cp -- "$fixture_dir/$name.psa" "$fixture_dir/$name.py" .

capture() {
    local stage=$1 output=$2 rc=0
    shift 2
    "$@" >"$output" 2>"$stage.err" || rc=$?
    printf '%s\n' "$rc" >"$stage.rc" || return 1
    return "$rc"
}

# Oracle viability is a precondition: matching bytes from a failed
# reference process must never validate a positive fixture.
capture expected expected.out "$python" -I -B "./$name.py" ||
    fail "ORACLE-FAIL: CPython exited $?"
capture emit "$name.sla" "$psa" emit "./$name.psa" ||
    fail "EMIT-FAIL: psa exited $?"
[[ -s "$name.sla" ]] || fail 'EMIT-FAIL: missing SLA artifact'
target="./$name.sla"
if [[ -n "$sla" ]]; then
    # Optional standalone SLA text route, without plugin registration.
    target="./$name.sa"
    capture lower lower.out "$sla" build "./$name.sla" --out "$target" ||
        fail "LOWER-FAIL: sla exited $?"
    [[ -s "$target" ]] || fail 'LOWER-FAIL: missing SA artifact'
fi
capture build build.out "$sa" build-exe "$target" -o "./$name.bin" ||
    fail "BUILD-FAIL: sa exited $?"
[[ -x "./$name.bin" ]] || fail 'BUILD-FAIL: no executable produced'
capture got got.out "./$name.bin" || fail "RUN-FAIL: executable exited $?"

mismatch=0
for stream in out err; do
    diff_rc=0
    diff -u "expected.$stream" "got.$stream" >"diff.$stream" || diff_rc=$?
    case "$diff_rc" in
        0) ;;
        1) mismatch=1; cat -- "diff.$stream" >&2 ;;
        *) fail "COMPARE-ERROR: diff of $stream exited $diff_rc" ;;
    esac
done
(( mismatch == 0 )) || fail 'FAIL: output differs from CPython'
printf 'E2E-%s PASS\n' "$name"
