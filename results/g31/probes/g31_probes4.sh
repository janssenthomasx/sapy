#!/bin/bash
PSA=/media/vdb/psa-g31-target/release/psa
export PSA_SLA=/media/vdb/plugin-87b451bc/zig-out/bin/sla
export PATH=/media/vdb/sa_all/sci/zig-out/bin:/media/vdb/carrier-triage/rig/tools/zig:$PATH
export SA_PLUGIN_DEV=1
D=/media/vdb/repro/g31/probes/r4
mkdir -p $D; cd /tmp/diag_g31
# ---- fixtures ----
mkdir -p mods
printf 'import mod_b\nx = 1\n' > mods/mod_a.psa
printf 'import mod_a\ny = 2\n' > mods/mod_b.psa
printf 'import mod_a\nprint("hi")\n' > mods/main_circ.psa
printf 'print(1)\n' > mods/mod_top.psa
printf 'import mod_top\n' > mods/main_top.psa
printf 'class Foo:\n    pass\n' > mods/mod_c1.psa
printf 'class Foo:\n    pass\n' > mods/mod_c2.psa
printf 'import mod_c1\nimport mod_c2\n' > mods/main_collide.psa
printf 'from os import getcwd\n' > mods/main_fromstd.psa
printf 'x = 1\nfrom mod_c1 import Foo as x\n' > mods/main_fromcoll.psa
printf 'from mod_c1 import NoSuchName\n' > mods/main_badname.psa
printf 'import missing_mod\n' > mods/main_missingmod.psa
printf 'x = sa_io_stderr()\n' > host_unmapped.psa
printf 'print(42)\n' > ok.psa
printf 'x = 1\n' > plain.txt
python3 -c "open('badutf8.psa','wb').write(b'x = 1\n\xff\n')"
# big file for pipe tests
python3 -c "open('big.psa','w').write('\n'.join(f'x{i} = {i}' for i in range(10000))+'\n')"
# stale map: build map from ok.psa then change source
"$PSA" check ok.psa >/dev/null 2>&1
cp ok.psa-map.json stale.psa-map.json
printf 'print(43)\n' > ok.psa
# malformed map
printf '{bad json' > malformed.psa-map.json
# too-large map: valid JSON but >16MiB (pad with a big sources entry comment? use a large string field)
python3 -c "
import json
m = {'version': 1, 'sources': [{'path': 'ok.psa', 'sha256': '00'*32}], 'segments': [], 'pad': 'x'*(17*1024*1024)}
open('huge.psa-map.json','w').write(json.dumps(m))
"
run() { # name, then command...
  local name="$1"; shift
  "$@" > "$D/${name}.out" 2> "$D/${name}.err"; echo "$?" > "$D/${name}.rc"
}
J="--error-format=json"
# usage (text+json where applicable)
run u_noargs $PSA
run u_noargs_j $PSA $J
run u_unknown $PSA frobnicate ok.psa
run u_unknown_j $PSA $J frobnicate ok.psa
run u_missingfile $PSA check
run u_unknownflag $PSA check ok.psa --bogus
run u_unknownflag_j $PSA $J check ok.psa --bogus
run u_badfmt $PSA --error-format=xml check ok.psa
run u_nocache_emit $PSA --no-cache emit ok.psa
run u_nocache_emit_j $PSA $J --no-cache emit ok.psa
run u_nocache_version $PSA --no-cache version
run u_explain_missing $PSA explain
run u_maploc_missing $PSA map-loc
run u_maploc_missing_j $PSA $J map-loc
# H002
run h2_missing $PSA check nope.psa
run h2_missing_j $PSA $J check nope.psa
run h2_notpsa $PSA check plain.txt
run h2_badutf8 $PSA check badutf8.psa
run h2_badutf8_j $PSA $J check badutf8.psa
run h2_mapout_bad $PSA emit ok.psa --map-out /nonexistent-dir-xyz/m.json
run h2_mapout_bad_j $PSA $J emit ok.psa --map-out /nonexistent-dir-xyz/m.json
run h2_missingmod $PSA check mods/main_missingmod.psa
run h2_build_o_bad $PSA build-exe ok.psa -o /nonexistent-dir-xyz/out
# H003
run h3_nosla env PSA_SLA=/nonexistent-sla-xyz $PSA check ok.psa
run h3_nosla_j env PSA_SLA=/nonexistent-sla-xyz $PSA $J check ok.psa
run h3_unmapped $PSA check host_unmapped.psa
run h3_unmapped_j $PSA $J check host_unmapped.psa
# H004-H011
run h4_circ $PSA check mods/main_circ.psa
run h5_top $PSA check mods/main_top.psa
run h6_collide $PSA check mods/main_collide.psa
run h10_fromstd $PSA check mods/main_fromstd.psa
run h7_fromcoll $PSA check mods/main_fromcoll.psa
run h11_badname $PSA check mods/main_badname.psa
run h11_badname_j $PSA $J check mods/main_badname.psa
# map-loc
run ml_missing $PSA map-loc nope-map.json --psa ok.psa:1
run ml_missing_j $PSA $J map-loc nope-map.json --psa ok.psa:1
run ml_malformed $PSA map-loc malformed.psa-map.json --psa ok.psa:1
run ml_stale $PSA map-loc stale.psa-map.json --psa ok.psa:1
run ml_notinmap $PSA map-loc ok.psa-map.json --psa other.psa:1
run ml_huge $PSA map-loc huge.psa-map.json --psa ok.psa:1
run ml_both $PSA map-loc ok.psa-map.json --psa ok.psa:1 --sla 1
run ml_badcol $PSA map-loc ok.psa-map.json --psa ok.psa:1 --col 0
run ml_badsla $PSA map-loc ok.psa-map.json --sla xx
run ml_query_ok $PSA map-loc ok.psa-map.json --psa ok.psa:1
run ml_query_unmapped $PSA map-loc ok.psa-map.json --psa ok.psa:99
# explain matrix
for code in PSA-E1001 PSA-E1002 PSA-E6009 PSA-E9000 PSA-L900 PSA-P900 PSA-H001 PSA-H011 PSA-H002 PSA-H003 PSA-H012 PSA-H013 PSA-H014 PSA-P064 PSA-E5002 PSA-E1028 77040 77137 99999 77102 PSA-R77040 cannot-read-file PSA-E4088; do
  run "ex_${code//\//_}" $PSA explain "$code"
  run "ex_${code//\//_}_j" $PSA $J explain "$code"
done
# version/help json mode
run v_version_j $PSA $J version
run v_help_j $PSA $J help
# summary
echo "=== r4 summary: name rc :: first-line ==="
for f in "$D"/*.rc; do
  n=$(basename "$f" .rc); rc=$(cat "$f"); first=$(head -1 "$D/${n}.err" | cut -c1-150)
  echo "$n rc=$rc :: $first"
done
