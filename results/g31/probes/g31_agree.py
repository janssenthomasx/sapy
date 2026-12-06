import re, collections, sys
sys.path.insert(0, "/tmp")
from g31_static_lib import extract_structs
SRC="/media/vdb/psa-g31-survey/crates/psa-cli/src"

def segments(pat):
    out=[]; rest=pat
    while True:
        i=rest.find('{')
        if i<0: out.append(rest); break
        j=rest[i:].find('}')
        if j<0: out.append(rest); break
        out.append(rest[:i]); rest=rest[i+j+1:]
    return out

def match_template(pattern, msg):
    segs=segments(pattern)
    if len(segs)==1: return segs[0]==msg
    pos=0
    for idx,seg in enumerate(segs):
        if not seg:
            continue
        if idx==0:
            if not msg.startswith(seg): return False
            pos=len(seg); continue
        if idx==len(segs)-1 and not pattern.endswith('}'):
            if not msg.endswith(seg): return False
            end=len(msg)-len(seg)
            if end<pos: return False
            pos=len(msg); continue
        off=msg[pos:].find(seg)
        if off<0: return False
        pos+=off+len(seg)
    if pos!=len(msg) and not pattern.endswith('}'): return False
    return True

def ph_count(s):
    return len(re.findall(r'\{[^}]*\}', s))

reg=open(f"{SRC}/diag_registry.rs").read()
entries=extract_structs(reg,"RegistryEntry")
patterns=[]  # (kind, code, pattern, clean)
for e in entries:
    kind=re.search(r'kind:\s*Kind::(\w+)',e).group(1)
    code=re.search(r'code:\s*"([^"]+)"',e).group(1)
    pat=re.search(r'pattern:\s*"((?:[^"\\]|\\.)*)"',e).group(1)
    m=re.search(r'clean:\s*Some\("((?:[^"\\]|\\.)*)"\)',e)
    clean=m.group(1) if m else None
    patterns.append((kind,code,pat,clean))
print("registry patterns:",len(patterns))
# clean placeholder count check
bad_clean=[]
for kind,code,pat,clean in patterns:
    if clean is not None and ph_count(pat)!=ph_count(clean):
        bad_clean.append((code,ph_count(pat),ph_count(clean)))
print("clean ph-count mismatches:",len(bad_clean),bad_clean)

# extract call-site message templates
CALLS = {
  "emit.rs": [("eerr", "Emit"), ("eerr_ctx", "Emit"), ("eerr_at", "Emit")],
  "parser.rs": [("perr", "Parse"), ("perr_at", "Parse")],
  "lexer.rs": [("err", "Lex"), ("err_at", "Lex")],
}
# find calls: name( ... ) with balanced parens, take first string literal or format! literal inside
def find_calls(text, fname):
    out=[]
    for name,kind in CALLS.get(fname,[]):
        i=0
        while True:
            j=text.find(name+"(",i)
            if j<0: break
            # skip definitions: "fn name("
            before=text[max(0,j-3):j]
            if before.endswith("fn "):
                i=j+1; continue
            # balanced paren scan
            k=j+len(name); depth=0; in_str=False; esc=False; start=k
            while k<len(text):
                c=text[k]
                if in_str:
                    if esc: esc=False
                    elif c=='\\': esc=True
                    elif c=='"': in_str=False
                else:
                    if c=='"': in_str=True
                    elif c=='(': depth+=1
                    elif c==')':
                        depth-=1
                        if depth==0: break
                k+=1
            call=text[j:k+1]
            out.append((name,kind,call))
            i=k+1
    return out

def msg_literal(call):
    # prefer format!("...") literal; else a plain "..." literal as msg arg
    m=re.search(r'format!\s*"((?:[^"\\]|\\.)*)"',call)
    if m: return ("format", m.group(1))
    # plain string literal args (skip the function name itself)
    lits=re.findall(r'"((?:[^"\\]|\\.)*)"',call)
    if lits: return ("lit", lits[0])
    return (None,None)

skeletons=collections.defaultdict(list)  # kind -> list of (skel, where)
unresolvable=collections.Counter()
for fname in ["emit.rs","parser.rs","lexer.rs"]:
    text=open(f"{SRC}/{fname}").read()
    for name,kind,call in find_calls(text,fname):
        typ,lit=msg_literal(call)
        if lit is None:
            unresolvable[(fname,name)]+=1
            continue
        skel="X".join(segments(lit)) if typ=="format" else lit
        # for format templates, replace each placeholder with X
        if typ=="format":
            skel=re.sub(r'\{[^}]*\}','X',lit)
        skeletons[kind].append((skel,f"{fname}:{name}"))
for k,v in skeletons.items():
    print(f"call-site skeletons kind={k}: {len(v)} (unique {len(set(s for s,_ in v))})")
print("unresolvable msg args:",dict(unresolvable))

# 1. registry pattern with NO matching call-site skeleton (dead/stale entry?)
dead=[]
for kind,code,pat,clean in patterns:
    ok=False
    for skel,where in skeletons.get(kind,[]):
        if match_template(pat, skel):
            ok=True; break
    if not ok:
        dead.append((kind,code,pat[:100]))
print("registry patterns with NO call-site match:",len(dead))
for d in dead: print("  DEAD?",d)
# 2. call-site skeleton with NO matching registry pattern (would fall back)
nofb=[]
for kind,skels in skeletons.items():
    for skel,where in skels:
        ok=any(match_template(pat,skel) for k,code,pat,clean in patterns if k==kind)
        if not ok:
            nofb.append((kind,skel[:120],where))
print("call-site skeletons with NO registry match:",len(nofb))
for n in nofb[:40]: print("  NOFB?",n)
