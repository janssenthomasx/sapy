#!/bin/bash
# e2e_build.sh <prog.sla> <out-bin> -- build an emitted psa
# program (program .sla + sibling psa_runtime.sla in the cwd)
# into a native executable with the bench host toolchain, and
# leave the binary at <out-bin>. Used by run_tests.sh's opt-in
# end-to-end layer (PSA_E2E=1).
#
# The recipe is the 25027 bench env verified in batch 2
# (2026-12-01); every piece is overridable by env:
#   E2E_SA_BIN   sa (sci) binary        (default below)
#   E2E_HOME     HOME with the sla plugin installed
#   E2E_SLA_STD  sa_plugin_sla sla_std dir
#   E2E_SA_STD   sci sa_std dir (must pair with E2E_SA_BIN)
#   E2E_ZIG_DIR  dir containing the zig binary (for zig cc)
set -u
SLA="${1:?usage: e2e_build.sh <prog.sla> <out-bin>}"
OUT="${2:?usage: e2e_build.sh <prog.sla> <out-bin>}"
SA_BIN="${E2E_SA_BIN:-/media/vdb/r3base-008e66ff/zig-out/bin/sa}"
export PATH="${E2E_ZIG_DIR:-/tools/zig}:$PATH"
export HOME="${E2E_HOME:-/content/plhome-lxxii-clean}"
export SA_PLUGIN_DEV=1
export SLA_STD_DIR="${E2E_SLA_STD:-/media/vdb/sunny-work/sa_plugin_sla/sla_std}"
export SA_STD_DIR="${E2E_SA_STD:-/media/vdb/r3base-008e66ff/sa_std}"
exec "$SA_BIN" build-exe "$SLA" -o "$OUT"
