# psa — the SA-Py compiler (v1.0.0)

`psa` compiles `.psa` source (a Python-syntax subset) to native
executables: `.psa` → psa frontend (lexer / parser / type inference) →
generated SLA source → the `sla` pipeline (checker + SA emission) →
the `sa` toolchain (`build-exe`). The binary is named `psa`, mirroring
how the SLA compiler binary is named `sla`.

## Current status — psa v1.0.0 (2026-11-26)

**psa v1.0.0 is released** (this repository, commit `37d0fb6`, tag
`psa-v1.0.0`). Everything in the D2–D7 list is implemented: dynamic
heap kinds (dyn list/dict/str, slicing, iteration, `in`), function
defaults / keyword arguments / `*args` / `**kwargs`, ordered dicts,
lambda and function values, classes, tuple/set literals and
comprehensions, method dispatch, exceptions, `with`/files, `import`,
generators and coroutines (over SLA spawn/chan), `match`, and the
dynamic overflow guard (loud panic, never a silent wrap).

- Acceptance: the unified debug batch passes **25/25** on the text
  route — 23 programs byte-identical to CPython, 2 negatives refused
  loudly. The five D3 illegal-usage negatives were each checked
  individually and are all refused loudly.
- Syntax census (46 binding items, `SYNTAX-CENSUS.md`): supported
  34, partial 8, frontend gaps 2, dynamic gaps 2.
- Performance vs CPython (text route): fib ≈24×, loop sum ≈99×,
  list sum ≈40×, dynamic sum ≈1.4×.
