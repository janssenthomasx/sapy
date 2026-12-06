#!/bin/bash
# G-29 assert recheck probes (census section 4): emit-side message carriage +
# check-side failure. PSA = current-head binary (default: G-29 target).
# Env mirrors the harness scripts (sci sa + zig on PATH, SA_PLUGIN_DEV=1).
set -u
PSA=${PSA:-/media/vdb/psa-g29-target/release/psa}
SLA=${PSA_SLA:-/media/vdb/sa_plugin_sla-nocache/zig-out/bin/sla}
export PATH=/media/vdb/sa_all/sci/zig-out/bin:/media/vdb/carrier-triage/rig/tools/zig:$PATH
export SA_PLUGIN_DEV=1
D=${D:-/tmp/diag_g29}
mkdir -p "$D"; cd "$D"
printf 'assert False, "my-marker-msg"\n' > a_msg.psa
printf 'assert False\n' > a_nomsg.psa
printf 'x = 1\nassert x == 1, "should-not-appear"\n' > a_ok.psa
printf 'assert False, 123\n' > a_badmsg.psa
printf 'assert 1\n' > a_badcond.psa
printf 'x = 1\nprint(x)\n' > plain.psa
for f in a_msg a_nomsg a_ok a_badmsg a_badcond plain; do
  "$PSA" emit $f.psa > $f.out 2> $f.err; echo "$f emit rc=$?"
done
echo "a_msg.sla marker: $(grep -c my-marker-msg a_msg.out) AssertionError: $(grep -c AssertionError a_msg.out) panic77040: $(grep -c 'panic(77040)' a_msg.out)"
for f in plain a_nomsg a_msg a_ok; do
  PSA_SLA=$SLA "$PSA" check $f.psa > $f.check.out 2> $f.check.err; echo "$f check rc=$?"
done
