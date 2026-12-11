# Known gaps found by the batch-1 diagnostics suite

## lambda capture has no psa-level diagnostic (registry PSA-E5002 unreachable here)

`cases/neg_lambda_capture.psa` (kept as the repro; deliberately NOT
in cases.txt):

```python
x = 5
f = lambda y: x + y
print(f(1))
```

- `psa emit` accepts it (rc=0) — the frontend produces no
  diagnostic, although the registry carries PSA-E5002
  `lambda-capture` and `examples/reject_d3_lambda_capture.psa`
  lists the shape as a loud refusal.
- `psa check` refuses it only downstream: the generated SLA fails
  to parse in the host pipeline (`error.SyntaxError` at the
  generated file), relayed as PSA-H003 with mapping `unmapped`.
  No PSA-E code, no site in the user's source.

So the refusal exists but is invisible to the structured
diagnostics: an agent consuming `--error-format=json` learns
nothing actionable.

Resolution (2026-11-30): PSA-E5002 is retired in place -- the
code stays in the registry for the record and is never reused.
The batch-2 fix once suggested here (raise PSA-E5002 at emit
time for a lambda capturing a local) is withdrawn: the D8
closure conversion made lambda captures legal (positive case
cases/ok_lambda_capture.psa), so an emit-time refusal would
contradict the language. The registry entry's note and hint
now state the retirement. This case stays excluded from the
emit-level contrast suite because the shape is accepted at
emit, not refused.

Resolution (2026-12-05): the check-time refusal described above
no longer occurs. Re-verified 2026-12-05 (head e4a68bd):
`psa check` and `psa build-exe` both accept
cases/neg_lambda_capture.psa (rc=0) and the built binary runs
and prints 6 -- the D8 closure conversion made the capturing
lambda legal end to end, so there is no host-pipeline refusal
left to relay as PSA-H003/unmapped. The case stays excluded
from the emit-level contrast suite because the shape is
accepted, not refused; the positive twin is
cases/ok_lambda_capture.psa (a non-capturing lambda).

Re-verified 2026-12-06 (G-44, muse 37031; new binary sha 45ccbca7 and fail-before binary sha 991b5121): `psa check` rc=0, `psa emit` rc=0 (identical .sla, `__psa_cell_get` present), `psa build-exe` rc=0, run rc=0 prints 6, on both binaries. The file is void as a negative: it tests an accepted shape, not a refusal. It stays in the repo as the repro; whether to delete it is muse's call. Note: the capturing shape has no positive suite case either -- its twin ok_lambda_capture.psa (a non-capturing lambda) is not wired into cases.txt.

