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

## Design-doc wording tension: JSON `sites` for position-less diagnostics

ERROR-FORMAT-DESIGN.md §4.2 marks `sites` as required with "at
least the main site", while its own §4.3 runtime example shows
`"sites":[]`, and host diagnostics such as PSA-H002 (input file
not found) have no source position and render with empty sites.
The suite follows §4.3 (empty sites allowed for host/runtime
renderings). The design doc should be reconciled in a later batch.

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
