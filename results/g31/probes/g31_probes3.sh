#!/bin/bash
PSA=/media/vdb/psa-g31-target/release/psa
export PSA_SLA=/media/vdb/plugin-87b451bc/zig-out/bin/sla
export PATH=/media/vdb/sa_all/sci/zig-out/bin:/media/vdb/carrier-triage/rig/tools/zig:$PATH
export SA_PLUGIN_DEV=1
D=/media/vdb/repro/g31/probes/r3
mkdir -p $D; cd /tmp/diag_g31
python3 - <<'PYEOF'
cases = {
 "emit_genexp_walrus_elem": 'x = [(y := 1) for y in [1]]\n',
 "emit_psa_env_cap2": 'def f(__psa_env):\n    def g():\n        return __psa_env\n    return g()\n',
 "emit_fstr_print_float": 'x = 3.5\nprint(f"{x}")\n',
 "emit_fstr_print_str": 's = "hi"\nprint(f"{s}")\n',
 "emit_fstr_print_2bool": 'a = True\nb = False\nprint(f"{a} {b}")\n',
 "lex_bytes_esc_trunc2": 'x = b"a\\x1',
 "lex_bytes_esc_unterm2": 'x = b"abc\\',
}
for k, v in cases.items():
    open(f"{k}.psa", "w").write(v)
PYEOF
for f in emit_genexp_walrus_elem emit_psa_env_cap2 emit_fstr_print_float emit_fstr_print_str emit_fstr_print_2bool lex_bytes_esc_trunc2 lex_bytes_esc_unterm2; do
  for fmt in text json; do
    if [ "$fmt" = json ]; then F="--error-format=json"; else F=""; fi
    "$PSA" $F emit "$f.psa" > "$D/${f}.${fmt}.out" 2> "$D/${f}.${fmt}.err"; echo "$?" > "$D/${f}.${fmt}.rc"
  done
done
for f in emit_genexp_walrus_elem emit_psa_env_cap2 emit_fstr_print_float emit_fstr_print_str emit_fstr_print_2bool lex_bytes_esc_trunc2 lex_bytes_esc_unterm2; do
  rc=$(cat "$D/${f}.text.rc"); first=$(head -1 "$D/${f}.text.err"); code=$(grep -o '"code":"[^"]*"' "$D/${f}.json.err" | head -1)
  echo "$f rc=$rc $code :: $first"
done