Enrolled 2026-12-06 (G-45, muse 37138): the capturing shape now has
its positive suite case. ok_lambda_capture.psa content changed from
the non-capturing `f = lambda y: y + 1` to the capturing `x = 5;
f = lambda y: x + y; print(f(1))` (the void neg file's shape), and
the file is enrolled via an explicit `check_one_clean` call in
run_tests.sh (G-45 block after the e1028 rebind shapes), not via
cases.txt -- the cases.txt loop derives neg+ok from one stem and
neg_lambda_capture.psa is void, so a cases.txt line would fail the
negative check. The explicit-call precedent is the e1028 rebind
shapes (run_tests.sh) and the G-34 E1027 module case, which likewise
cannot live in cases.txt. The file's other run_tests.sh uses
(--no-cache emit probes, diag_g21/diag_g22 fixtures) only need it
to emit cleanly, which the capturing shape does (G-44 probe:
check/emit/build/run all green, run prints 6).

## The same class covers 5 of the 13 repo `reject_*` examples

`audit_registry.py` over `examples/reject_*.psa` +
`crates/psa-cli/reject_list.psa` (2026-11-28, head f27db88 +
batch-1): 8 are refused at emit with real codes (P054, E3010,
E3017, E2053, E3016, E2032, E5069, E1001) and none lands on a
fallback code — but 5 are ACCEPTED by `psa emit` (rc=0, no
diagnostic): reject_d3_lambda_capture, reject_dyn_multiprint,
reject_fstr_spec, reject_fstr_value, reject_list. Their refusal
happens (if at all) in the host pipeline, without a PSA code.
Batch 2 should audit each of the five: either the frontend grows
the check (as for E5002 above) or the example's "reject" status
needs re-judging at the level that actually refuses it.

P22 reclassifies the historical `reject_chain_call.psa` as supported:
its computed middle and both neighbors are statically known ints.
P054 still refuses computed middles in identity/membership chains.

## Design-doc wording tension: JSON `sites` for position-less diagnostics

ERROR-FORMAT-DESIGN.md §4.2 marks `sites` as required with "at
least the main site", while its own §4.3 runtime example shows
`"sites":[]`, and host diagnostics such as PSA-H002 (input file
not found) have no source position and render with empty sites.
The suite follows §4.3 (empty sites allowed for host/runtime
renderings). The design doc should be reconciled in a later batch.

Resolved 2026-12-05 (muse 32974): ERROR-FORMAT-DESIGN.md is back
in the tree and §4 now states the reconciled rule -- `sites` is
always present, holds the main site when the diagnostic has a
source position, and is empty for position-less diagnostics
(host, usage, runtime renderings).

## Batch-2 audit resolutions (2026-12-01, branch diag-block2)

The batch-2 audit re-judged every remaining emit-accepted
reject_* name. All of them are stale names for shapes that are
implemented now; the refusal the name promises no longer exists
at any level. They are pinned as clean emits in
corpus_cases.txt so a future refusal regression is visible.

- reject_d3_lambda_capture: legal since the D8 closure
  conversion (resolved above, 2026-11-30; PSA-E5002 retired).
- reject_dyn_multiprint: print(a, 1) with a dynamic a emits a
  full multi-argument print (dyn value, separator, second
  argument, newline) -- implemented.
- reject_fstr_spec: f"{3:.2f}" emits a __psa_format_value call
  carrying the ".2f" spec -- format specs are implemented.
- reject_fstr_value: f"n={1}" emits the interpolation via
  __psa_str_from_i64 -- implemented.
- crates/psa-cli/reject_list.psa (xs = [1, 2, 3]; print(xs[0])):
  a v0.1-era negative ("no subscripts/lists"); lists and
  subscripts are long supported, emit is clean. Same
  re-judging; the file is kept as the historical repro.

examples/overflow1.psa was likewise re-judged: the design
census listed it as a 77080 runtime negative, but the R1964
B_panic ruling made dynamic overflow promote to bigint, so the
file is a positive dyn case now. The 77080 negative class is
the static path (checked __psa_iadd/__psa_isub/__psa_imul/
__psa_ipow helpers), pinned by cases/rt_static_overflow.psa
in runtime_cases.txt.

- psa-std/e2e/t_argparse_bad.psa: the name promises a runtime
  failure, but the program never calls parse_args, so it runs
  clean (prints "unreachable", rc=0 -- exactly CPython). Its
  batch-2 pin is emit-level only (the spliced argparse code
  carries the panic(77161) parse-error path). The live 77161
  runtime negative is cases/rt_argparse_noargs.psa (required
  argument missing at parse_args: usage to stderr, then
  PANIC: code=77161, verified end-to-end in batch 2).

## PSA-E5087 is retired: closure-value signature conflict is unreachable

`closure_val_code` (emit.rs) rejects a closure value whose function
was already emitted with a non-all-dynamic signature, but no user
source can produce that state: a capturing nested def is always
emitted with all-dynamic parameters (the closure machinery pins the
signature before any call is emitted), direct calls with typed
arguments adapt to an all-dynamic signature
(`sig_param_compatible`: a dynamic parameter accepts any scalar
argument). P39 only admits primitive annotation spellings for
standalone first-order programs; a capturing nested def or escaping
function value is still outside that profile and no annotation pins
a type. A module-level function in the same
situation is rejected earlier by PSA-E5004 (`fn_val_code`).
Probes (2026-12-05, head e4a68bd): call-then-value at module level
lands on PSA-E5004; the same shape inside a nested function also
lands on PSA-E5004; a capturing nested def called with a typed
argument and then used as a value emits cleanly (rc=0). The
registry entry is retired in place (note + hint state the
retirement, following the PSA-E5002 precedent); the code is kept
for the record and never reused, so it gets no negative case.

## PSA-E5091 is registered but unreachable: f-string field of a dynamically-built string

The `Ty::Str` arm of `emit_formatted_field` (emit.rs) rejects a
formatted f-string field whose value has static type `Str`, but no
user source can produce that value: `emit_expr` returns `Ty::Str`
only for a string literal (`Expr::Str`), and a literal takes the
`emit_str_temp` path before this arm is reached. Every other way of
getting a string into a formatted field -- assignment, return value,
conditional, slice, call result, method result, loop variable,
unpacking, nested f-string -- yields `Ty::Dyn` (or is rejected
earlier by an already-registered code). Probes (2026-12-05, head
c82fcfc): 19 shapes, 15 emit cleanly (rc=0) and 4 land on
`PSA-E4060` (string concatenation, 2) or `PSA-E5047` (plain field
of a dynamic value, 2); none reaches the `Ty::Str` arm. The
sibling `_` arm (`PSA-E5090`) does fire for typed values in
formatted fields (a list variable lands on it, pinned by
`neg_fstring_list_formatted`). The registry entry is registered
in place (pattern + hint + clean) so the message never falls to
`PSA-E9000`, but the code gets no `.psa` negative case -- there is
no source that triggers it. The mapping itself is pinned by a unit
test (`diag::tests::str_arm_message_classifies_e5091`).

## PSA-E1028 is retired: re-binding a name in one scope is legal

The only emission point of PSA-E1028 is `declare()` (emit.rs:642),
which rejects a second declaration of a name in the same scope,
but no user source reaches it: ordinary assignments never go
through `declare()` -- its call sites declare compiler-generated
temporaries whose names carry a fresh `ctx.tmp` counter
(`__psa_msubj_N`, `__psa_mdone_N`, `__psa_mel_N`, `__psa_mor_N`,
`__psa_mok_N`, `__psa_str_N`, `__psa_bytes_N`, `__psa_stg_N`), so
they can never repeat within one compilation, and the remaining
call sites declare comprehension loop variables in their own
scope. Probes (2026-12-05, head 5396107, G-18/G-19): module-level,
function-local and list re-binding all emit cleanly (rc=0); two
for loops sharing a variable, a loop variable re-assigned after
the loop, an assignment before a loop or a comprehension over the
same name, and two/nested comprehensions sharing a variable also
emit cleanly (rc=0); the control shape (a type change on
re-binding, `x = 1` then `x = "s"`) is still rejected, by
PSA-E2032. The registry entry is retired in place (note + hint
state the retirement, following the PSA-E5087 precedent); the code
is kept for the record and never reused, so it gets no negative
case. The retirement is pinned by an explain row
(explain_cases.txt) and the three re-binding shapes are pinned as
clean emits (`ok_e1028_rebind*.psa`).

## Expression-nesting limit does not cover statement or match-pattern nesting (G-26)

The PSA-P064 limit (256 levels, muse 35038 (1)) bounds expression
nesting: parser recursion and loop-built expression depth, the
map JSON parser, and nested f-string fields. Two recursion
shapes were not in the G-26 survey and are not covered:

- statement nesting (`if`/`for`/`while` blocks, `try` bodies):
  the statement parser recurses per block level, so a program
  with very deeply nested blocks could still overflow the
  stack. No user-input threshold was measured; the shape is
  implausible in real code (indentation alone makes it
  unreadable long before the stack gives out).
- match-pattern nesting: patterns recurse in the pattern
  parser, which has no depth counter.

Both are recorded here as known gaps for a future cluster, not
as defects: there is no reachable-trigger evidence and no
ruling. If either is ever probed, the same 256-limit shape
(a shared counter, a clean diagnostic, rc=1) applies.

Resolution (G-27, muse 35268): both shapes were probed and
both abort on the baseline (statement nesting at ~850-1700
levels depending on the construct, match patterns at
~3000-3500), so the gap is closed, not merely recorded: the
shared P064 counter now covers indented blocks (parse_block)
and pattern groups (parse_pattern_atom), same limit 256,
same diagnostic, rc=1. Class-in-class nesting stays out of
scope: it is rejected early with PSA-P006 at depth 2 and
never aborts.

## PSA-L032 is registered but unreachable: f-string debug-field tail

The lexer arm at lexer.rs:1261 reports `expected '!', ':' or '}' after '=' in f-string debug field`, but no user source can reach it: `scan_fstring_body` (lexer.rs:968) only records a debug `=` when the next non-space byte is `}`, `!` or `:`, and the field slice handed to the splitter excludes the closing brace, so the tail can only be empty or start with `!` or `:`. The registry entry is registered in place (pattern + hint) so the message never falls to `PSA-L900`, but the code gets no `.psa` negative case -- there is no source that triggers it. The mapping itself is pinned by a unit test (`diag::tests::fstring_debug_field_tail_classifies_l032`).

## PSA-L005 is registered but unreachable: bad float literal

The number scanner at lexer.rs:354-385 sets `is_float` only when the
accumulated text is digits plus an optional ".digits" fraction and an
optional valid exponent (`[eE][+-]?digits`); every such string parses
as f64 in Rust (overflow saturates to infinity, never an error), so
the `text.parse::<f64>()` at lexer.rs:384 cannot fail on
scanner-produced text. Nine float candidates were probed (2026-12-06,
G-33 worktree, G-32 binary sha 917d559a) -- 1.2e999, 1.2E-999, a
30-digit float, 1__2.3, 1.2e+5, 1.5e99999999999999999999, 1.e5,
1.2e+ 5, 0.5e -- all accepted (rc=0) or rejected with a different
code (P001/E5048). The registry entry stays in place (pattern +
hint) so the message never falls to `PSA-L900`, but the code gets
no `.psa` negative case -- there is no source that triggers it.

## Diagnostic::emit(0, ...) is unreachable from user input (G-31-05)

The `Diagnostic::emit(0, ...)` fallbacks -- `eerr_at`'s `None` arm (emit.rs:732) and the two `assert_full_coverage` errors (srcmap.rs:837/849) -- never fire for user input:

- `eerr_at` has 52 call sites: 46 pass a literal `Some(anchor)` and 6 pass a finder (`declared_anchor` x5, `match_capture_anchor` x1). The finders are only called after the declaration or capture was confirmed to exist, and they walk the same statement shapes the confirming pass walked, so they always return `Some`; a parsed statement's anchor is never synthetic. Probes (2026-12-06, G-32 worktree, new binary sha 917d559a): one shape per finder call site -- both-global-nonlocal (E5077, site 3:5), param-global (E5078, 2:5), param-nonlocal (E5079, 2:5), module-level nonlocal (E5097, 1:1), nonlocal without binding (E5080, 3:9), match-capture cell (E5083, 5:5) -- all rejected with real sites, none with line 0.
- `assert_full_coverage` is only called from emit.rs:1494, on a map psa itself just wrote; the segment table covers every generated line by construction. A doctored map (a segment pushed to generated line 99999; an empty segment list) run through `psa map-loc` never reaches it: map-loc reports `approximate` / `unmapped` on stdout, with no diagnostic at all.
- A line-0 sweep over every tests-diag case file (121 files, new binary, JSON emit) found no site with line 0 and no non-JSON stderr.

So the `line: 0` fallback stays as a defensive arm, untriggered; the code is unchanged and no negative case is added for it.

## PSA-E1008 is registered but unreachable: undefined function value

`fn_val_code` (emit.rs:4539) reports E1008 only when the function key
is absent from `em.defs`, but both of its call sites pass keys that
are present by construction. The `Expr::Name` arm (emit.rs:10946) is
guarded by `defs.contains_key(n)` (emit.rs:10945) and never reaches
the lookup; the `Expr::FnVal` arm (emit.rs:10963) takes its key from a
closure-conversion `ChildResult`, and `desugar_program` (emit.rs:778,
before the `defs.insert` loop at emit.rs:869) appends every converted
nested def / lambda (`new_funcs`, emit.rs:2098-2099) to `prog.funcs`,
so every such key is in `defs` at emission. Probes (2026-12-06, G-34
worktree, G-33 binary sha 1854e7af): nested def used after `del`
(E1002), nested def used before its definition (E1021), method name
colliding with a module function (rc=0), subclass constructor
inheriting a parameterized `__init__` (E3002), explicit base call
with wrong arity (E3010), duplicate nested defs (rc=0), nested def
inside a method used as a value (rc=0) -- none reached E1008. The
registry entry stays in place (pattern + hint) so the message never
falls to `PSA-E9000`, but the code gets no `.psa` negative case --
there is no source that triggers it. The mapping is pinned by
check_registry_agreement.py direction 1 (registry -> emit site).

## PSA-E1009 is registered but unreachable: undefined method value

`method_callable_id` (emit.rs:4703) reports E1009 only when the method
key is absent from `em.defs`, but both of its call sites pass keys
that are present by construction. The D4 pin loop (emit.rs:1071)
walks `flat_methods`, and every such key is inserted into `defs` by
`build_class_registry` (emit.rs:4440) in the same loop that builds the
table (inherited keys were inserted when the base class was
processed); the constructor path (emit.rs:5308) fetches the def with
`defs.get(&key).expect("a method is always a def")` immediately
before the call. Probes (2026-12-06, G-34 worktree, G-33 binary sha
1854e7af): duplicate method in one class (rc=0, last wins), method
override in a subclass (rc=0), explicit base call of a missing method
(E1026 -- the real code for that shape) -- none reached E1009. The
registry entry stays in place (pattern + hint) so the message never
falls to `PSA-E9000`, but the code gets no `.psa` negative case --
there is no source that triggers it. The mapping is pinned by
check_registry_agreement.py direction 1 (registry -> emit site).

## PSA-E1023 is registered but unreachable: imported name not a literal value

The E1023 arm (emit.rs:10954) fires only when `literal_dyn_code`
returns `None` for a value taken from `const_names`, but
`const_names` is written only by `bind_from_import` (main.rs:1147)
from `mod_attrs` values, and `mod_attrs` is written only in
`load_module` (main.rs:1082) for module top-level assignments whose
value passes `is_literal` (main.rs:1161: Int / Float / Str / Bytes /
Bool / NoneLit). `literal_dyn_code` (emit.rs:7703) returns `Some` for
every one of those variants (plus BigInt), so its `None` arm is dead
for every value that can reach it. Probes (2026-12-06, G-34 worktree,
G-33 binary sha 1854e7af): `from os import getcwd` / `from math
import sqrt` / `from json import dumps` are refused with H010 (std
modules do not allow from-imports); a from-import of a user-module
function (`from mod_u import helper`, then `x = helper`) takes the
defs / function-value path (rc=0). None reached E1023. The registry
entry stays in place (pattern + hint) so the message never falls to
`PSA-E9000`, but the code gets no `.psa` negative case -- there is no
source that triggers it. The mapping is pinned by
check_registry_agreement.py direction 1 (registry -> emit site).

## PSA-E1024 is registered but unreachable: module attribute not a literal value

The E1024 arm (emit.rs:11071) fires only when `literal_dyn_code`
returns `None` for a value taken from `mod_attrs`, but `mod_attrs`
is written only in `load_module` (main.rs:1082) for module top-level
assignments whose value passes `is_literal` (main.rs:1161: Int /
Float / Str / Bytes / Bool / NoneLit). `literal_dyn_code`
(emit.rs:7703) returns `Some` for every one of those variants (plus
BigInt), so its `None` arm is dead for every value that can reach it.
Probes (2026-12-06, G-34 worktree, G-33 binary sha 1854e7af):
`os.getcwd` / `json.dumps` / `os.path` / `re.compile` read as values
are refused with E4088 (the std module has no such readable
attribute); user-module literal attributes read fine (rc=0). None
reached E1024. The registry entry stays in place (pattern + hint) so
the message never falls to `PSA-E9000`, but the code gets no `.psa`
negative case -- there is no source that triggers it. The mapping is
pinned by check_registry_agreement.py direction 1 (registry ->
emit site).

## PSA-E2018 is registered but unreachable: a generator expression always has a for clause

The E2018 arm (emit.rs:6389, emit_genexp) fires only when the `fors`
list is empty, but `fors` is built from the GenExp's own clauses and
the only GenExp construction is parser.rs:2205, inside
parse_comp_clauses (parser.rs:2103), which refuses a comprehension
whose first clause is not `for` (P code). The two synthetic
`Expr::Comp` constructions in emit.rs (:5701, :6486) are both
CompKind::List with a single For clause, and the clause rewrite at
emit.rs:4249-4252 preserves clause kinds. No source can therefore
reach emit_genexp with zero for-clauses. Probes (2026-12-06, G-36
worktree, G-35 binary sha c3ff8171): `(x for x in [1, 2])` emits
rc=0; `(x if True)` is a parse error (P001), not E2018. The registry
entry stays in place (pattern + hint) so the message never falls to
`PSA-E9000`, but the code gets no `.psa` negative case -- there is no
source that triggers it. The mapping is pinned by
check_registry_agreement.py direction 1 (registry -> emit site).

## PSA-E2020 is registered but unreachable: no dynamic value can be unboxed to a string

The E2020 arm is the `Ty::Str` branch of unbox_code (emit.rs:6823).
Every unbox_code call site fixes its `want` type: comp bound / index
/ for-range / assert unbox to Int or Bool; index-assign and append
unbox to the static list's element type (Int, Float or Bool only --
there is no static list of strings); the only site with a variable
`want` is the call-argument site (emit.rs:14511), where `want` is a
parameter type. A Str parameter can never be established: string
literal arguments are converted to dynamic strings at the call site,
and ensure_fn refuses a genuinely Str-typed argument with the (xxv)
defect message, so no signature ever carries a Str parameter for a
dynamic argument to unbox into. Probes (2026-12-06, G-36 worktree,
G-35 binary sha c3ff8171): `f(str(1))` and `f(s)` with `s = str(1)`
both emit rc=0 (the argument is dynamic, not Str); `int(c.x)` /
`c.x if True else "b"` with a string class attribute `x` also emit
rc=0 (attribute reads are dynamic strings). The registry entry stays
in place (pattern + hint) so the message never falls to `PSA-E9000`,
but the code gets no `.psa` negative case -- there is no source that
triggers it. The mapping is pinned by check_registry_agreement.py
direction 1 (registry -> emit site).

