import re, subprocess, json
src = open("/media/vdb/psa-g31-survey/crates/psa-cli/src/panic_codes.rs").read()
codes = sorted(set(int(c) for c in re.findall(r"code: (\d+)", src)))
res = set(int(m.group(1)) for m in re.finditer(r"PanicInfo \{ code: (\d+),[^\}]*?reserved: true", src, re.S))
psa = "/media/vdb/psa-g31-target/release/psa"
bad = []
nohint_active = []
for n in codes:
    for fmt, args in (("text", ["explain", str(n)]), ("json", ["--error-format=json", "explain", str(n)])):
        p = subprocess.run([psa]+args, capture_output=True, text=True)
        if p.returncode != 0:
            bad.append((n, fmt, "rc=%d %s" % (p.returncode, p.stderr[:100])))
            continue
        if fmt == "json":
            try:
                obj = json.loads(p.stdout.strip())
            except Exception as e:
                bad.append((n, fmt, "json-parse-fail %s" % e))
                continue
            if n not in res and "hint" not in obj:
                nohint_active.append(n)
        if fmt == "text" and n not in res and "hint:" not in p.stdout:
            nohint_active.append((n, "text"))
print("panic codes swept:", len(codes), "reserved:", len(res))
print("problems:", len(bad))
for b in bad: print(" ", b)
print("active codes lacking hint in explain:", sorted(set(str(x) for x in nohint_active)))
