# psa Stage A prelude gate — result report

Branch `tails`, commit `fa23999` (code) — **not pushed**.
Toolchain: rustup stable cargo **1.100.0**, RUSTC pinned to the same
toolchain (`RUSTUP_HOME=/home/ctyun/.rustup`, `CARGO_HOME=/home/ctyun/.cargo`).
Diagnosis: `/media/vdb/psa-bench/DIAG-prelude.md` (§6).

## Headline

Static programs shrink **193,170 → 177,875 B (−15,295 B, −7.9%)**.
Build-exe saves **0.5–2.1 s** per program. All acceptance gates pass.
The ~92 KB figure in the diagnosis is **not** achievable by gating:
only 15,295 B of the prelude is gateable; the rest is referenced by
always-emitted machinery (blockers in §4). The structural tier
(import the runtime as a module) remains the real build-exe lever.

## 1. What changed (`crates/psa-cli/src/emit.rs`, +230/−190)

- `BIG_RUNTIME` split: always part + `BIG_DYN_RUNTIME` (**16 fns,
  12,521 B**), emitted only when the program provably contains a
  Dyn-typed value. The condition is a snapshot `let dyn_seen =
  em.used_dyn;` taken **before** the forcing block (~line 953) that
  sets `used_dyn` for the 9 synthesized builtin exception classes —
  at that point emission is complete, so the flag was set only by
  genuine Dyn constructs. A syntactic scan was not used; the
  emitter's own type information decides.
- `D6_EXC_RUNTIME` split: `D6_EXC_CORE` (**61 fns, always** — the
  f-string formatting suite ~40 fns, repr, file helpers, exception
  construction) + `D6_EXC_RUNTIME` (**4 fns, 2,428 B** — the
  pending-exception slot accessors `__psa_exc_check/get/store/tag`),
  emitted only when `em.program_exc` (try/raise/with anywhere;
  `stmts_use_exc` already covers all functions and `prog.top`).
- Push site (~line 1185): DYN, BIG, `if dyn_seen` BIG_DYN,
  D6_EXC_CORE, `if em.program_exc` D6_EXC_RUNTIME.
- `Cargo.lock`: psa-cli 0.1.0 → 1.0.0 (matches `Cargo.toml` since
  37d0fb6; the lockfile simply had never been regenerated).

## 2. Fail-before / fail-after sizes (emitted .sla bytes)

| program | before | after | delta | gates in after |
|---|---|---|---|---|
| (empty file) | 193,170 | 177,875 | −15,295 | both off |
| `x = 1 + 2` | 193,218 | 177,923 | −15,295 | both off |
| fib_rec (cross) | 193,329 | 178,034 | −15,295 | both off |
| classprobe (class, no try) | 197,236 | 194,469 | −2,767 | BIG_DYN on, D6 slots off |
| tryexc (try/except) | 194,147 | 194,147 | 0 | both on |
| pickle1 (Dyn-heavy) | 255,554 | 252,787 | −2,767 | BIG_DYN on, D6 slots off |
| bigpow (`2 ** 100`) | 193,229 | 177,934 | −15,295 | both off |
| fstr | 207,692* | 192,397 | −15,295 | both off |

\* old fstr size derived arithmetically (new + 15,295); not measured
directly. Component sum of the gated text is 15,288 B (12,521 +
2,428 + 339 slot-comment); the measured delta is 15,295 B, the
remaining 7 B being separators.

## 3. Probes (emit + `sa build-exe` + run; env: cwd
   `/content/lxxii-fix/sa_plugin_sla`, PATH prefixed `/tools/zig`,
   `SA_PLUGIN_DEV=1`, sa `/media/vdb/r3base-008e66ff/zig-out/bin/sa`)

