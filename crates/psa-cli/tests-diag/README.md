# tests-diag — structured-diagnostics contrast tests

Acceptance suite for the psa clear-error-feedback goal
(design: psa-std/ERROR-FORMAT-DESIGN.md). Batch 1 pinned the
diagnostic registry (diag_registry.rs), the `--error-format`
renderings (diag.rs) and the panic-code table (panic_codes.rs /
psa-std/PANIC-CODES.json) so refactors cannot silently renumber,
drop or reword a diagnostic. Batch 2 (2026-12-01) extended the
pins to every existing negative example: the bench corpus
rejects, the psa-std/e2e runtime negative, and the static
overflow class, and strengthened every compile-time check to
assert the hint and the exact sites (line + role).

## Run

```sh
cargo build --release -p psa-cli
PSA=$PWD/target/release/psa crates/psa-cli/tests-diag/run_tests.sh
python3 crates/psa-cli/tests-diag/check_panic_table.py .
PSA=$PWD/target/release/psa python3 crates/psa-cli/tests-diag/audit_registry.py examples/reject_*.psa
```

## What is covered

- `cases.txt`: each row names a negative case in `cases/neg_*.psa`
  that must be rejected by `psa emit` with exactly that code
  in text AND JSON form. The JSON form is checked against the
  design §4.2 schema (code / rule / kind / non-empty sites
  with line+role / message) plus, since batch 2, a non-empty
  hint and the exact pinned site list from the cases.txt
  site-spec column (multi-site cases such as use-after-move
  pin both sites with their roles, in order); the text form
  must carry a `hint:` line. A legal twin `cases/ok_*.psa`
  must emit cleanly (rc=0, empty stderr) in both formats.
  Computed comparison chains pin P054 for identity/membership,
  E2080 for unsupported operand types, E2081 for setup or ownership
  constraints, and E2082 for exception wrappers. The historical
  `reject_chain_call.psa` is now a legal scalar comparison.
  The builtin cases distinguish `abs()` arity, keywords and operand
  type, and a stepped `range()` in value position. Their JSON sites
  point to the call. A one- or two-argument range can now be bound
  to a name; the old PSA-E5064 remains inspectable with `psa explain`
  as a retired code, not a rule for binding range values.
  The list builtin and `zip()` cases distinguish invalid PSA
  arity from static operands; those limits describe PSA, not CPython.
  The `datetime` case contrasts an unavailable module function with
  the supported `datetime.date_new(...)` entry point.
  The E2067–E2071 cases pin non-bool condition diagnostics for a
  match guard, comprehension filter, `if`, `elif`, `while`, and
  conditional expression. When the condition has a source span,
  the error points to its operand (including to the actual `elif`
  line); existing span-less fixtures pin the statement fallback.
  Static integer assertions use the same nonzero test; the E2034
  fixture keeps a static float outside this subset, and the existing
  literal-message diagnostic remains P046.
  Static integer `not` accepts inline values, retains E2051
  for unsupported operand types, and uses E2088 when evaluating
  an integer operand would need setup, binding or ownership
  movement outside the expression.
  An ordinary conditional expression can use an inline statically
  known integer selector; E2071 still pins unsupported selector
  types and E2089 pins the new scalar/staging/scope boundaries.
  The whole-test while selector policy still uses E5067.
  Integer `and`/`or` select and return a known i64 operand lazily.
  E2059 retains the static mixed-type refusal. E2090 guards external
  setup (including closure hoists and staged siblings), bindings,
  ownership moves, exception-enabled or generator contexts, and
  embedding the new form directly in multi-argument or formatted print.
  E2091 covers a known i64 arithmetic RHS with a bool conditional
  whose selector/branches cannot be kept inline. The contrast cases
  cover staged conversions, bindings, captured setup and ownership
  movement; the separately evaluated legal operands preserve order.
  The direct positional bool projection checks the proved i64 formals
  and expected result after normal inference as well. E6014 is a
  compiler-invariant failure, not a new refusal for an ordinary source
  outside the closed-return proof.
  Trailing omitted i64 literals do not block that proof. The default
  contrasts preserve nonliteral, wrong positional count, missing or
  duplicate argument, and incompatible inferred signature diagnostics.
  Fixed fully named and mixed calls can use the same proof if their
  source slot plan is strictly increasing and each skipped slot holds
  an inert i64 literal. A nonliteral default in any omitted slot still
  reports E2053; unknown names, duplicate positional bindings, missing
  required parameters and incompatible signatures retain their checks.
  The paired conversion proof is limited to two inline Bool payloads
  with the same verified fixed signature and literal i64 inputs.
  Outer arity, Bool-callee arity, the int base policy, and earlier
  inferred types keep their existing diagnostics.
  Standalone primitive annotations are metadata-only within a closed
  direct program. P071 pins forward, quoted, union and effectful
  annotation expressions; P072 pins rebinding, import, nested scope,
  callable escape and both function and module reflection.
  The whole-test scalar `while` conditional cases preserve E5067
  for unsupported selector/branch types, setup, ownership moves,
  exception wrappers and embedded-only conditionals, plus E5093
  for the existing restriction on nested assignment expressions.
  For-each `continue` tests pin P019 for unsupported syntax or a
  transfer across a wrapper, E2083 for dynamic iterables, E2084
  for exception or generator wrappers, and E2085 for invalid
  loop-target or source-list binding/ownership. The legal twins
  use supported named static lists or guard the body without a
  control transfer.
  Closed integer range-step tests pin P022 for a zero or unsafe proof
  (including overflow of an intermediate result), and for names,
  operators/types outside the closed arithmetic subset and calls
  outside the proved top-level direct-step subset. The direct-call
  contrasts also pin zero, overflow, name/keyword input, rebinding,
  and an observable loop target in `else`. The established
  literal-step shadowed-builtin contrast still uses E2075.
  The plain range-target scope contrasts pin E1021 at the actual
  read when the empty/unproved loop can leave it unbound. They also
  keep non-top-level lookup and shadowed iterator cases outside the
  narrow literal-range binding proof.
  The arithmetic read contrasts preserve E1021 for empty or unknown
  iteration and for operations with other names or effectful operands.
  Grouped fixed-arity unpack tests distinguish non-flat targets
  (P068), an unproved RHS shape (P069), a count mismatch (P070),
  unsupported scopes (E2086), and failures of scalar staging or
  matching binding types (E2087).
  The bare trailing-target-comma form uses the same checks; a
  doubled target comma remains P050.
  A final RHS comma with bare multiple targets uses the same
  fixed arity. Holes, doubled RHS commas, and chains ending
  in a comma remain P062.
  Nested literal unpack also pins the arity of each group (P070),
  requires actual tuple/list syntax (P069), and keeps non-name
  nested targets unsupported (P068).