## PSA-E2021 is registered but unreachable: a dynamic value cannot reach a list parameter

The E2021 arm is the `t.is_list()` branch of unbox_code
(emit.rs:6826). The only site that can pass a list `want` is the
call-argument site (emit.rs:14511), but ensure_fn runs first and its
compatibility check (sig_param_compatible, emit.rs:15438) rejects a
dynamic argument against a list parameter -- a list is not scalar, so
`arg == Dyn && param.is_scalar()` is false -- and reports E2015
before the unbox loop ever runs. Index-assign and append unbox only
to Int/Float/Bool element types. Probe (2026-12-06, G-36 worktree,
G-35 binary sha c3ff8171): `def f(xs): return xs` called with a
list variable then with `d["k"]` (dynamic) reports E2015
("called with argument types [Dyn] but earlier inferred as
[ListInt]"), never E2021. The registry entry stays in place (pattern
+ hint) so the message never falls to `PSA-E9000`, but the code gets
no `.psa` negative case -- there is no source that triggers it. The
mapping is pinned by check_registry_agreement.py direction 1
(registry -> emit site).

## PSA-E2022 is registered but unreachable: the unbox fallback arm has no reachable `want`

The E2022 arm is the catch-all (`_`) branch of unbox_code
(emit.rs:6829); Int/Float/Bool unbox at runtime, Str is E2020, lists
are E2021, so the only `want` left is Void (Dyn never reaches
unbox_code as a `want`). A Void parameter can be established -- a
function first called with a void call's result -- but passing a
dynamic argument to it afterwards is rejected by ensure_fn's
compatibility check (sig_param_compatible, emit.rs:15438: Void is
not scalar) with E2015 before the unbox loop runs. Probe
(2026-12-06, G-36 worktree, G-35 binary sha c3ff8171): `def g():
pass` / `def f(x): return x` / `f(g())` then `f(d["k"])` reports
E2015 ("called with argument types [Dyn] but earlier inferred as
[Void]"), never E2022. The registry entry stays in place (pattern +
hint) so the message never falls to `PSA-E9000`, but the code gets no
`.psa` negative case -- there is no source that triggers it. The
mapping is pinned by check_registry_agreement.py direction 1
(registry -> emit site).

