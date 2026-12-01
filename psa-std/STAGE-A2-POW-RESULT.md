# psa Stage A2 — static-pow family probe + source-map finish restructure

Branch `tails` — **not pushed**. Toolchain: rustup stable cargo
**1.100.0**, RUSTC pinned to the same toolchain
(`RUSTUP_HOME=/home/ctyun/.rustup`, `CARGO_HOME=/home/ctyun/.cargo`),
as Stage A. Pre-fix binary = `tails` at `419fb61`.

## FIX 1 — static-int `**` overflow: family probe, STOP (no code change)

Stage A §3(c) found static `2 ** 100` prints `0` (wrapping i64
`__psa_ipow`). The brief required establishing the whole static
family's overflow semantics before touching `**`.

### Lowering facts (emit.rs, pre-fix)

- Static `+` / `-` / `*` on `Ty::Int` emit **bare SLA operators**
  (`(x + 1)`, `(x - 1)`, `(x * x)` in `emit_binop`) — no checked
  helper, no panic path.
- Static `**` (literal non-negative exponent) emits `__psa_ipow`,
  a plain wrapping multiply loop.
- Only `//` and `%` guard overflow: `__psa_floordiv` panics
  `77080` on `INT_MIN / -1` (and `/` by zero traps natively).
- The **dynamic** path is the opposite: `__psa_ipow2` checks each
  multiply and promotes to `__psa_big_pow` (tag-17 bigint), and
  dyn `+`/`-`/`*` promote the same way.

### Probes (emit + `sa build-exe` + run, pre-fix binary; env as
Stage A §3: cwd `/content/lxxii-fix/sa_plugin_sla`, PATH prefixed
`/tools/zig`, `SA_PLUGIN_DEV=1`, sa
`/media/vdb/r3base-008e66ff/zig-out/bin/sa`; all builds rc=0)

| probe | psa (pre-fix) | CPython |
|---|---|---|
| `x = 9223372036854775807; y = x + 1` | `-9223372036854775808` | `9223372036854775808` |
| `print(9223372036854775807 + 1)` (literal) | `-9223372036854775808` | `9223372036854775808` |
| `x = -9223372036854775807 - 1; y = x - 1` | `9223372036854775807` | `-9223372036854775809` |
| `print(-9223372036854775807 - 1 - 1)` (literal) | `9223372036854775807` | `-9223372036854775809` |
| `x = 3037000500; y = x * x` | `-9223372036709301616` | `9223372037000250000` |
| `print(3037000500 * 3037000500)` (literal) | `-9223372036709301616` | `9223372037000250000` |
| `print(2 ** 100)` | `0` | `1267650600228229401496703205376` |
| `print(2 ** 62)` (in range) | `4611686018427387904` | identical |
| `b = int("3"); print(b ** 40)` (runtime base) | `-6289078614652622815` | `12157665459056928801` |
| `print(int("99999999999999999999") ** 2)` (bigint) | `9999999999999999999800000000000000000001` | identical |

### Verdict

**The whole static Int family wraps silently on i64 overflow** —
`+`, `-`, `*` exactly like `**`, for literal and runtime operands
alike. `**` is therefore *consistent* with its family; per the
brief's stop rule it was **not** fixed alone, and no FIX 1 commit
exists. This is a family-level semantics ruling for the parent:

- (i) accept wrap as the documented subset semantics of static
  Int (status quo, zero cost, CPython-divergent);
- (ii) family-wide panic-on-overflow: checked `+`/`-`/`*` helpers
  + a checked `__psa_ipow`, all panicking `77080` (the existing
  OverflowError code, as `__psa_floordiv` already does);
- (iii) family-wide promotion to bigint — requires static Int
  results to escape into Dyn/tag-17, contradicting the static
  i64 design; the Dyn face already provides it.

The true bigint path (tag-17) is verified working above.

## FIX 2 — source-map finish phase restructure (commit `23b3740`)

### Component profile, pre-fix (in-process, per emit, ~180 KB
generated text; instrumented scratch build, 3 runs × 4 files)

