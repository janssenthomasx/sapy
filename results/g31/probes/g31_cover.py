import re, collections, subprocess, json, os
SRC="/media/vdb/psa-g31-survey/crates/psa-cli/src"
reg = open(f"{SRC}/diag_registry.rs").read()
codes = sorted(set(re.findall(r'code:\s*"(PSA-[A-Z]\d+)"', reg)))
print("distinct registry codes:", len(codes))
fams = collections.Counter(c[4] for c in codes)
print("by family letter:", dict(fams))
# codes covered by tests-diag cases.txt (neg lines) + run_tests.sh + audit negs
covered = set()
cases = open("tests-diag/cases.txt").read()
for m in re.finditer(r'neg\s+\S+\s+(PSA-[A-Z]\d+)', cases):
    covered.add(m.group(1))
rt = open("tests-diag/run_tests.sh").read()
for m in re.finditer(r'(PSA-[A-Z]\d+)', rt):
    covered.add(m.group(1))
# audit negs
for f in sorted(os.listdir("tests-diag/cases")):
    if f.startswith("neg_") and f.endswith(".psa"):
        pass
print("covered by cases.txt/run_tests.sh:", len(covered & set(codes)))
missing = [c for c in codes if c not in covered]
print("NOT in cases.txt/run_tests.sh:", len(missing))
print("missing by prefix:", collections.Counter(c[:7] for c in missing))
print("missing sample:", missing[:60])
# unit tests referencing codes in src
src_codes = set()
for fn in ["diag.rs","parser.rs","emit.rs","lexer.rs","srcmap.rs","main.rs","hostdiag.rs"]:
    t = open(f"{SRC}/{fn}").read()
    for m in re.finditer(r'(PSA-[A-Z]\d+)', t):
        src_codes.add(m.group(1))
print("codes mentioned in src (incl registry refs):", len(src_codes & set(codes)))
# SPECIAL / retired
print("retired in registry (note mentions retired?):")
for m in re.finditer(r'RegistryEntry \{[^}]*?code:\s*"(PSA-[A-Z]\d+)"[^}]*?note:\s*Some\("([^"]{0,80})', reg):
    pass
