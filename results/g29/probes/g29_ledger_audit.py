import re, pathlib
base = pathlib.Path('/media/vdb/psa-g29-survey/crates/psa-cli/src')
# --- diag_registry.rs: P/L/E entries: code, pattern, note, hint ---
reg = (base / 'diag_registry.rs').read_text()
entries = re.findall(r'RegistryEntry\s*\{\s*kind:\s*Kind::(\w+),\s*pattern:\s*"((?:[^"\\]|\\.)*)",\s*code:\s*"([^"]+)",\s*rule:\s*"([^"]+)",\s*note:\s*(Some\("(?:[^"\\]|\\.)*"\)|None),\s*hint:\s*(Some\("(?:[^"\\]|\\.)*"\)|None)', reg)
print('registry entries:', len(entries))
from collections import Counter
print('by kind:', Counter(e[0] for e in entries))
no_note = [e[2] for e in entries if e[4] == 'None']
no_hint = [e[2] for e in entries if e[5] == 'None']
print('no-note:', len(no_note), no_note[:20])
print('no-hint:', len(no_hint), no_hint[:20])
# P064 entry
for e in entries:
    if e[2] == 'PSA-P064':
        print('P064:', e)
# --- diag.rs HOST_RULES: H codes ---
diag = (base / 'diag.rs').read_text()
rules = re.findall(r'\(\s*"([A-Z]+-\d+)"\s*,\s*"([^"]+)"\s*,\s*"((?:[^"\\]|\\.)*)"\s*,\s*(Some\("(?:[^"\\]|\\.)*"\)|None)\s*\)', diag)
print('host rules (code, rule, summary, hint?):', len(rules))
from collections import defaultdict
bycode = defaultdict(list)
for code, rule, summary, hint in rules:
    bycode[code].append((rule, hint != 'None'))
for code in sorted(bycode):
    nh = [r for r, h in bycode[code] if not h]
    print(code, 'rules', len(bycode[code]), 'no-hint:', nh)
# H014 rules specifically
for code, rule, summary, hint in rules:
    if code in ('PSA-H014', 'PSA-H012', 'PSA-H013'):
        print(code, rule, 'hint?', hint != 'None')