## PSA-E2047 is registered but unreachable: a static float list cannot exist

The E2047 arm (emit.rs:9407, emit_print) fires only when a plain
static list variable's element type is neither Int nor Bool, i.e.
only for ListFloat -- but float elements always make a list dynamic
(emit_list_literal, emit.rs:6955: `dyn_list` is true when any element
type is Float), so ListFloat is unconstructible: list literals,
comprehensions and function returns of float lists are all dynamic,
and the dynamic print path accepts them. Probes (2026-12-06, G-36
worktree, G-35 binary sha c3ff8171): `xs = [1.5, 2.5]; print(xs)`,
`xs = [x * 1.5 for x in range(3)]; print(xs)`, `def f(): return
[1.5]` then `print(f())`, and `xs = [1.5, 2.5]; ys = xs; print(ys)`
all emit rc=0. The registry entry stays in place (pattern + hint) so
the message never falls to `PSA-E9000`, but the code gets no `.psa`
negative case -- there is no source that triggers it. The mapping is
pinned by check_registry_agreement.py direction 1 (registry -> emit
site).

## PSA-E2056 is registered but unreachable: a non-literal string branch cannot exist

The E2056 arm (emit.rs:14741/14759, if-expression) fires only when a
branch has type Str but is not a plain string literal. In emit_expr
the only expression with type Str is `Expr::Str` itself (emit.rs:
10901): `str()` / `repr()` calls return Dyn, f-strings return Dyn,
string class attributes read as dynamic strings, and string
variables do not exist at all ("there is no static Str variable on
the text route", emit_str_temp, emit.rs:6160; binding any other
string expression is refused outright, emit.rs:7942). The literal
case is converted to a dynamic string by the very same code, so the
error arm has no input. Probes (2026-12-06, G-36 worktree, G-35
binary sha c3ff8171): `str(1) if True else "b"`, `f"{1}" if True
else "b"`, and `c.x if True else "b"` with a string class attribute
`x` all emit rc=0. The registry entry stays in place (pattern +
hint) so the message never falls to `PSA-E9000`, but the code gets no
`.psa` negative case -- there is no source that triggers it. The
mapping is pinned by check_registry_agreement.py direction 1
(registry -> emit site).

## PSA-E2057 is registered but unreachable: the if-expression fallback arm has no reachable pair

The E2057 arm is the final `_` branch of the if-expression branch
unification (emit.rs:14803). Every pair of branch types is claimed
by an earlier arm: equal types pass; (Float, Int) / (Int, Float)
unify to Float; either side Dyn boxes the other; two scalars
(int/float/bool -- Str and Void are converted to Dyn before the
match) unify to Dyn; any list branch is refused earlier by E2055
(emit.rs:14725, "if-expression branches cannot be lists"). The
remaining pairs (ListInt vs ListFloat, ListInt vs ListBool, and so
on) all hit E2055 first. Probes (2026-12-06, G-36 worktree, G-35
binary sha c3ff8171): `a = [1]; b = [1.5]; x = a if True else b`
and `a = [1]; x = a if True else 2` both report E2055, never E2057.
The registry entry stays in place (pattern + hint) so the message
never falls to `PSA-E9000`, but the code gets no `.psa` negative
case -- there is no source that triggers it. The mapping is pinned
by check_registry_agreement.py direction 1 (registry -> emit site).

## PSA-E4005 is registered but unreachable: math arg-count is shadowed by PSA-E4075

The math arg-count arm (emit.rs:11493 MethodCall / :12900 Call) emits
"math.{} takes exactly {} positional argument(s) in v1", but no user
source can observe code PSA-E4005: classify() (diag.rs:278-303) walks
REGISTRY in order and returns the first pattern that matches, and the
generic PSA-E4075 entry "{}.{} takes {} positional argument(s) in v1"
(diag_registry.rs:55) precedes the PSA-E4005 entry (:369) and matches
the same message. Probe (2026-12-06, G-38 worktree, G-37 binary sha
c3ff8171): `x = math.sqrt(1, 2)` is rejected with
`error[PSA-E4075]: math.sqrt takes exactly 1 positional argument(s)`,
never E4005. The registry entry stays in place (pattern + hint) so the
message never falls to `PSA-E9000`, but the code gets no `.psa`
negative case -- there is no source that triggers it. The mapping is
pinned by check_registry_agreement.py direction 1 (registry -> emit
site). The ordering itself is the defect to fix, not the message: a
registry reorder (or a specificity rule in classify) would unshadow
eight E4 codes at once (E4005, E4009, E4013, E4017, E4021, E4028,
E4038, E4062); that is a source change for muse to decide, not done
in this suite-only segment. Proof the mechanism is ordering, not the
message: PSA-E4064 (struct.calcsize, registry line 48) precedes
E4075 and classifies as E4064 for the same message shape.

CLOSED in G-39 (muse 36533, (cxvi) DEF-PSA-CLASSIFY-SHADOW): classify_at now picks the longest-literal matching entry, so this code is reachable again. Suite negative cases/neg_math_sqrt_args.psa + twin cases/ok_math_sqrt_args.psa cover it (text + JSON, twin compiles); fail-before (G-37 binary) reports PSA-E4075, pass-after reports PSA-E4005. Ledger: E4 unreachable 8 -> 0.