- `desugar_cases.txt`: the closure-conversion (desugar-stage)
  negatives — the E5077..E5081 parameter/scope rejections plus
  the E5082..E5086, E5088..E5090 closure-slice rejections
  (nested generator capture, match-pattern cell capture, del on
  a captured variable, method call on a captured variable in a
  while condition, closure value with defaults, bytes() of a
  typed value, walrus rebinding a comprehension variable,
  f-string field of an unformattable type) and the PSA-E5003
  function-value rejection (function value with defaults).
  PSA-E5087 has no
  case: it is retired as unreachable (KNOWN-GAPS.md). PSA-E5091
  has no case either: no user source is known to reach its
  check (KNOWN-GAPS.md); the mapping is pinned by a unit test
  instead. PSA-E1028 has no case either: it is retired as
  unreachable (KNOWN-GAPS.md); re-binding a name is legal, and
  the three shapes are pinned as clean emits
  (ok_e1028_rebind*.psa); the retirement is pinned by an explain
  row. Each row
  pins the code and the exact site (line + role, column where
  known) with the same text+JSON assertions as cases.txt, and
  each has a legal twin.
- `corpus_cases.txt` (batch 2): the bench corpus'
  compile-time rejects (PSA_CORPUS, default
  /media/vdb/psa-bench/corpus; section skipped with a note
  when the corpus is absent) pinned against the corpus files
  themselves with the same text+JSON assertions, plus the
  historical reject_* names re-judged legal pinned as clean emits.
- `runtime_cases.txt` (batch 2): runtime negatives pinned at
  the design §7.2 fallback level — emit succeeds, the emitted
  program / runtime module carries panic(<code>) at the
  checked path, and `psa explain <code>` renders the frozen
  rule and summary. Covers exc2_uncaught (77100),
  psa-std/e2e/t_argparse_bad (77161, emit-level pin only --
  it never calls parse_args), cases/rt_argparse_noargs.psa
  (77161 live) and the static int overflow class (77080,
  cases/rt_static_overflow.psa). With PSA_E2E=1 the outcome
  column is also asserted end-to-end through the bench host
  (e2e_build.sh): panic rows must fail with a
  PANIC: code=<code> line on stderr; overflow1.psa is
  pinned as a clean run printing 9223372036854775808 --
  dynamic overflow promotes to bigint since the B_panic
  ruling, so the file is a positive case now (KNOWN-GAPS.md).
- Host level: a missing input file must yield PSA-H002 in both
  formats (JSON sites may be empty — see KNOWN-GAPS.md).
- `explain_cases.txt`: `psa explain` for panic codes 77069,
  77040, 77100, 77083, 77161, 77080 and compile codes
  PSA-E1001, PSA-E1016 — text form must carry the summary,
  JSON form the frozen rule name and code; unknown code 99999
  must fail loudly.
- `check_panic_table.py`: the design §5.1 discipline — every
  panic code emitted in psa-std/*.sla or the psa-cli sources is
  a PANIC-CODES.json key, and every non-reserved key is emitted
  somewhere.
- `audit_registry.py`: coverage report over arbitrary negative
  corpora; flags any diagnostic landing on a fallback code
  (PSA-L900 / P900 / E9000).

Known gaps the suite deliberately does NOT pin yet are recorded
in KNOWN-GAPS.md (the end-to-end on-site panic-code assertion
awaits a runnable host harness in this tree — the runtime pins
sit at the §7.2 fallback level). The sites wording tension is
resolved (design §4.3, 2026-12-05).