- Builds and acceptance run **only on the SLA→SA text route** (the
  Zig plugin host's `sa build-exe` over `psa emit` output). The SAB
  route is sealed and is not used for verification; `psa build-exe`'s
  internal route is not the acceptance route.
- psa_std: `json` is wired end-to-end and verified. Verified modules:
  math, string, csv, logging, collections, itertools, functools,
  bisect, heapq, base64, random, re. `argparse` is verified at module
  level (its method syntax awaits emitter-side std-object tracking);
  `datetime`/`os` are at compile-check level. The networking group —
  `socket` + `urllib` — was verified byte-identical against CPython
  on 2026-11-26.
- The `examples/` corpus: files named `reject_*` are **loud refusals
  of illegal usages inside supported features** (a lambda capturing
  an outer variable, a non-literal default, an unknown keyword
  argument), **not** markers of unsupported features.
- Known gaps, stated plainly: upstream defect (xxiii) — f64 printing
  — is unfixed, so float printing stays refused (temporary: the
  refusal flips when the fix lands); (xxv) string bindings remain a
  registered gap on the string surface; (xxxiv) HashMap by-value
  insert is localised and its fix is in progress (task 166); the
  parser does not yet support multi-line literals (xxxviii).
- Newly chartered (2026-11-26): clear structured error feedback —
  stable diagnostic codes, source locations, plain-language
  messages, fix hints, `--error-format=json`, and a machine-readable
  panic-code table. The error census and format design are complete;
  implementation is queued.

The sections below this one are the **v0.1–v0.5 historical record**
(the subset as it stood at each increment). They are retained for
history and are labelled as such; where they conflict with this
status section, this section governs.

```sh
psa emit      <file.psa>          # print the generated SLA source
psa check     <file.psa>          # type-check through the sla pipeline
psa build-exe <file.psa> [-o out] # build a native executable
```

The generated `.sla` file is written next to the source for inspection.
`psa` locates `sa_std` by walking ancestors of the source file, of the
`sla` binary (`PSA_SLA`), and of the cwd, unless `SA_STD_DIR` is set.

Ordinary single-, double- and triple-quoted text supports
`\a`, `\b`, `\f`, `\n`, `\r`, `\t`, `\v`, escaped quotes
and backslashes, and fixed-width hexadecimal escapes
`\xNN`, `\uNNNN`, and `\UNNNNNNNN`. As in
[Python's text literals](https://docs.python.org/3.12/reference/lexical_analysis.html#escape-sequences),
`"\xE9"` denotes one Unicode character; `b"\xE9"` denotes one byte.
PSA text is UTF-8 and requires Unicode scalar values, so lone
surrogates are explicitly refused. Raw text, bytes and f-string
escape handling are unchanged. Named and octal text escapes,
backslash-newline continuations and unknown escapes are not covered
by this subset.

Adjacent text literals such as `"first" 'second'` fold to one
literal, including differently quoted or raw text and text on lines
already joined inside brackets. A comma or logical newline still
separates values or statements. This is the plain-text subset of
[Python's literal concatenation](https://docs.python.org/3.12/reference/lexical_analysis.html#string-literal-concatenation):
adjacent runs containing bytes or f-strings are explicitly refused.
This adds no docstring reflection or class-body docstrings.

Fixed-arity scalar assignment accepts flat grouped targets such as
`(left, right) = (right, left)`, `[left, right] = [1, 2]`, `(one,) = value,`, and bare targets
with a final comma, such as `one, = [value]` or
`left, right, = value1, value2`. Supply one written value per target
in a tuple, list or comma-separated sequence. Bare multiple assignment
also accepts a single final comma after the values, as in
`left, right = value1, value2,`; this does not permit a missing value
or change chained assignment. All values are evaluated exactly
once, left to right, before assigning the names in order. The
outer right-hand sequence is not built or indexed. This form
requires known scalar values and plain local targets with no type
change. Grouped targets can nest, as in
`((a, b), c) = ([1, 2], 3)`, when each nonempty target group has a
matching explicit tuple or list literal of the same arity. A
one-element tuple literal still needs its comma. Only the scalar
leaves are staged, in their original order; no grouping is
inferred from a call, a name or another computed expression.
This does not unpack a runtime iterable, expand stars, or allow
ownership moves, assignment expressions or exception/generator
wrappers. Existing bare assignment forms without either final
comma are unchanged.

In a `for name in range(stop)` or `for name in range(start, stop[, step])`
loop, the bounds are evaluated once before iteration; `start`, if
present, is evaluated before `stop`. A step may be a nonzero signed i64
integer literal or a closed integer expression using unary signs and
`+`, `-`, and `*`, such as `2 * 3 - 1`. Every arithmetic operation
must fit signed i64; `-9223372036854775808` is still a valid signed
literal. The proof folds only a step that cannot evaluate a name or
call, so the evaluation order of the actual bounds is unchanged.

A standalone top-level loop with known i64 bounds can also use
`range(start, stop, step(2))` when the prior, unshadowed direct
definition can be proved to return a nonzero i64 for these closed
positional integer inputs. Its body can print scalar values or
`pass` before returning checked integer arithmetic of its formals
and literals. The call still runs once, after both bounds and even
if the range is empty; the loop uses the captured value. This
requires a closed scalar program and a fresh, non-captured target
not used in the loop's `else`. Runtime names, unproved/nested or
default/keyword calls as steps, zero, overflow, and dynamic values
remain explicitly refused (`PSA-P022`). A trailing comma is allowed.

With these spellings, and when using `continue`, the loop requires
the unshadowed builtin `range`. A `break` skips that loop's `else`;
exhaustion (including an empty range) runs it. A direct `continue`
advances to the next iteration without suppressing `else`. The step
argument is still unsupported for range values and comprehensions.
A range-loop `continue` across `try` or `with` remains outside the subset.

A direct range loop in the module or an ordinary function can keep
its plain i64 target for a following straight-line scalar read
(`print(i)`, `last = i`, or `return i`). This also covers checked
negation and `+`, `-`, `*` with the target and only i64 literals,
such as `print(i + 1)`. The arithmetic operands cannot contain calls,
other names or binding expressions. For a fresh target the
signed literal bounds and proved constant step must guarantee an
iteration. An established i64 binding is reused for these proved
ranges and stays unchanged if the range is empty, including a read
in the loop's `else`. A first read after an empty or unproved range
does not get a default value. This is not a general binding analysis
across nested control flow, nonlocal or captured targets, computed
steps, or exception wrappers.

A direct `continue` is also supported in `for item in values:`
when `values` is a named static int or bool list and `item` is one
fresh local target. The private cursor advances before the body,
and `continue` does not suppress the loop's `else`. An in-place
append to the same list can be observed in later iterations, as
before. Rebinding, deleting or moving the iterated binding is
outside this form, as are dynamic iterables, computed iterable
expressions, unpacking targets, generator bodies and exception
wrappers. The existing scope/ownership rules for lists are unchanged.

`if`, `elif` and `while` statements accept statically known integer
conditions: zero is false and a nonzero integer is true. Bools and
dynamic conditions keep their existing behavior. A `while` integer
condition that would need setup before the loop is refused; putting
that setup in a function lets it run at each check. This does not add
static float or container truthiness.

`assert` also treats a statically known integer as false only when
it is zero, and evaluates its condition once. Its existing boolean
and dynamic boolean checks, literal message rules, and assertion
failure reporting are unchanged.

Unary `not` accepts a statically known integer and returns a bool:
`not 0` is true and `not` of a nonzero integer is false. The operand
is evaluated once at the expression site. An integer operand that
needs enclosing setup or that binds names or moves existing values
is still refused. Existing boolean and dynamic `not`, membership
`not in`, and `and`/`or` rules are unchanged.

An ordinary conditional expression `left if selector else right`
also accepts a statically known integer selector. Zero selects
`right` and nonzero selects `left`, after evaluating the selector
once. Each selected branch is evaluated at the expression site.
For this integer form the branches must have the same known scalar
type (int, float, or bool), and all three operands must be inline:
no surrounding setup, new bindings, or ownership moves. Exception-
enabled and generator contexts are outside this form. The existing
bool and dynamic selector paths and the separate whole-test
`while` rules are unchanged.

Simple statements may share a logical line separated by `;`, with one
optional final semicolon. In an existing one-line suite such as
`if ready: print(1); print(2)`, both statements stay in the suite.
A semicolon does not introduce a compound statement or an empty
statement. Dedicated import and class-body syntax is unchanged, and a
same-line statement after `return`, `break`, `continue` or `raise` is
explicitly refused rather than emitted as unreachable target code.

Function parameter and return annotations (`x: int`, `-> int`) also
remain outside the subset; PSA infers types and ownership.

An ordinary `def` with fixed parameters and a call written with a plain
name may end a nonempty argument or parameter list with one comma.
For example, `def twice(x,):` and `twice(3,)` mean the same as without
the final comma. This also works with supported defaults, named arguments
and multiline lists. Empty entries, argument unpacking, and unsupported
parameter kinds are not added by this punctuation rule. The method and
computed-call parsers and variadic or async definitions are unchanged.

For a direct call to a fixed signature whose supplied keyword arguments
change parameter order, scalar arguments are evaluated once in source
order before they are placed in parameter slots. The scope also permits
named static list borrows, which are not copied or moved, and the
existing literal defaults. Reordered effectful calls that need a list
move, other non-scalar arguments or results, or an exception wrapper
are outside this lowering. Variable argument collections and computed
callables use their existing rules. For the same fixed direct calls, a
later argument that is itself a conditional expression or a walrus is
also kept in source order, whether passed positionally or by a keyword
already in parameter order. This is not a general ordering pass for
compound expressions and does not change the while-condition rules.

In the existing direct positional i64 lowering for a later
`int(bool_expression)`, the first call to a top-level definition
can also prove a closed i64 return preceded by one unshadowed
builtin `print("literal")`.
The print remains in the called function, after the arguments;
ordinary type inference still verifies the all-i64 signature.
This proof does not cover other prefixes, bindings, defaulted
parameters, or dynamic calls.

The direct positional i64 path also keeps a later
`int(bool_expression)` in order when a fixed call merely omits
trailing i64 literal defaults and has a proved i64 result. Those
defaults are inert: binding and normal signature inference are
unchanged. It does not expand the literal-print-prefix proof or
change handling of non-integer defaults. Fixed calls with keyword
arguments (alone or mixed with positionals) use the same i64 proof
when the written operands match strictly increasing formal slots.
An omitted i64 literal can occupy any skipped slot, including
between two written operands, without adding a source evaluation.
Reordered effectful keywords still use the existing source-order
capture path. Two conversions can stay inline in a fully supplied
fixed positional i64 call when both are unshadowed `int` calls of
direct fixed functions with independently proven i64 inputs and
Bool results. Both operand calls take only signed i64 literals. A
not-yet-inferred second callee must be an ordinary local definition
returning one closed i64 comparison, optionally after one unshadowed
scalar integer `print`. Normal lowering still verifies its actual
Bool signature. Both conversions use the real Bool result at their
original argument positions. This does not expand the pair to
defaults, keywords, other result types, or operands needing setup.

A single-argument `print` of a named static `list[int]` or
`list[bool]` (including a static slice result) prints the existing
vector in order without moving or boxing it. The entry module
imports the literal-byte macros used for list punctuation directly;
programs without this static display use the same import set as
before. Negative subscripts are outside this proof.

For a sole argument such as `print(n in items)` or
`print(False not in flags)`, a named static `list[int]` or
`list[bool]` can be searched using a same-type literal or named
scalar. The needle is read once, the vector is borrowed, and the
search stops at its first equal element. An empty static slice bound
to a name has no matches. Mixed int/bool membership is legal Python,
but it is not enabled by this rule. Dynamic membership is unchanged.

The same direct test can initialize a fresh outer-scope Bool or
reassign an existing Bool, including in a loop or branch. The value
is a snapshot, not a reference to the list. This does not enable
other consumers such as arbitrary subexpressions or a new
branch-local binding. The former same-kind `in_static_list`
diagnostic fixture is now a native case, byte for byte. Its E5071
negative covers mixed types (`True in [1, 2]` via a named list);
the existing diagnostic is a subset limit, not a Python error.

## [Historical record] The v0.1 subset — as it stood at v0.1–v0.5

> This section and the two that follow it describe the subset as it
> stood in the v0.1–v0.5 era. They are **not** the current support
> surface — see "Current status — psa v1.0.0" above. At the time,
> everything not listed here was a **loud compile error**, never a
> silent fallback; that loud-refusal discipline is unchanged in
> v1.0.0.

- Top-level statements (wrapped into `main`) and `def` functions with
  positional parameters; recursion works (recursive return type must
  be `int` in v0.1).
- Types are inferred: `int` (i64), `float` (f64), `bool`, string
  literals. One type per variable; re-binding to a different type is
  an error (int → float widening on assignment is allowed).
- Integer arithmetic `+ - *`, floor division `//` and `%` with true
  Python floor semantics (via `__psa_floordiv` / `__psa_floormod`).
- `/` is Python true division and yields a float; float arithmetic
  and comparisons compute correctly.
- Comparisons `== != < <= > >=` (no chaining), `and` / `or` / `not`.
- `if` / `elif` / `else`, `while` with `break` / `continue`,
  `for i in range(...)` with one or two int bounds (no step, no
  `continue` inside `for` — use `while`), `return`, `pass`,
  augmented assignment `+= -= *=`.
- `print(...)`: ints, strings, bools (`True` / `False`), and
  multi-argument space-joined output (no bools in multi-arg print).
- `list[int]` (v0.2): list literals of ints, `xs.append(v)`, index
  read `xs[i]` (scalar elements copy out), index write `xs[i] = v`
  and `xs[i] += v`, `len(xs)`. Ownership follows SPEC-OWNERSHIP.md:
  assignment of a list **moves** it (use-after-move is a loud error
  naming both sites); a function parameter the callee only reads or
  writes through is inferred as a **borrow** (emitted as SLA
  `&Vec<i64>`, call sites pass `&name`); a parameter the callee moves
  out of is **consumed** (emitted as SLA `Vec<i64>`). Borrowed
  parameters can be re-borrowed onward but never moved, returned, or
  stored — those are loud errors (spec s7).
- `list[bool]` (v0.3): the v0.2 list machinery is element-type
  generic for scalar elements — literals, `append`, index read/write,
  `len`, and the same move/borrow inference (emitted as `Vec<bool>`,
  borrows as `&Vec<bool>`). Element types must agree within one
  literal; mixed literals are a loud error. Elements are still
  scalars only: string elements are heap values and stay a loud
  error, as does the empty list literal (its element type cannot be
  inferred). `list[float]` is implemented in the emitter but
  **blocked** by upstream defect (xxiv) below: it is a loud error
  until the `Vec<f64>` miscompilation is fixed.

- D0 (v0.4, the v1 charter's frontend batch): `**` (int ** int with
  a literal exponent is exact integer power; a negative literal
  exponent or any float operand goes through sa_std `sa_math_pow`;
  a non-literal int exponent is a loud error — its Python result
  type depends on the exponent's sign), bitwise `& | ^ ~ << >>`,
  chained comparisons (`a < b < c`), conditional expressions
  (`x if c else y`, nestable), and f-strings as
  the sole `print()` argument (interpolated ints and string
  literals; at most one bool interpolation; format specs and
  conversions are loud errors; an f-string anywhere else is a loud
  error until the D2 string runtime). All augmented-assignment
  forms (`//=`, `**=`, `&=`, ...) work through the same operators.
  `examples/d0.psa` runs end-to-end and its output matches CPython
  byte for byte. A chain with a computed middle operand, such as
  `0 < measure() <= 10`, evaluates each operand once from left to right
  and skips later operands after a false link. In this path, operands
  must all be known ints, all known floats, or all known bools (only
  `==` and `!=` for bools). Dynamic or mixed-type operands, identity
  and membership links, setup that needs an enclosing statement,
  name-binding/ownership moves, and exception-wrapper contexts remain
  outside this path; the older lowering for duplicable middles stays.
  A whole `while` test can be a conditional expression
  (`while (value if test else 0):`). The selector must be a known
  bool, and both branches must be known ints or both known bools.
  The selector and chosen branch run on every condition check,
  including the last false check. Nested choices within that form
  follow the same rules. Dynamic/mixed branches, statement setup,
  ownership moves and exception wrappers are not supported here;
  a conditional buried in another kind of whole-loop test is also
  still outside this form.

- D1 (v0.5, the scalar dynamic layer): a variable or function whose
  type cannot be pinned to one scalar — mixed return branches, a
  conditional expression with mixed scalar branches, a `None`
  return next to a value return — becomes **dynamic**: its value is
  a tagged `PsaVal` (int / float / bool / None) and operations
  dispatch through a small runtime with Python semantics (true
  division always float, floor division/modulo follow Python sign
  rules, cross-kind numeric comparison, operand-returning
  short-circuit `and`/`or`, truthiness). Static and dynamic values
  coexist per-variable: static values box at dynamic boundaries,
  dynamic values unbox at static boundaries with a runtime kind
  check (a failed unbox is a loud panic, psa's TypeError surface —
  the static boundary is deliberately stricter than CPython).
  A dynamic value prints on its own line (int/bool/None; a float
  dynamic print is blocked by defect (xxiii) below and panics
  loudly rather than display a wrong value). A variable's type is
  still pinned by its first binding: a statically inferred variable
  cannot become dynamic later (loud error). Heap kinds (str/list/
  dict values as dynamic citizens) are D2. `examples/dyn1.psa`
  matches CPython byte for byte; the dynamic-style bench
  `bench/dynsum.psa` (10^6 dynamic additions) runs 0.12s vs
  CPython's 0.27s (best of 3).

## [Historical record] Known upstream defects (found 2026-11-25, each blocks one feature)

> Status update (2026-11-26): (xxiii) is still open — float printing
> remains refused, temporarily, and flips when the upstream fix
> lands. (xxiv) is still registered. (xxv) was specific to the Rust
> build-exe route described below; on the current text route, string
> bindings landed with D2 as dynamic strings and the blanket refusal
> was withdrawn, while the string surface's remaining shapes stay
> registered as a gap. (xxvii) concerns the SAB lowering, a route
> that is now sealed and unused for builds or acceptance. Two
> further gaps were registered after this section was written:
> (xxxiv) HashMap by-value insert storing a dangling pointer
> (localised; fix in progress, task 166) and (xxxviii) the psa
> parser rejecting multi-line literals (implicit line joining
> unimplemented).

**(xxiii) f64 display.** The Rust `sla` **build-exe** route prints
f64 values through `println("{}", x)` with the fraction truncated:
`7.0 / 2.0` prints `3.0000000000`. The value itself is correct —
comparisons in the same executable confirm `z == 3.5` — and the Zig
route prints `3.5` correctly; only f64 display on this route is
wrong. Until that is fixed upstream, **psa refuses to print a
float** (loud error) rather than emit a program that displays a
wrong value. Scalar float computation and comparison are unaffected
and supported.

**(xxiv) `Vec<f64>` element access.** Hand-written SLA probes
independent of psa (push / index-write / index-read / equality over
`Vec<f64>`, with a `Vec<i64>` control passing) fail on **both**
routes: literal and variable pushes read back wrong on the Rust
route and the Zig route alike; index assignment `ys[0] = 2.25`
reads back correctly on the Rust route only. The SA-level `Vec`
storage is byte-typed, so both frontends' `Vec<f64>` element
lowerings are implicated. Until this is fixed upstream, **psa
refuses `list[float]`** (loud error) rather than emit silently
wrong programs. `list[int]` and `list[bool]` are unaffected.

**(xxv) String bindings.** On the Rust `sla` **build-exe** route a
string value cannot be held in a variable at all: an inferred
`let s = "world"` fails SAB lowering with
`UnsupportedSabDirectFeature: string literal let binding`, an
explicitly annotated `let s: &str = "world"` fails the type checker
(`expected borrow, actual raw_ptr`), and a `format(...)` String
cannot be printed either. The same shapes work inside `@test`
bodies via the `sla test` route (see the upstream corpus minim), so
this is specific to the build-exe lowering path. Until it is fixed
upstream, **psa refuses to bind, pass, or return a string value**
(loud error); string literals used directly in `print()` work, as
before. This also blocks string branches of conditional
expressions and string-value interpolation in f-strings.

**(xxvi) Self-referential call assignment (worked around in psa).**
The direct shape `x = f(x, ...)` — including the helper calls that
`//`, `%`, and `**` lower to — leaves a live register at function
exit (`MemoryLeak`, trap 1012) in the Rust build-exe lowering.
psa routes such values through a fresh temp before assigning
(`let t = f(x, ...); x = t;`), which lowers cleanly; the upstream
direct shape is still defective.

**(xxvii) Aggregate assignment and block-scoped locals in the SAB
lowering (worked around in psa).** Hand-written SLA probes
independent of psa (q1–q29, `@derive(copy)` struct and tuple)
establish four shapes on the Rust build-exe route: (a) a plain
`let t = v;` *moves* a Copy struct (the checker honours the
derive, `gen_assign` does not — the same missing-metadata family
as task 161 item ②); (b) *any* reassignment of an aggregate
variable — straight-line or in branches — traps
`RegisterRedefinition` (1006): every aggregate assignment is
emitted as a fresh register definition; (c) a block-scoped local
bound to a call result — scalar or aggregate, consumed or not —
is never retired and traps `MemoryLeak` (1012) at function exit;
(d) a through-borrow field-write setter leaks its borrow
parameter at function exit. psa's dynamic layer therefore never
reassigns a `PsaVal`: stores go through a non-Copy stage struct
whose scalar fields are copied into the destination and which is
then moved into a void sink (`__psa_stage_of`/`__psa_drop_stage`,
probe q28), and dynamic bindings first materialised inside a
block are hoisted to the function prologue. The upstream shapes
remain defective; a fix there would let psa simplify back to
plain assignments.

## [Historical record] Explicitly not in v0.1 (all loud errors)

Classes, attribute access, dicts/sets, lists of non-scalar elements
(strings, nested lists), string operations and comparisons,
string variables (blocked by (xxv) above), f-strings outside
`print()`, f-string format specs and conversions,
keyword arguments, defaults, annotations, imports, exceptions,
generators, first-class functions, type-changing re-binding,
`continue` in `for`, non-`range` iteration, float `//` / `%`,
printing a whole list.

> **This list is historical.** As of v1.0.0 most of it — classes,
> attribute access, dicts/sets, nested and heterogeneous lists,
> string operations, keyword arguments, defaults, imports,
> exceptions, generators, first-class functions, non-`range`
> iteration, printing a whole list (list repr) — is **supported**
> and batch-verified (see "Current status" above and
> `SYNTAX-CENSUS.md`). Reading this section as the current support
> surface inverts the facts.

Per the SA-Py whitepaper the dynamic face is a tagged-value
runtime; D1 (v0.5) landed its scalar layer (see the D1 bullet
above and DYNAMIC-DESIGN.md). Heap kinds are D2.