## PSA-E4009 is registered but unreachable: csv arg-count is shadowed by PSA-E4075

Same mechanism as PSA-E4005: the csv arg-count arm (emit.rs:11577 /
:12976) emits "csv.{} takes exactly {} positional argument(s) in v1",
but the generic PSA-E4075 entry (diag_registry.rs:55) precedes the
PSA-E4009 entry (:373) and matches the same message first. Probe
(2026-12-06, G-38 worktree, G-37 binary sha c3ff8171):
`x = csv.reads(1, 2)` is rejected with
`error[PSA-E4075]: csv.reads takes exactly 1 positional argument(s)`,
never E4009. The registry entry stays in place (pattern + hint) so
the message never falls to `PSA-E9000`, but the code gets no `.psa`
negative case -- there is no source that triggers it. The mapping is
pinned by check_registry_agreement.py direction 1 (registry -> emit
site).

CLOSED in G-39 (muse 36533, (cxvi) DEF-PSA-CLASSIFY-SHADOW): classify_at now picks the longest-literal matching entry, so this code is reachable again. Suite negative cases/neg_csv_reads_args.psa + twin cases/ok_csv_reads_args.psa cover it (text + JSON, twin compiles); fail-before (G-37 binary) reports PSA-E4075, pass-after reports PSA-E4009. Ledger: E4 unreachable 8 -> 0.

## PSA-E4013 is registered but unreachable: logging arg-count is shadowed by PSA-E4075

Same mechanism as PSA-E4005: the logging exactly-N arm
(emit.rs:11692 / :13094) emits
"logging.{} takes exactly {} positional argument(s) in v1", but the
generic PSA-E4075 entry (diag_registry.rs:55) precedes the PSA-E4013
entry (:358) and matches the same message first. Probe (2026-12-06,
G-38 worktree, G-37 binary sha c3ff8171): `x = logging.getLogger()`
is rejected with
`error[PSA-E4075]: logging.getLogger takes exactly 1 positional argument(s)`,
never E4013. The registry entry stays in place (pattern + hint) so
the message never falls to `PSA-E9000`, but the code gets no `.psa`
negative case -- there is no source that triggers it. The mapping is
pinned by check_registry_agreement.py direction 1 (registry -> emit
site).

CLOSED in G-39 (muse 36533, (cxvi) DEF-PSA-CLASSIFY-SHADOW): classify_at now picks the longest-literal matching entry, so this code is reachable again. Suite negative cases/neg_logging_getlogger_args.psa + twin cases/ok_logging_getlogger_args.psa cover it (text + JSON, twin compiles); fail-before (G-37 binary) reports PSA-E4075, pass-after reports PSA-E4013. Ledger: E4 unreachable 8 -> 0.

## PSA-E4017 is registered but unreachable: collections arg-count is shadowed by PSA-E4075

Same mechanism as PSA-E4005: the collections arg-count arm
(emit.rs:11818 / :13236) emits
"collections.{} takes exactly {} positional argument(s) in v1", but
the generic PSA-E4075 entry (diag_registry.rs:55) precedes the
PSA-E4017 entry (:342) and matches the same message first. Probe
(2026-12-06, G-38 worktree, G-37 binary sha c3ff8171):
`x = collections.Counter(1, 2)` is rejected with
`error[PSA-E4075]: collections.Counter takes exactly 1 positional argument(s)`,
never E4017. The registry entry stays in place (pattern + hint) so
the message never falls to `PSA-E9000`, but the code gets no `.psa`
negative case -- there is no source that triggers it. The mapping is
pinned by check_registry_agreement.py direction 1 (registry -> emit
site).

CLOSED in G-39 (muse 36533, (cxvi) DEF-PSA-CLASSIFY-SHADOW): classify_at now picks the longest-literal matching entry, so this code is reachable again. Suite negative cases/neg_collections_counter_args.psa + twin cases/ok_collections_counter_args.psa cover it (text + JSON, twin compiles); fail-before (G-37 binary) reports PSA-E4075, pass-after reports PSA-E4017. Ledger: E4 unreachable 8 -> 0.

## PSA-E4021 is registered but unreachable: functools arg-count is shadowed by PSA-E4075

Same mechanism as PSA-E4005: the functools arg-count arm
(emit.rs:11939 / :13353) emits
"functools.{} takes exactly {} positional argument(s) in v1", but the
generic PSA-E4075 entry (diag_registry.rs:55) precedes the PSA-E4021
entry (:348) and matches the same message first. Probe (2026-12-06,
G-38 worktree, G-37 binary sha c3ff8171):
`x = functools.wraps(1, 2)` is rejected with
`error[PSA-E4075]: functools.wraps takes exactly 1 positional argument(s)`,
never E4021. The registry entry stays in place (pattern + hint) so
the message never falls to `PSA-E9000`, but the code gets no `.psa`
negative case -- there is no source that triggers it. The mapping is
pinned by check_registry_agreement.py direction 1 (registry -> emit
site).

CLOSED in G-39 (muse 36533, (cxvi) DEF-PSA-CLASSIFY-SHADOW): classify_at now picks the longest-literal matching entry, so this code is reachable again. Suite negative cases/neg_functools_wraps_args.psa + twin cases/ok_functools_wraps_args.psa cover it (text + JSON, twin compiles); fail-before (G-37 binary) reports PSA-E4075, pass-after reports PSA-E4021. Ledger: E4 unreachable 8 -> 0.

## PSA-E4028 is registered but unreachable: base64 arg-count is shadowed by PSA-E4075

Same mechanism as PSA-E4005: the base64 arg-count arm
(emit.rs:12097 / :13519) emits
"base64.{} takes exactly {} positional argument(s) in v1", but the
generic PSA-E4075 entry (diag_registry.rs:55) precedes the PSA-E4028
entry (:361) and matches the same message first. Probe (2026-12-06,
G-38 worktree, G-37 binary sha c3ff8171):
`x = base64.b64encode(1, 2)` is rejected with
`error[PSA-E4075]: base64.b64encode takes exactly 1 positional argument(s)`,
never E4028. The registry entry stays in place (pattern + hint) so
the message never falls to `PSA-E9000`, but the code gets no `.psa`
negative case -- there is no source that triggers it. The mapping is
pinned by check_registry_agreement.py direction 1 (registry -> emit
site).

CLOSED in G-39 (muse 36533, (cxvi) DEF-PSA-CLASSIFY-SHADOW): classify_at now picks the longest-literal matching entry, so this code is reachable again. Suite negative cases/neg_base64_b64encode_args.psa + twin cases/ok_base64_b64encode_args.psa cover it (text + JSON, twin compiles); fail-before (G-37 binary) reports PSA-E4075, pass-after reports PSA-E4028. Ledger: E4 unreachable 8 -> 0.

## PSA-E4038 is registered but unreachable: re arg-count is shadowed by PSA-E4075

Same mechanism as PSA-E4005: the re arg-count arm (emit.rs:12309 /
:13723) emits "re.{} takes {} positional argument(s) in v1{}", but
the generic PSA-E4075 entry (diag_registry.rs:55) precedes the
PSA-E4038 entry (:405) and matches the same message first. Probe
(2026-12-06, G-38 worktree, G-37 binary sha c3ff8171):
`x = re.escape(1, 2)` is rejected with
`error[PSA-E4075]: re.escape takes 1 positional argument(s)`,
never E4038. The registry entry stays in place (pattern + hint) so
the message never falls to `PSA-E9000`, but the code gets no `.psa`
negative case -- there is no source that triggers it. The mapping is
pinned by check_registry_agreement.py direction 1 (registry -> emit
site).

