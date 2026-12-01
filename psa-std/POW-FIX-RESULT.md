# psa static-Int overflow fix — B_panic ruling (R1964)

Branch `tails` — **not pushed**. Implementation on top of
`bf33395` (Stage B). Toolchain: rustup stable cargo 1.100.0
(`RUSTUP_HOME=/home/ctyun/.rustup`, `CARGO_HOME=/home/ctyun/.cargo`).
Pre-fix binary = `tails` at `bf33395`; bench env for every
`sa build-exe` as in STAGE-B-RESULT (cwd
`/content/lxxii-fix/sa_plugin_sla`, PATH prefixed `/tools/zig`,
`SA_PLUGIN_DEV=1`, sa `/media/vdb/r3base-008e66ff/zig-out/bin/sa`),
single timing per program.

## Ruling recap

STAGE-A2-POW-RESULT's family probe showed the whole static Int
family (+, -, *, **) wraps silently on i64 overflow. The panel
ruled **B_panic** (Jev 1.0 + hydrogen 0.90, confirmed 9–1 in
R1964): family-wide checked arithmetic panicking the existing
OverflowError code **77080** — the code `__psa_floordiv`
already uses for `INT_MIN / -1`. Dyn (promotes to bigint) and
the tag-17 bigint path are unchanged.

## What changed (`crates/psa-cli/src/emit.rs` only)

- **Checked helpers in the runtime module** (Stage B sibling
  `psa_runtime.sla`), gated on new `used_iadd` / `used_isub` /
  `used_imul` flags, in the `__psa_floordiv` string style:
  - `__psa_iadd` / `__psa_isub`: boundary comparisons against
    `MAX - b` / `MIN - b` (resp. swapped), panic 77080.
  - `__psa_imul`: the `__psa_ipow2` idiom — `-1 x INT_MIN`
    corners panic-checked first (so the check division cannot
    trap), then the wrapped product divided back
    (`r / a != b` → panic 77080).
  - `__psa_imul` is emitted whenever any of the three is used,
    and also whenever `__psa_ipow` is (the pow loop needs it).
- **`__psa_ipow` is now checked**: every multiply goes through
  `__psa_imul`, and the base is squared only when exponent bits
  remain (mirrors `__psa_ipow2`). The old loop's final square
  was discarded; checking it would falsely panic on in-range
  results such as `2 ** 62`.
- **`emit_binop`**: static `(Int, Int)` `+` / `-` / `*` emit
  `__psa_iadd` / `__psa_isub` / `__psa_imul` calls instead of
  the bare operators. Float arms and the dynamic face
  (`emit_dyn_binop`) are untouched.
- **Unary `-` on Int** (the `-` arm of the family): now
  `__psa_isub(0, x)` instead of `-(x)` — negating `INT_MIN`
  panics 77080 instead of wrapping to itself.
- **Temp-staging consistency**: `expr_has_call` now counts
  `+` / `-` / `*` among the helper-lowering ops (its documented
  contract already allows the over-approximation for float
  operands), and `AugAssign`'s `needs_temp` gains the precise
  clause `existing == Int && op in {+, -, *}` — a helper call
  that mentions its target is the register-leak shape of
  defect (xxvi), exactly why `//`, `%`, `**` were already
  temp-routed. `+=` / `-=` / `*=` therefore inherit the fix
  through `emit_binop` + this clause.
- **Constant folding**: the emitter does not fold literal
  arithmetic — a literal expression is emitted as runtime code
  (evidence: `print(9223372036854775807 + 1)` emits
  `__psa_iadd(9223372036854775807, 1)`), so overflowing literal
  forms are caught by the runtime check, as the literal probes
  below show. No silent fold-to-wrapped-value exists.
- **77080 registration**: already present
  (`panic_codes.rs` rule `int-overflow`, `PANIC-CODES.json`
  key 77080, from the `//` / `%` guards); no table change.
  `check_panic_codes.py`: **PASS** (122 keys, 114 active).

## Fail-before / after (emit + build-exe + run, both binaries)

