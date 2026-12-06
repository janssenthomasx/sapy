#!/bin/bash
PSA=/media/vdb/psa-g31-target/release/psa
export PSA_SLA=/media/vdb/plugin-87b451bc/zig-out/bin/sla
export PATH=/media/vdb/sa_all/sci/zig-out/bin:/media/vdb/carrier-triage/rig/tools/zig:$PATH
export SA_PLUGIN_DEV=1
D=/media/vdb/repro/g31/probes/r2
mkdir -p $D; cd /tmp/diag_g31
python3 - <<'PYEOF'
import os
cases = {
 "lex_bytes_triple": 'x = b"""abc\n',
 "lex_bytes_esc_trunc": 'x = b"a\\x1"\n',
 "lex_bytes_esc_bad": 'x = b"a\\xy"\n',
 "lex_bytes_octal": 'x = b"a\\400"\n',
 "lex_bytes_esc_unterm": 'x = b"abc\\\n',
 "lex_fconv_colon": 'x = f"{1!r q}"\n',
 "lex_fdebug": 'x = f"{1=2}"\n',
 "emit_genexp_walrus": 'x = [y for y in [1] if (z := 1)]\n',
 "emit_walrus_nested_val": 'while (x := (y := 1)):\n    break\n',
 "emit_psa_env_cap": 'def f(__psa_env):\n    x = 1\n    def g():\n        return x\n    return g()\n',
 "emit_fstr_floatvar": 'x = 3.5\ny = f"{x}"\n',
 "emit_fstr_strvar": 's = "hi"\ny = f"{s}"\n',
 "emit_fstr_twobool": 'a = True\nb = False\ny = f"{a} {b}"\n',
 "emit_fstr_dyn": 'x = [1, 2]\ny = f"{x}"\n',
}
for k, v in cases.items():
    open(f"{k}.psa", "w").write(v)
PYEOF
for f in lex_bytes_triple lex_bytes_esc_trunc lex_bytes_esc_bad lex_bytes_octal lex_bytes_esc_unterm lex_fconv_colon lex_fdebug emit_genexp_walrus emit_walrus_nested_val emit_psa_env_cap emit_fstr_floatvar emit_fstr_strvar emit_fstr_twobool emit_fstr_dyn; do
  for fmt in text json; do
    if [ "$fmt" = json ]; then F="--error-format=json"; else F=""; fi
    "$PSA" $F emit "$f.psa" > "$D/${f}.${fmt}.out" 2> "$D/${f}.${fmt}.err"; echo "$?" > "$D/${f}.${fmt}.rc"
  done
done
for f in lex_bytes_triple lex_bytes_esc_trunc lex_bytes_esc_bad lex_bytes_octal lex_bytes_esc_unterm lex_fconv_colon lex_fdebug emit_genexp_walrus emit_walrus_nested_val emit_psa_env_cap emit_fstr_floatvar emit_fstr_strvar emit_fstr_twobool emit_fstr_dyn; do
  rc=$(cat "$D/${f}.text.rc"); first=$(head -1 "$D/${f}.text.err"); code=$(grep -o '"code":"[^"]*"' "$D/${f}.json.err" | head -1)
  echo "$f rc=$rc $code :: $first"
done