CLOSED in G-39 (muse 36533, (cxvi) DEF-PSA-CLASSIFY-SHADOW): classify_at now picks the longest-literal matching entry, so this code is reachable again. Suite negative cases/neg_re_escape_args.psa + twin cases/ok_re_escape_args.psa cover it (text + JSON, twin compiles); fail-before (G-37 binary) reports PSA-E4075, pass-after reports PSA-E4038. Ledger: E4 unreachable 8 -> 0.

## PSA-E4062 is registered but unreachable: pickle arg-count is shadowed by PSA-E4075

Same mechanism as PSA-E4005: the pickle arg-count arm
(emit.rs:11433 / :12840) emits
"pickle.{} takes exactly {} positional argument(s) in v1", but the
generic PSA-E4075 entry (diag_registry.rs:55) precedes the PSA-E4062
entry (:389) and matches the same message first. Probe (2026-12-06,
G-38 worktree, G-37 binary sha c3ff8171):
`x = pickle.dumps(1, 2)` is rejected with
`error[PSA-E4075]: pickle.dumps takes exactly 1 positional argument(s)`,
never E4062. The registry entry stays in place (pattern + hint) so
the message never falls to `PSA-E9000`, but the code gets no `.psa`
negative case -- there is no source that triggers it. The mapping is
pinned by check_registry_agreement.py direction 1 (registry -> emit
site).

CLOSED in G-39 (muse 36533, (cxvi) DEF-PSA-CLASSIFY-SHADOW): classify_at now picks the longest-literal matching entry, so this code is reachable again. Suite negative cases/neg_pickle_dumps_args.psa + twin cases/ok_pickle_dumps_args.psa cover it (text + JSON, twin compiles); fail-before (G-37 binary) reports PSA-E4075, pass-after reports PSA-E4062. Ledger: E4 unreachable 8 -> 0.

## PSA-E5016, PSA-E5018, PSA-E5019, PSA-E5029, PSA-E5030, PSA-E5045, PSA-E5091 are registered but unreachable: no user source produces a Ty::Str value

All seven arms share one root cause. The only expression that yields
`Ty::Str` from `emit_expr` is a bare string literal
(emit.rs:10901, `Expr::Str(s) => Ok((..., Ty::Str))`), and every
consumer special-cases literals onto the dynamic-string path before
its `Ty::Str` arm can fire:

- PSA-E5016 (`bool()` of a string): `bool()` special-cases a literal
  argument at emit.rs:5653 (empty/non-empty constant).
- PSA-E5018 (string argument to a function): the call-argument loop
  special-cases `Expr::Str` at emit.rs:14471 (`emit_str_temp` -> Dyn),
  so `ensure_fn` never sees a `Str` argument type.
- PSA-E5019 (`box_code` on a string): every `box_code` caller either
  special-cases literals (`emit_dyn_value` at emit.rs:6246,
  `list_elem_codes` at emit.rs:6771, the `append` argument at
  emit.rs:12641) or receives types that can never be `Str` (the return
  paths at emit.rs:7289/7897 get `return_value_code` types, which
  never return `Str` since literals take the `Dyn` path at
  emit.rs:7224).
- PSA-E5029 (returning a string expression): `return_value_code`
  special-cases `Expr::Str` at emit.rs:7224.
- PSA-E5030 (binding a string expression): the assignment path
  special-cases `Expr::Str` at emit.rs:7935.
- PSA-E5045 (interpolating a string value in a print f-string):
  `emit_print_fstr` special-cases `Expr::Str` at emit.rs:9845.