| probe | before (`bf33395`) | after | CPython |
|---|---|---|---|
| `x = INT_MAX; y = x + 1` | `-9223372036854775808` | **panic 77080** (rc 152) | 9223372036854775808 |
| `print(INT_MAX + 1)` (literal) | `-9223372036854775808` | **panic 77080** | 9223372036854775808 |
| `x = INT_MIN; y = x - 1` | `9223372036854775807` | **panic 77080** | -9223372036854775809 |
| `print(INT_MIN - 1)` (literal) | `9223372036854775807` | **panic 77080** | -9223372036854775809 |
| `x = 3037000500; y = x * x` | `-9223372036709301616` | **panic 77080** | 9223372037000250000 |
| `print(3037000500 * 3037000500)` (literal) | `-9223372036709301616` | **panic 77080** | 9223372037000250000 |
| `print(2 ** 100)` | `0` | **panic 77080** | 1267650600228229401496703205376 |
| `print(2 ** 62)` (in range) | `4611686018427387904` | `4611686018427387904` | identical |
| `b = int("3"); print(b ** 40)` (runtime base) | `-6289078614652622815` | **panic 77080** | 12157665459056928801 |
| `print(int("99999999999999999999") ** 2)` (bigint) | exact 40-digit | exact 40-digit (unchanged) | identical |
| `x = INT_MAX; x += 1` | `-9223372036854775808` | **panic 77080** | — |
| `x = 3037000500; x *= x` | `-9223372036709301616` | **panic 77080** | — |
| `x = INT_MIN; print(-x)` | `-9223372036854775808` | **panic 77080** | 9223372036854775808 |
| in-range sanity (`(40+2)*3-5`, `2 ** 10`) | `121` / `1024` | `121` / `1024` | identical |

Every panic case: run rc = 152, stdout empty, stderr
`PANIC: code=77080`.

## Corpus (73 files, /media/vdb/psa-bench/corpus)

- **Emit name set identical**: 65 ok / the same 8 `reject_*`
  failures; the 8 reject diagnostics are byte-identical
  before/after (after path normalisation).
- **End-to-end** (emit + build-exe + run, both binaries):
  cross-bench 6 — stdout identical before/after and equal to
  the CROSS-psa.md recordings (fib_rec 6765, loop_sum
  5000050000, nested_loop 120000, sort_bubble 3299003,
  string_build 2000/95000, map_count 8/20). Corpus 9
  (fib, loop, d0, comp1, bigint1, dyn1, class1, json1,
  overflow1) — stdout identical before/after for 8;
  `overflow1` still prints `9223372036854775808` via the Dyn
  promotion path (Dyn unchanged, as required).
- **One deliberate difference — `d0`, a pre-existing bug this
  fix repairs**: line 2, `print(2 ** -1 == 0.5)`, printed
  `False` before and `True` after; CPython prints `True`, and
  d0's full after-stdout is byte-identical to CPython's output
  for the file (before: not). Mechanism: the negative-literal
  exponent was emitted as the bare form
  `sa_math_pow(2 as f64, -(1) as f64)`; the bare `-(...)` in
  that cast position mis-lowered (minimal probe
  `print(2 ** -1)`: before exe prints `1.0`, after exe prints
  `0.5`) — the same SLA unary-negation lowering quirk
  `emit.rs`'s Float arm already documents and works around by
  multiplying by -1.0. The exponent now arrives as
  `__psa_isub(0, 1) as f64`, which evaluates exactly. The
  negative-exponent / float-pow route itself (sa_math_pow) is
  unchanged, per scope.

## Tests

- `cargo test -p psa-cli`: **26 passed, 0 failed** (21 baseline
  + 5 new `pow_fix_tests` in emit.rs pinning the lowering:
  add/mul → checked helpers + runtime text with panic 77080,
  pow → `__psa_ipow` multiplying through `__psa_imul`,
  sub/unary-neg → `__psa_isub`, float add stays bare with no
  helper pulled in).
- `python3 psa-std/check_panic_codes.py`: **PASS**.

## Timing (single timings; same-session back-to-back)

- **Emit**: 65 emit-ok corpus files, per-file single process,
  3 alternating passes, medians per pass — before
  3.54 / 3.74 / 3.68 ms, after 3.62 / 3.73 / 3.52 ms. No
  regression beyond noise.
- **Build-exe spot check, fib_rec**: 12,158 ms before →
  12,033 ms after (the Stage B ~12 s class, as expected).
- **Runtime cost of checked arithmetic**: `loop_sum`
  (100,001 checked `+=` in a range loop) run time
  4.8 ms before → 4.8 ms after, single timing — the checked
  adds are below this measurement's ~5 ms process-startup
  floor; no run-time regression is observable at this scale.
  Its stdout (5000050000) is unchanged.

## Scope notes

- Internal emitter counters (`idx + 1` loop increments in
  comprehension / for / genexp lowering) are handwritten SLA
  in the emitter, not user arithmetic, and are untouched.
- `~x` (BitNot) is untouched: `-x - 1` cannot overflow.
- Static `**` still requires a literal exponent (non-literal
  stays refused on the static face, dynamic operands go
  through `__psa_dyn_pow`); negative literal exponents still
  route to `sa_math_pow` (float), as before.
