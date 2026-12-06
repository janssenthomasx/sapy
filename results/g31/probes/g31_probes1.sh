#!/bin/bash
# G-31 probe round 1: suspected fallback / stale-registry messages
PSA=/media/vdb/psa-g31-target/release/psa
export PSA_SLA=/media/vdb/plugin-87b451bc/zig-out/bin/sla
export PATH=/media/vdb/sa_all/sci/zig-out/bin:/media/vdb/carrier-triage/rig/tools/zig:$PATH
export SA_PLUGIN_DEV=1
D=/media/vdb/repro/g31/probes/r1
rm -rf /tmp/diag_g31; mkdir -p $D /tmp/diag_g31
cd /tmp/diag_g31
mk() { printf '%s' "$2" > "$1"; }
mk lex_radix.psa 'x = 0b102
'
mk lex_hugeint.psa 'x = 99999999999999999999999
'
mk lex_esc_str.psa 'x = "a\q"
'
mk lex_esc_bytes.psa 'x = b"a\q"
'
mk lex_unterm_bytes.psa 'x = b"abc
'
mk lex_bytes_nonascii.psa 'x = b"é"
'
mk lex_fconv_bad.psa 'x = f"{1!z}"
'
mk lex_fspec.psa 'x = f"{1:.2f}"
'
mk flt_print.psa 'print(3.5)
'
mk flt_str.psa 'x = str(3.5)
'
mk flt_fstr.psa 'x = f"{3.5}"
'
mk bool_if.psa 'if 1:
    print(1)
'
mk bool_while.psa 'while 1:
    pass
'
mk emit_bytes.psa 'x = bytes(65, "utf-8")
'
mk emit_walrus_while.psa 'x = 0
while (x := 1) == 1:
    break
'
mk emit_walrus_nested.psa 'while ((x := 1) == 1):
    break
'
mk emit_kwargs_computed.psa 'def f(a):
    return a
g = f
x = g(a=1)
'
mk emit_is_static.psa 'x = "a" is "b"
'
mk emit_nonlocal_mod.psa 'nonlocal x
'
mk emit_lambda_default.psa 'def f(x=lambda: 1):
    return x
'
mk emit_psa_env.psa 'def f(__psa_env):
    return 1
'
mk parse_walrus_target.psa 'x = (1 + 2 := 3)
'
for f in lex_radix lex_hugeint lex_esc_str lex_esc_bytes lex_unterm_bytes lex_bytes_nonascii lex_fconv_bad lex_fspec flt_print flt_str flt_fstr bool_if bool_while emit_bytes emit_walrus_while emit_walrus_nested emit_kwargs_computed emit_is_static emit_nonlocal_mod emit_lambda_default emit_psa_env parse_walrus_target; do
  for fmt in text json; do
    if [ "$fmt" = json ]; then F="--error-format=json"; else F=""; fi
    "$PSA" $F emit "$f.psa" > "$D/${f}.${fmt}.out" 2> "$D/${f}.${fmt}.err"; echo "$?" > "$D/${f}.${fmt}.rc"
  done
done
echo "=== SUMMARY (text form, first line + rc) ==="
for f in lex_radix lex_hugeint lex_esc_str lex_esc_bytes lex_unterm_bytes lex_bytes_nonascii lex_fconv_bad lex_fspec flt_print flt_str flt_fstr bool_if bool_while emit_bytes emit_walrus_while emit_walrus_nested emit_kwargs_computed emit_is_static emit_nonlocal_mod emit_lambda_default emit_psa_env parse_walrus_target; do
  rc=$(cat "$D/${f}.text.rc")
  first=$(head -1 "$D/${f}.text.err")
  echo "$f rc=$rc :: $first"
done
echo "=== JSON codes ==="
for f in lex_radix lex_hugeint lex_esc_str lex_esc_bytes lex_unterm_bytes lex_bytes_nonascii lex_fconv_bad lex_fspec flt_print flt_str flt_fstr bool_if bool_while emit_bytes emit_walrus_while emit_walrus_nested emit_kwargs_computed emit_is_static emit_nonlocal_mod emit_lambda_default emit_psa_env parse_walrus_target; do
  code=$(grep -o '"code":"[^"]*"' "$D/${f}.json.err" | head -1)
  echo "$f $code"
done