- PSA-E5091 (dynamically-built string in a formatted f-string field):
  `emit_formatted_field` special-cases `Expr::Str` at emit.rs:9689.
  The registry entry already carries this note ("unreachable in
  practice ... see KNOWN-GAPS.md").

Variables are never `Str`-typed (binding a literal yields `Dyn` via
`emit_str_temp`); `str()`/`repr()` calls emit `Dyn` (emit.rs:5566);
function return types never include `Str`. (`fstr_field_ty` infers
`Str` for `str()`/`repr()` calls at emit.rs:9794, but the refusal arms
above all read `emit_expr`'s type, not the inference.) Probes
(2026-12-06, G-40 worktree, new binary sha c010497e): `bool(str(1))`,
`f(str(1))`, `(str(1), 1)`, `return str(1)`, `x = str(1)`,
`print(f"{str(1)}")`, `print(f"{str(1)!r}")` all compile (rc=0); the
literal forms are accepted on the dynamic path. The registry entries
stay in place (pattern + hint) so the messages never fall to
`PSA-E9000`, but the codes get no `.psa` negative case -- there is no
source that triggers them. PSA-E5091's mapping is additionally pinned
by the unit test in diag.rs (G-12), so the strict ledger counts it as
named.

## PSA-E5022 is registered but unreachable: a generator expression never carries a value

The only `GenExp` construction in the crate is parser.rs:2205, which
always sets `value: None`; the two synthetic `Expr::Comp`
constructions (emit.rs:5697, 6486) are `List` kind with `value: None`,
and the converter at emit.rs:4231-4256 preserves kind and value. A
dict comprehension (`{k: v for ...}`) is `CompKind::Dict`
(parser.rs:2278), not `GenExp`. So the `value.is_some()` arm in
`emit_genexp` can never fire. Probe (2026-12-06, G-40 worktree, new
binary sha c010497e): `d = {x: x for x in range(3)}` compiles (rc=0).
The registry entry stays in place (pattern + hint) so the message
never falls to `PSA-E9000`, but the code gets no `.psa` negative
case -- there is no source that triggers it. The mapping is pinned
by check_registry_agreement.py direction 1 (registry -> emit site).

## PSA-E5068 is registered but unreachable: the D5 f-string arm shadows the refusal arm

`emit_expr_inner` has two `FStr` arms: the D5 general-value arm at
emit.rs:11152 (`emit_fstr_value` -> `Dyn`) matches every f-string
first, so the refusal arm at emit.rs:14859 can never fire. The
compiler says so itself: the build warns `unreachable pattern` at
emit.rs:14859 (shadowed by emit.rs:11152). Probes (2026-12-06, G-40
worktree, new binary sha c010497e): an f-string as a call argument,
as a return value, as a list element, as an if-expression branch, and
as a non-sole print argument all compile (rc=0). The registry entry
stays in place (pattern + hint) so the message never falls to
`PSA-E9000`, but the code gets no `.psa` negative case -- there is no
source that triggers it. The mapping is pinned by
check_registry_agreement.py direction 1 (registry -> emit site).

## PSA-E6001, PSA-E6002 are registered but unreachable: match binds are built from the same pattern walk the checker uses

`emit_match` (emit.rs:5016-5033) builds `binds` from `pattern_captures(&case.pattern)`, and `pattern_captures` (emit.rs:15552) recurses into every `Capture` in every `Seq`/`Or` arm -- the `Pattern` enum has only five variants (`Lit`, `Capture`, `Wildcard`, `Seq`, `Or`), so no capture node can escape the walk. `match_check` (emit.rs:5110) looks each `Capture` up in that same `binds` list, so E6001 (match capture temp missing) can never fire. For or-patterns, two earlier guards close E6002 (match alt capture temp missing) as well: `emit_match` rejects a name bound twice in one pattern with PSA-E1010, and the `Or` arm of `match_check` rejects alternatives that bind different names with PSA-E1011 -- both fire before the alt-temp lookup. Probes (2026-12-06, G-41 worktree, fail-before binary sha c010497e): nested sequence captures, or-patterns with the same name in both alternatives (E1010), or-patterns with different names (E1011), or-patterns with the name in different positions (E1010), wildcard mixes, and deep sequences all either compile (rc=0) or fail with E1010/E1011 -- never E6001/E6002. The registry entries stay in place (pattern + hint) so the messages never fall to `PSA-E9000`, but the codes get no `.psa` negative cases -- there is no source that triggers them. The mapping is pinned by check_registry_agreement.py direction 1 (registry -> emit site).

## PSA-E6003 is registered but unreachable: every emit_container_temp call site passes a container by construction

`emit_container_temp` (emit.rs:6213) has eleven call sites, and each one either passes a literal container or is guarded by a `matches!` on the container variants: the `list()` builtin passes `Expr::ListLit(vec![])` (emit.rs:5687); `emit_dyn_value` guards on `ListLit|DictLit|TupleLit|SetLit|Comp` (emit.rs:6250); the list-element and dict-value paths guard on `ListLit|DictLit` (emit.rs:6777, emit.rs:7125); the four attribute-assignment paths guard the same way (emit.rs:8330, emit.rs:8384, emit.rs:8431, emit.rs:8511); `list.append` guards the same way (emit.rs:12642); and the `*args`/`**kwargs` call slots receive synthetic `Expr::ListLit`/`Expr::DictLit` built by the call machinery itself (emit.rs:14466 with emit.rs:14431-14447), never a user expression. Probes (2026-12-06, G-41 worktree, fail-before binary sha c010497e): `*args`/`**kwargs` unpacking at call sites (PSA-P055, refused earlier), nested containers, dicts with list values, `append` of a list, and `len` of a list (PSA-E5049, list-literal position rule) all either compile (rc=0) or fail with an earlier code -- never E6003. The registry entry stays in place (pattern + hint) so the message never falls to `PSA-E9000`, but the code gets no `.psa` negative case -- there is no source that triggers it. The mapping is pinned by check_registry_agreement.py direction 1 (registry -> emit site).

## PSA-E6004 is registered but unreachable: the closure-conversion rewriter converts every lambda in every expression position

`rewrite_expr` (emit.rs:4125) has an arm for every `Expr` variant that can contain a sub-expression (`Bin`, `Unary`, `Call`, `ListLit`, `TupleLit`, `SetLit`, `DictLit`, `Index`, `Slice`, `MethodCall`, `Attr`, `Comp`, `IfExp`, `FStr`, `Await`, `Walrus`, `CellNew`/`CellGet`/`CellSet`, `ClosureVal`) and converts `Lambda` itself at emit.rs:4274 (`take_site` + `site_value`); the only variants that fall through to `other => other` are leaves (`Int`, `BigInt`, `Float`, `Str`, `Bytes`, `Bool`, `NoneLit`, `Name`, `FnVal`, `ModEnv`), which cannot contain a lambda. The one position the rewriter never sees -- a lambda in a parameter default -- is refused loudly first by `convert_function` (emit.rs:3438, PSA-E5098). Probes (2026-12-06, G-41 worktree, fail-before binary sha c010497e): lambdas as an assignment value, a call argument, a return value, a list element, a dict value, an if condition, a match guard, a comprehension key/iterator/condition, an f-string field, a slice bound, an index, a unary/binary operand, an await operand, a walrus value, a nested lambda, an if-expression branch, and inside a nested def all compile (rc=0); a lambda default is refused with PSA-E5098; a lambda as a match-pattern literal is refused with PSA-P038 -- never E6004. The registry entry stays in place (pattern + hint) so the message never falls to `PSA-E9000`, but the code gets no `.psa` negative case -- there is no source that triggers it. The mapping is pinned by check_registry_agreement.py direction 1 (registry -> emit site).

## PSA-E6005 is registered but unreachable: no caller feeds and/or into emit_dyn_binop

P33 additionally dispatches two statically known inline i64 operands
before either fallback. The G-41 observations below are historical:
`1 and 2` now compiles, mixed static types still use E2059, and
the dynamic/internal E6005 reachability rationale is unchanged.

`emit_dyn_binop` (emit.rs:14979) has exactly one caller, `emit_binop` (emit.rs:15040), and `emit_binop` is only reached with `And`/`Or` when both operands are static: the `Expr::Bin` dispatch routes every `And`/`Or` through its own short-circuit handling first (emit.rs:14559, static pair to `emit_binop`, dynamic pair to `emit_dyn_logic`), and the augmented-assignment call sites pass only arithmetic/bitwise ops (no `and=`/`or=` exists). With both operands static, `emit_binop` keeps them in its own match, which handles boolean `and`/`or` directly and refuses non-bool operands with PSA-E2059. Probes (2026-12-06, G-41 worktree, fail-before binary sha c010497e): static `1 and 2` and `"a" and "b"` fail with PSA-E2059, static `True and False` compiles, dynamic `d and True` / `d or 1` / `d and d` / `d or d` (with `d` a dynamic dict value) and a chained comparison with a dynamic middle all compile (rc=0) -- never E6005. The registry entry stays in place (pattern + hint) so the message never falls to `PSA-E9000`, but the code gets no `.psa` negative case -- there is no source that triggers it. The mapping is pinned by check_registry_agreement.py direction 1 (registry -> emit site).

## PSA-E6007, PSA-E6008, PSA-E6011 are registered but unreachable: the closure-conversion scanner and rewriter walk the same tree in the same order

The scanner (`scan_stmt`/`scan_expr`, emit.rs:2456-2700) and the rewriter (`rewrite_stmt`/`rewrite_expr`, emit.rs:3701-4360) cover the same statement and expression space in the same order: all 27 `Stmt` variants are handled by the rewriter (the six the scanner skips -- `Break`, `Continue`, `Pass`, `Global`, `Nonlocal`, `PublishModEnv` -- carry no expressions, so they can hide neither a def nor a lambda), and every parser-produced `Expr` variant is visited by both. Sites are therefore recorded and consumed in identical sequence, so `take_site` can neither run out of sites (E6008) nor see a def/line mismatch (E6011); and a child's capture always resolves in its own scope's cells or its enclosing environment (E6007) -- the one shape that would break that, a nested def reading a name bound only inside a sibling def, is rejected earlier by the check phase with PSA-E1021 (undefined variable). Probes (2026-12-06, G-41 worktree, fail-before binary sha c010497e): three-level nesting, ten sibling nested defs, closures capturing loop variables, globals, nonlocals, parameters, late-bound names, recursive nested defs, lambdas capturing, defs inside `if`/`for`/`while`/`try`/`with`/`match` arms and except/finally/else blocks, and a multi-line def header all compile (rc=0); the sibling-capture shape fails with PSA-E1021; a def inside a try whose returns disagree fails with PSA-E2029 -- never E6007/E6008/E6011. The registry entries stay in place (pattern + hint) so the messages never fall to `PSA-E9000`, but the codes get no `.psa` negative cases -- there is no source that triggers them. The mapping is pinned by check_registry_agreement.py direction 1 (registry -> emit site).

## PSA-E6012 is registered but unreachable: the closure-conversion rewriter consumes every nested def

`rewrite_stmt` (emit.rs:3701) has an arm for all 27 `Stmt` variants, including `Def` itself (emit.rs:4043, `take_site` + `site_value` + `bind_stmt`), and it recurses into every nested block: `if` arms and `else`, `while`/`for` bodies and `else`, `try` bodies/handlers/`else`/`finally`, `with` bodies, and `match` case bodies. A nested def therefore always becomes a child-site value during rewriting and can never reach `emit_stmt_inner`'s `Stmt::Def` arm (emit.rs:7831). Probes (2026-12-06, G-41 worktree, fail-before binary sha c010497e): defs inside `if`/`for`/`while`/`try`/`with`/`match`/`else`/`except`/`finally` blocks, at module level and inside functions, all compile (rc=0) -- never E6012. The registry entry stays in place (pattern + hint) so the message never falls to `PSA-E9000`, but the code gets no `.psa` negative case -- there is no source that triggers it. The mapping is pinned by check_registry_agreement.py direction 1 (registry -> emit site).

G-44 (2026-12-06, muse 37031) fixed the pre-existing clean ph-count mismatch noted in G-32 open item (b): the pattern carried 1 placeholder (the nested def name) while clean carried 0. The fix drops the name from the emit message (emit.rs) and the pattern, so pattern and clean agree at 0 placeholders and the `fill()` guarantee holds again; clean itself is unchanged (generic by design, G-31 X4: clean hides details). The rendered message is unchanged. The mapping is now also pinned by the unit test `diag::tests::nested_def_classifies_e6012` (L032/E5091 precedent: unreachable code, unit test not a .psa negative).

## PSA-E6013 is registered but unreachable: the walrus synthetic assignment always binds its target

The walrus arm (emit.rs:10909) emits its value through the plain-assignment machinery (`Stmt::Assign`, which declares the name) and only then looks the name up (`ctx.lookup`); the lookup can fail only if the assignment bound nothing, which the assignment machinery never does for a name it accepts. A target that would not bind as a plain local never stays a walrus: cell/global/nonlocal targets are rewritten to `CellSet` by `rewrite_expr` (emit.rs:4295), and a target naming a comprehension iteration variable is refused by `emit_comp` with PSA-E5089. Probes (2026-12-06, G-41 worktree, fail-before binary sha c010497e): walrus at module level, in a function, in a nested function, in an `if` condition, as a call argument, a subscript, a slice bound, a return value, an assert condition, an f-string field, a lambda body, a match guard, and to a global or a captured cell variable all compile (rc=0); a walrus rebinding a comprehension iteration variable fails with PSA-E5089; a walrus in a `while` condition that is not the whole condition fails with PSA-E5093; a walrus in a `while` condition yielding a non-bool fails with PSA-E2070 -- never E6013. The registry entry stays in place (pattern + hint) so the message never falls to `PSA-E9000`, but the code gets no `.psa` negative case -- there is no source that triggers it. The mapping is pinned by check_registry_agreement.py direction 1 (registry -> emit site).

## PSA-P016 is registered but unreachable: the lexer never emits an Indent followed by zero statements

`parse_block_inner` (parser.rs:545) reports P016 at parser.rs:559 when a
block yields zero statements -- but only after `expect(&Tok::Indent)`
(parser.rs:548) succeeds. The lexer (lexer.rs:235) skips blank and
comment-only lines entirely (no indent tokens), and emits `Indent` only
immediately before a content line's first token (lexer.rs:254-259). An
`Indent` is therefore always immediately followed by a content token,
which the block loop either parses as a statement or rejects with a
different code; the loop can never observe zero statements. The shapes
that look empty -- a header followed by EOF, by blank indented lines, or
by a comment-only indented block -- never produce an `Indent` at all, so
`expect(&Tok::Indent)` fails first with PSA-P001. Probes (2026-12-06,
G-42 worktree, fail-before binary sha 991b5121): `def f():` then EOF,
blank indented line(s) then a top-level statement, blank indented lines
then EOF, and a comment-only indented block all fail with PSA-P001; a
backslash-only indented line fails earlier in the lexer with PSA-L013
(backslash continuation is not a token) -- never P016. The registry entry
stays in place (pattern + hint) so the message never falls to
`PSA-E9000`, but the code gets no `.psa` negative case -- there is no
source that triggers it. The mapping is pinned by
check_registry_agreement.py direction 1 (registry -> emit site).

## PSA-P021 is registered but unreachable: the for-loop dispatch returns before the range check

`parse_for` (parser.rs:650) dispatches on the token after `in`: anything
that is not the `range(...)` form parses as a general iteration and
returns `Stmt::ForEach` immediately (parser.rs:667-679, comment: "anything
that is not the range(...) form parses as a general iteration"). The
range path below is therefore reached only when the peeked token is
`Ident("range")`, so the `match self.bump()` that reports P021
(parser.rs:691, "for loops iterate range(...) or a list variable") always
sees `Ident("range")` and its error arm can never fire -- dead code after
the early return. Probes (2026-12-06, G-42 worktree, fail-before binary
sha 991b5121): `for x in 5:`, `for x in "abc":`, and `for a, b in xs:`
(a list of pairs) all compile (rc=0) as general iteration; `for x in
mk():` (a call) fails later in emit with PSA-E5020 -- never P021. The
registry entry stays in place (pattern + hint) so the message never falls
to `PSA-E9000`, but the code gets no `.psa` negative case -- there is no
source that triggers it. The mapping is pinned by
check_registry_agreement.py direction 1 (registry -> emit site).

## PSA-P031 is registered but unreachable: a match body always yields either a case or PSA-P030

`parse_match` (parser.rs:816) reports P031 at parser.rs:858 when the
case list is empty -- but only after `expect(&Tok::Indent)`
(parser.rs:828) succeeds and the case loop runs. The loop skips newlines
and rejects any non-`case` token with PSA-P030 (parser.rs:841), so it can
exit with zero cases only if `Dedent`/`Eof` follows `Indent` (modulo
newlines). The lexer never produces that: it skips blank and comment-only
lines entirely (lexer.rs:235) and emits `Indent` only immediately before
a content line's first token (lexer.rs:254-259), so the first content
token after `Indent` is either `case` (a case is parsed) or something
else (PSA-P030). A match body of only blank or comment lines never yields
an `Indent` at all -- `expect(&Tok::Indent)` fails first with PSA-P001.
Probes (2026-12-06, G-42 worktree, fail-before binary sha 991b5121): a
match body holding `pass` fails with PSA-P030; a match body of only blank
lines (then a dedented statement, or then EOF) and a comment-only match
body all fail with PSA-P001 -- never P031. The registry entry stays in
place (pattern + hint) so the message never falls to `PSA-E9000`, but the
code gets no `.psa` negative case -- there is no source that triggers it.
The mapping is pinned by check_registry_agreement.py direction 1
(registry -> emit site).

## PSA-P061 is registered but unreachable: every comprehension call site guards on `for`

`parse_comp_clauses` (parser.rs:2103) reports P061 at parser.rs:2133 when
the first clause is not a `for` clause -- but all four call sites invoke
it only when the next token is `for` (parser.rs:2201 genexp, :2237 list,
:2274 dict, :2300 set), so the loop's first iteration always consumes a
`for` and pushes a `For` clause; `clauses.first()` is always `For`. The
`if`-first shape can never reach the check either: the element is parsed
with `parse_expr`, which swallows a following `if` as a conditional
expression, so `[x if True]` fails with PSA-P001 (expected `else`) before
any clause is parsed. Probes (2026-12-06, G-42 worktree, fail-before
binary sha 991b5121): `[x if True]`, `(x if True)`, `{x: 1 if True}`, and
`{x if True}` all fail with PSA-P001 -- never P061. The registry entry
stays in place (pattern + hint) so the message never falls to
`PSA-E9000`, but the code gets no `.psa` negative case -- there is no
source that triggers it. The mapping is pinned by
check_registry_agreement.py direction 1 (registry -> emit site).
