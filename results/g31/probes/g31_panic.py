import re, collections
t=open("/media/vdb/psa-g31-survey/crates/psa-cli/src/panic_codes.rs").read()
codes=re.findall(r"code: (\d+)", t)
print("total code: NNN:", len(codes))
print("unique:", len(set(codes)))
print("dups:", [c for c,n in collections.Counter(codes).items() if n>1])
print("min/max:", min(codes), max(codes))
# check each PanicInfo for fix/category/reserved
import sys
sys.path.insert(0, "/tmp")
from g31_static_lib import extract_structs
infos = extract_structs(t, "PanicInfo")
print("PanicInfo structs:", len(infos))
nofix, nocat, nosum = [], [], []
for i in infos:
    m = re.search(r"code:\s*(\d+)", i)
    if not m:
        print("STRUCT WITHOUT CODE:", i[:120].replace("\n"," ")); continue
    code = m.group(1)
    if 'reserved: true' in i: continue
    if 'fix: None' in i: nofix.append(code)
    if 'category:' not in i: nocat.append(code)
    if 'summary:' not in i: nosum.append(code)
print("active no-fix:", len(nofix), nofix)
print("active no-category:", nocat)
print("active no-summary:", nosum)