| probe | result |
|---|---|
| (a) class, no try/except (classprobe) | OK — stdout `rex`, build 25,803 ms. The must-test dangling-reference case: class machinery calls only always-present fns. |
| (b) try/except | **Probe as specified was flawed**: static `1 // 0` traps natively with SIGFPE (rc −8) before exception machinery runs, in both versions — old/new .sla have an identical line multiset, so this is pre-existing, not gate-caused. Replaced by corpus `exc1.psa` (dynamic raise): new exe stdout **byte-identical to CPython**. `exc2_uncaught.psa`: rc 172, `PANIC: code=77100` — correct uncaught-raise behaviour. |
| (c) `2 ** 100` (bigint path) | Static `2 ** 100` prints `0` in **both** versions (old-exe control run): the emitter lowers it to i64 `__psa_ipow(2, 100)`, which wraps — pre-existing translator semantics, untouched by the gate (old/new .sla differ only by the 407 gated lines). Dyn literal-exponent `p(2) ** 100` likewise prints `0` in both versions (checked-i64 `__psa_ipow2` path). The true tag-17 bigint path works: `int("99999999999999999999") ** 2` prints `9999999999999999999800000000000000000001`, byte-identical to CPython. |
| (d) f-string program | OK — `hello world 3.14 42`, build 25,578 ms. |
| (e) Dyn-heavy (`examples/pickle1.psa`) | OK — new exe stdout identical to old-exe stdout (`psa / [1, 2, 3] / 3.5 / True / None / True / True / True`), build 28,570 ms vs old 29,338 ms. |
| (extra) static div-by-zero, no try | SIGFPE rc −8, as designed (panic path, no `never`). |
| (extra) nested-function try | `exc_check` present — `program_exc` covers nested functions. |

Old-vs-new .sla diffs: tryexc — identical line multiset (pure
reordering of the always fns); bigpow/fib_rec/dynpow2 — **0 added
lines**, 407 deleted lines (exactly the gated text). No executed
code changed.

## 4. Why the whole consts cannot be gated (blocking references)

Closure computation over 80 emitted files (73 corpus + cross 6 +
probes):

- **DYN_RUNTIME (81,522 B) — cannot gate.** The always-emitted
  machinery calls it in every program: `gen_obj_machinery` calls
  `__psa_exc_str` / `__psa_exc_repr`; the dispatch and object
  machinery speak `PsaVal` throughout.
- **BIG_RUNTIME — 38–39 of 55 fns always, 16–17 gateable
  (~12.5 KB).** Always fns are called from DYN (`__psa_as_float`,
  `__psa_big_as_float`, `__psa_big_pow2`, `__psa_big_to_psastr`,
  `__psa_dyn_eq/lt`, `__psa_key_eq`, `__psa_print_repr`), from
  `__psa_big_pow` (always, tag-17 pow) and `__psa_big_from_psastr`
  (class-attribute BigInt seed, emit.rs:1489), and from emitter
  `Ty::Dyn` branches. Gated fns are called only from Dyn paths
  (verified: every emitter Rust-code reference to a gated BIG fn
  sits in a `Ty::Dyn` branch that sets `used_dyn`, except
  `__psa_big_from_psastr`, which is kept always).
- **D6_EXC_RUNTIME — 61 of 65 fns always, 4 gateable (2,428 B).**
  The 61 are the f-string formatting suite (~40 fns, called by
  f-string emission via `__psa_format_value`), repr
  (`__psa_repr_of`), file helpers (`__psa_file_*`, called by
  `D6_FILE_RUNTIME`), and exception construction
  (`__psa_exc_new`, emit.rs:19535). Only the 4 slot accessors are
  called exclusively from try/raise/with emission paths
  (emit.rs:7093/7396 gated on `program_exc`; 7201/7236/7379–7407/
  8656–8837 in handler/raise paths).
- No edges between the two gated sets; DYN/other consts never
  reference gated fns; psa-std splices clean (one false positive
  during analysis: `csv.sla:455` matched `__psa_dyn_get`, not
  `__psa_dyn_ge` — a prefix trap; all gate-absence checks used
  exact `fn name(` patterns).

