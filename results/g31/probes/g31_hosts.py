import re
for fname in ["main.rs","emit.rs","lexer.rs","parser.rs","srcmap.rs","diag.rs","hostdiag.rs"]:
    txt = open(fname).read().splitlines()
    print("=====", fname)
    for i, line in enumerate(txt):
        if "Diagnostic::host(" in line:
            # gather following lines until closing of the call (approx 8 lines)
            ctx = " ".join(l.strip() for l in txt[i:i+8])
            m = re.search(r'Diagnostic::host\(\s*"?([^",)]*)"?\s*,\s*"?([^",)]*)?', ctx)
            print(f"  {fname}:{i+1}: code={m.group(1) if m else '?'} rule={m.group(2) if m else '?'} :: {ctx[:180]}")
        if re.search(r'Diagnostic::(lex|parse|emit|lex_at|parse_col|emit_at|use_after_move|use_after_del)\(', line):
            print(f"  {fname}:{i+1}: {line.strip()[:160]}")
