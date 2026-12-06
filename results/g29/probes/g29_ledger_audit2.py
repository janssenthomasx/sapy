import re, pathlib
from collections import defaultdict
base = pathlib.Path('/media/vdb/psa-g29-survey/crates/psa-cli')
diag = (base / 'src/diag.rs').read_text()
rules = re.findall(r'\(\s*"(PSA-H\d+)",\s*"([^"]+)",\s*"((?:[^"\\]|\\.)*)",\s*"((?:[^"\\]|\\.)*)"\s*\)', diag)
print('host rules total:', len(rules))
bycode = defaultdict(list)
for code, rule, summary, hint in rules:
    bycode[code].append((rule, summary, hint))
for code in sorted(bycode):
    print(code, 'rules:', len(bycode[code]), [r for r, s, h in bycode[code]])
    for rule, summary, hint in bycode[code]:
        if not summary or not hint:
            print('  MISSING summary/hint:', rule)
# H002 invalid-utf8 etc all present?
print('H002 rules:', [r for r, s, h in bycode.get('PSA-H002', [])])
print('H012 rules:', [r for r, s, h in bycode.get('PSA-H012', [])])
print('H013 rules:', [r for r, s, h in bycode.get('PSA-H013', [])])
print('H014 rules:', [r for r, s, h in bycode.get('PSA-H014', [])])
# --- neg coverage ---
td = base / 'tests-diag'
cases = (td / 'cases.txt').read_text().splitlines()
negs = sorted(p.stem for p in (td / 'cases').glob('neg_*.psa'))
print('neg files:', len(negs))
negrows = [l for l in cases if l.startswith('neg ')]
print('cases.txt neg rows:', len(negrows))
# which negs lack a cases.txt row?
row_names = set(l.split()[1] for l in negrows if len(l.split()) > 1)
missing = [n for n in negs if n not in row_names]
print('neg files without cases.txt row:', missing)
# run_tests.sh: how are neg rows tested (text+json)?
rt = (td / 'run_tests.sh').read_text()
print('run_tests.sh lines:', len(rt.splitlines()))
for probe in ['check_json_diag', 'check_text_diag', 'PSA_ERROR_FORMAT=json', 'cases.txt']:
    print(probe, 'occurrences:', rt.count(probe))
# G-24..G-28 specific checks
for probe in ['check_map_sites', 'check_depth_shape', 'check_broken_pipe', 'check_write_full', 'explain PSA-P064', 'explain PSA-H014', 'current-dir-unknown']:
    print(probe, ':', rt.count(probe))