## 5. Corpus name set (73 files, `/media/vdb/psa-bench/corpus`)

Pre-fix binary: `/media/vdb/psa-bench/wt2-now/target/release/psa`.
Post-fix: **name set identical — 65 emit-ok / 8 emit-fail**, the
same 8 files: `reject_chain_call`, `reject_d3_missing_arg`,
`reject_d3_multi_value`, `reject_d3_nonliteral_default`,
`reject_d3_unknown_kwarg`, `reject_dyn_rebind`, `reject_powexp`,
`reject_use_after_move`. (The corpus holds 12 `reject_*` files;
4 are accepted post-v1 features, as the make-up bench noted.)

## 6. Cross 6 programs (stdout vs `/media/vdb/psa-bench/cross/CROSS-psa.md`)

All 6 stdout identical to the recorded values (checked against
`results.json` + `results2.json`):

| program | stdout | .sla before → after | build-exe before → after (ms) |
|---|---|---|---|
| fib_rec | 6765 | 193,329 → 178,034 | 27,086.0 → 25,049.6 |
| loop_sum | 5000050000 | 193,502 → 178,207 | 26,385.9 → 24,605.1 |
| nested_loop | 120000 | 193,906 → 178,611 | 26,844.6 → 25,626.1 |
| sort_bubble | 3299003 | 196,209 → 193,442 | 28,012.1 → 25,915.4 |
| string_build | 2000 / 95000 | 195,813 → 193,046 | 26,920.7 → 26,071.2 |
| map_count | 8 / 20 | 197,914 → 195,147 | 26,856.7 → 26,343.1 |

Single-run timings (per the bench rule: one timing, no warmup);
build-exe savings 0.5–2.1 s per program, consistently lower.

## 7. Test gates

- `cargo test`: **17 passed, 0 failed**.
- `psa-std/check_panic_codes.py`: **PASS** (122 keys: 114 active +
  8 reserved).
- Emit timing (corpus, per-file single process, single timing):
  gated binary median **5.73–6.26 ms** over three runs vs the
  make-up bench's 6.6 ms — **not regressed** (slightly faster;
  ~15 KB less output text).

## 8. Source-map apportionment (follow-up to Jev vote R1959)

R1959 voted 9–0 that P1/P2 source-map construction dominates the
2.14× emit slowdown. There is **no clean switch**: `emit_program`
still calls `emit_program_with_map` internally, and map
construction runs unconditionally (`psa emit` builds the map even
though it is discarded unless `--map-out` is given, main.rs:228).
Measured in a scratch worktree (never committed; worktree removed
afterwards) on the 65 emit-ok corpus files, back-to-back medians:

| variant | median emit (ms) | output |
|---|---|---|
| gated (fa23999) | 5.99 / 6.26 | — |
| A: skip `assert_full_coverage` + `map.finish` (emit.rs:1317–1320) | 3.81 / 3.94 / 4.12 | byte-identical |
| B: A + stub `SegmentWriter` recording (`push_line` / `push_raw` / `push_std_splice`, srcmap.rs) | 3.91 / 4.00 | byte-identical (fib_rec, exc1) |

**Refinement of the vote:** the cost is concentrated in the
**finish phase** — `assert_full_coverage` (line scan) +
`map.finish` (sha256 of ~180 KB text, segment sort, panic-site
remap, lookup indexes) ≈ **2.0 ms, ~1/3 of emit time**. The
per-line recording itself costs ≈ **0 ms** (B ≈ A within noise).
Against v1's 3.1 ms median, the finish phase explains ~2/3 of the
2.9 ms gap; ~0.9 ms remains in parse/check/emission growth and is
not apportioned here. A `psa emit` that skips the map when no
`--map-out` is requested would land at ~4.0 ms — still above v1's
3.1 ms, so the map is the dominant mechanism but not the whole
story. Single-process wall-clock medians; load noise ±0.3 ms.