| component | cost |
|---|---|
| `assert_full_coverage` (text scan + range re-marking) | 0.16–0.26 ms |
| `finish`: sort + remap (cloned every segment) | 0.005–0.05 ms |
| `finish`: `build_indexes` | 0.01–0.13 ms |
| `finish`: `sha256_hex` (full-input copy + compression) | 1.1–1.55 ms |
| `finish`: `lines().count()` rescan | 0.17–0.22 ms |
| **assert + finish total** | **≈ 1.5–2.1 ms** |

### What changed (`srcmap.rs`, `emit.rs`; +232/−89)

- **Incremental coverage**: `SegmentWriter` now maintains a
  `covered` bitmap, marked at record time with each segment's
  final (rebased) range on every append path (`push_line`,
  `push_raw`, `push_std_splice`, `append_writer`,
  `append_chunk`). `SourceMap::assert_full_coverage_tracked`
  verifies the proof: bitmap length against the writer's tracked
  line count (two independent counters — the bitmap grows only
  through segment ranges), every segment in range, no holes.
  Any disagreement falls back to the classic full scan, and both
  paths produce byte-identical error diagnostics (shared error
  constructors). The assert is not deleted, not debug-only, and
  runs on every emission as before.
- **`finish_with_lines`**: the line total verified by the tracked
  assert is passed through, eliminating the `lines().count()`
  rescan (and the assert's own text scan). `finish()` keeps its
  old signature/contract for other callers.
- **Move-based sort remap**: the permutation is applied by moving
  segments out of `Option` slots instead of cloning each one.
- **Streaming `sha256_hex`**: full blocks compress straight from
  the input; only the padded tail (≤128 B) is materialised. The
  old form copied the entire input into a padded `Vec` first.
  Compression math untouched.

### Verification

- **Byte-identical output**: all 65 emit-ok corpus files —
  emitted `.sla` *and* `.psa-map.json` byte-identical to the
  pre-fix binary (same invocation, `--map-out`); emit name set
  identical (65 ok / same 8 rejects: `reject_chain_call`,
  `reject_d3_missing_arg`, `reject_d3_multi_value`,
  `reject_d3_nonliteral_default`, `reject_d3_unknown_kwarg`,
  `reject_dyn_rebind`, `reject_powexp`, `reject_use_after_move`).
- **Tracked-assert equivalence** (scratch-only unit tests, not
  committed): hole and out-of-range cases produce error strings
  identical to the classic assert; bitmap/total mismatch falls
  back with the classic verdict and the text-derived total.
  Instrumented run over all 73 corpus files: **0 fallbacks** —
  the fast path engaged everywhere.
- **Component profile, post-fix**: `assert_full_coverage_tracked`
  **≈ 3–4 µs** (was 160–260 µs); `finish_with_lines` ≈ 0.87 ms
  (d0, 82 segments) / 1.22–1.59 ms (json1, 463 segments, larger
  text) — now dominated by the SHA-256 itself.
- **Emit timing** (Stage A method: 65 emit-ok files, per-file
  single process, back-to-back alternating passes, medians of
  3 passes): pre-fix **4.87 / 4.76 / 4.78 ms** → fixed
  **4.18 / 4.15 / 4.03 ms** (≈ −0.68 ms, −14%; finish phase
  itself cut ≈ 45–55%). Absolute medians are below Stage A's
  5.99/6.26 because the box was less loaded in this session;
  the comparison is same-session back-to-back.
- `cargo test`: **17 passed, 0 failed**. `check_panic_codes.py`:
  **PASS**.

### Remaining floor

The finish phase is now ≈ 0.9–1.2 ms, of which ~0.9–1.05 ms is
the SHA-256 compression of the ~180 KB generated text
(~189 MB/s scalar on this box, measured standalone; a
ring-buffer schedule variant measured 167 MB/s and was **not**
adopted). Squeezing further means not hashing the full text or
not building the map on the discarded-map `emit` path — a
contract change outside this fix's scope; the coverage red line
stays on every emission.
