#!/bin/bash
PSA=/media/vdb/psa-g31-target/release/psa
export PSA_SLA=/media/vdb/plugin-87b451bc/zig-out/bin/sla
export PATH=/media/vdb/sa_all/sci/zig-out/bin:/media/vdb/carrier-triage/rig/tools/zig:$PATH
export SA_PLUGIN_DEV=1
D=/media/vdb/repro/g31/probes/r6
mkdir -p $D; rm -rf /tmp/diag_g31b; mkdir -p /tmp/diag_g31b; cd /tmp/diag_g31b
cp /tmp/diag_g31/ok.psa /tmp/diag_g31/fake_sla_fail.sh /tmp/diag_g31/fake_sla_ok.sh .
printf 'def bar():\n    return 2\n' > mod_e.psa
cp /tmp/diag_g31/mods/mod_d.psa .
printf 'from mod_d import bar\nfrom mod_e import bar\n' > main_h009b.psa
printf 'x = 1\ny = f"{x=1}"\n' > lex_fdebug2.psa
run() { local name="$1"; shift; "$@" > "$D/${name}.out" 2> "$D/${name}.err"; echo "$?" > "$D/${name}.rc"; }
J="--error-format=json"
run h3_unmapped2 env PSA_SLA=/tmp/diag_g31b/fake_sla_fail.sh $PSA check ok.psa
run h3_unmapped2_j env PSA_SLA=/tmp/diag_g31b/fake_sla_fail.sh $PSA $J check ok.psa
run h3_outmissing env PSA_SLA=/tmp/diag_g31b/fake_sla_ok.sh $PSA check ok.psa
run h3_outmissing_j env PSA_SLA=/tmp/diag_g31b/fake_sla_ok.sh $PSA $J check ok.psa
run h9_fixture_b $PSA check main_h009b.psa
run lex_fdebug2 $PSA emit lex_fdebug2.psa
# explain hint-content check (from r4 files)
echo "=== explain hint presence (text: 'hint:' line? json: '\"hint\"' field?) ==="
for code in PSA-E1001 PSA-E1002 PSA-E6009 PSA-E9000 PSA-L900 PSA-P900 PSA-H001 PSA-H011 PSA-E5002 PSA-E1028 PSA-P064; do
  t=$(grep -c "hint:" /media/vdb/repro/g31/probes/r4/ex_${code}.out 2>/dev/null || echo "?")
  j=$(grep -c '"hint"' /media/vdb/repro/g31/probes/r4/ex_${code}_j.out 2>/dev/null || echo "?")
  echo "$code text_hint_lines=$t json_hint=$j :: $(head -3 /media/vdb/repro/g31/probes/r4/ex_${code}.out | tr '\n' '|')"
done
echo "=== r6 summary ==="
for f in "$D"/*.rc; do n=$(basename "$f" .rc); rc=$(cat "$f"); first=$(head -1 "$D/${n}.err" | cut -c1-160); echo "$n rc=$rc :: $first"; done
echo "=== h3_unmapped2_j full stderr ==="; cat "$D/h3_unmapped2_j.err"
echo "=== h3_outmissing_j full stderr ==="; cat "$D/h3_outmissing_j.err"
echo "=== h14_curdir_j full stderr ==="; cat /media/vdb/repro/g31/probes/r5/h14_curdir_j.err
