import re, collections
SRC="/media/vdb/psa-g31-survey/crates/psa-cli/src"
def read(n):
    with open(f"{SRC}/{n}") as f: return f.read()

def extract_structs(text, name):
    """Extract top-level struct literal bodies for `name { ... }` respecting strings."""
    out = []
    i = 0
    while True:
        j = text.find(name + " {", i)
        if j < 0: break
        k = j + len(name) + 1
        depth = 0; in_str = False; esc = False; start = k
        while k < len(text):
            c = text[k]
            if in_str:
                if esc: esc = False
                elif c == '\\': esc = True
                elif c == '"': in_str = False
            else:
                if c == '"': in_str = True
                elif c == '{': depth += 1
                elif c == '}':
                    depth -= 1
                    if depth == 0:
                        out.append(text[start+1:k]); break
            k += 1
        i = k + 1
    return out

reg = read("diag_registry.rs")
entries = extract_structs(reg, "RegistryEntry")
print("REGISTRY entries:", len(entries))
kinds = collections.Counter(); no_hint, no_note, internal, codes = [], [], [], []
for e in entries:
    kinds[re.search(r'kind:\s*Kind::(\w+)', e).group(1)] += 1
    code = re.search(r'code:\s*"([^"]+)"', e).group(1)
    codes.append(code)
    if 'hint: None' in e: no_hint.append(code)
    if 'note: None' in e: no_note.append(code)
    if 'internal: true' in e: internal.append(code)
print("kinds:", dict(kinds))
print("no-hint:", len(no_hint), no_hint)
print("no-note:", len(no_note))
print("internal:", len(internal), internal)
print("dup codes:", [c for c,n in collections.Counter(codes).items() if n>1])
print("code families:", collections.Counter(c.split('-')[1][0] for c in codes))

diag = read("diag.rs")
hr = extract_structs(diag, "HostRule")
print("HOST_RULES entries:", len(hr))
for h in hr:
    code = re.search(r'code:\s*"([^"]+)"', h)
    rule = re.search(r'rule:\s*"([^"]+)"', h)
    summ = re.search(r'summary:\s*"([^"]*)"', h)
    fix = re.search(r'fix:\s*(Some\("[^"]*"\)|None)', h)
    print(" ", code.group(1) if code else "?", "|", rule.group(1) if rule else "?",
          "| summary_len=", len(summ.group(1)) if summ else -1,
          "| fix=", "Some" if fix and fix.group(1).startswith("Some") else "None")

pc = read("panic_codes.rs")
infos = extract_structs(pc, "PanicInfo")
print("PANIC_CODES entries:", len(infos))
res = [i for i in infos if 'reserved: true' in i]
print("reserved:", len(res), [re.search(r'code:\s*(\d+)', i).group(1) for i in res])
nofix = []
for i in infos:
    code = re.search(r'code:\s*(\d+)', i).group(1)
    if 'reserved: true' in i: continue
    if 'fix: None' in i: nofix.append(code)
    if 'category:' not in i: print("NO CATEGORY FIELD", code)
print("active no-fix:", len(nofix), nofix)
cats = collections.Counter(re.search(r'category:\s*"([^"]+)"', i).group(1) for i in infos)
print("categories:", dict(cats))
dup = [c for c,n in collections.Counter(re.search(r'code:\s*(\d+)', i).group(1) for i in infos).items() if n>1]
print("dup panic codes:", dup)

for fname in ["main.rs","diag.rs","emit.rs","lexer.rs","parser.rs","srcmap.rs","hostdiag.rs","ast.rs","minijson.rs"]:
    try: txt = read(fname)
    except FileNotFoundError: continue
    for i, line in enumerate(txt.splitlines(), 1):
        if 'eprintln!' in line or 'println!' in line:
            print(f"EPRINT {fname}:{i}: {line.strip()[:160]}")
