#!/bin/bash
PSA=/media/vdb/psa-g31-target/release/psa
export PSA_SLA=/media/vdb/plugin-87b451bc/zig-out/bin/sla
export PATH=/media/vdb/sa_all/sci/zig-out/bin:/media/vdb/carrier-triage/rig/tools/zig:$PATH
export SA_PLUGIN_DEV=1
D=/media/vdb/repro/g31/probes/r7
mkdir -p $D; cd /tmp/diag_g31b
printf 'X = 1\n' > mod_f.psa
printf 'X = 2\n' > mod_g.psa
printf 'from mod_f import X\nfrom mod_g import X\n' > main_h009c.psa
run() { local name="$1"; shift; "$@" > "$D/${name}.out" 2> "$D/${name}.err"; echo "$?" > "$D/${name}.rc"; }
run h9_fixture_c $PSA check main_h009c.psa
run h3_outmissing_bexe env PSA_SLA=/tmp/diag_g31b/fake_sla_ok.sh $PSA build-exe ok.psa -o /tmp/diag_g31b/be_fake
run h3_outmissing_bexe_j env PSA_SLA=/tmp/diag_g31b/fake_sla_ok.sh $PSA --error-format=json build-exe ok.psa -o /tmp/diag_g31b/be_fake
for f in h9_fixture_c h3_outmissing_bexe h3_outmissing_bexe_j; do rc=$(cat "$D/${f}.rc"); first=$(head -1 "$D/${f}.err" | cut -c1-160); echo "$f rc=$rc :: $first"; done
echo "=== h3_outmissing_bexe_j stderr ==="; cat "$D/h3_outmissing_bexe_j.err"
# PANIC explain sweep: all 122 codes, text + JSON
python3 - <<'PYEOF'
import re, subprocess, json, os
codes = sorted(set(int(c) for c in re.findall(r"code: (\d+)", open("/media/vdb/psa-g31-survey/crates/psa-cli/src/panic_codes.rs").read()))))
psa = "/media/vdb/psa-g31-target/release/psa"
bad = []
for n in codes:
    for fmt, args in (("text", ["explain", str(n)]), ("json", ["--error-format=json", "explain", str(n)])):
        p = subprocess.run([psa]+args, capture_output=True, text=True)
        ok = p.returncode == 0
        if fmt == "json" and ok:
            try:
                obj = json.loads(p.stdout.strip())
                if "hint" not in obj and "reserved" not in p.stdout:
                    bad.append((n, fmt, "json-no-hint-active?"))
            except Exception as e:
                bad.append((n, fmt, f"json-parse-fail {e}"))
        if not ok:
            bad.append((n, fmt, f"rc={p.returncode} {p.stderr[:100]}"))
print("panic codes swept:", len(codes))
print("problems:", len(bad))
for b in bad: print(" ", b)
# reserved vs active hint check
res = set()
for m in re.finditer(r"PanicInfo \{ code: (\d+), rule: \"([^\"]+)\", category: \"([^\"]+)\", cp_surface: (None|Some\(\"[^\"]+\"\))(.*?)reserved: (true|false) \}", open("/media/vdb/psa-g31-survey/crates/psa-cli/src/panic_codes.rs").read(), re.S):
    if m.group(6) == "true": res.add(int(m.group(1)))
print("reserved:", sorted(res))
PYEOF
