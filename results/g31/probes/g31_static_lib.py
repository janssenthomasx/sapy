def extract_structs(text, name):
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
