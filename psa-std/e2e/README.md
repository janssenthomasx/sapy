# PSA standard-library and numeric end-to-end fixtures

Run one positive PSA/CPython pair from a working toolchain:

```sh
PSA=/path/to/psa SA=/path/to/sa bash psa-std/e2e/run_e2e_err.sh t_numeric_literals
```

The default build invocation is `sa build-exe <file.sla>`, using the
configured SLA plugin. Set `SLA=/path/to/sla` to lower through the
standalone SLA compiler and then build the emitted SA text through
`SA`. Use matching stdlib and runtime versions; the runner leaves
`SA_STD_DIR`, `SLA_STD_DIR`, and other host setup to the caller. The
`PYTHON` override chooses the CPython executable (default `python3`).
Existing networking fixtures require their own local test setup; the
numeric fixture needs no service.

A pass requires CPython to succeed, the PSA build to produce a runnable
program, and the produced program to succeed with both output streams
byte-identical to CPython. The runner fails nonzero for a failed stage or
any discrepancy and prints the new evidence directory containing the
original output streams and each attempted stage's exit status. It
doesn't reuse case files or remove global caches. These are positive
pairs; do not treat a failing oracle as a pass. Test intended refusal at
the responsible stage (for example, the lexer), not by comparing two
failed processes.

```sh
python3 psa-std/e2e/test_runner.py
PSA=/path/to/psa python3 crates/psa-cli/tests-diag/test_numeric_literals.py
```

The first test checks that the runner fails closed for deliberately
different output streams, reference failures and build/run failures. The
second uses CPython as syntax and value oracle for the PSA frontend.
In digit parts, a single underscore may separate valid digits; radix
prefixes also permit one immediately following underscore before a digit.
Malformed separators are PSA-L033, and nonzero decimal integers with
leading zeros are PSA-L034. The test also pins PSA-E2009 for malformed
`int("...")` string literals. The supported decimal text profile uses
ASCII digits, optional leading sign, single underscores between digits,
and surrounding ASCII whitespace. Converting a string variable or
function result uses that same profile and promotes past i64 without
wrapping. Malformed runtime text (and unsupported Unicode digits) reports
the existing panic 77079; no Unicode digit conversion or base argument is
added. Library-specific parsers have their own grammars.

For the native runtime tests, set `PSA`, `SLA_EXE` and `SA_EXE` (or put
the tools on PATH), alongside the matching stdlib paths:

```sh
python3 -B tools/diff_gate/run_chain.py --out /path/to/new-output-dir
python3 -B crates/psa-cli/tests-diag/test_dynamic_int_text.py
```

The differential gate checks successful conversions against CPython.
The diagnostic test separately pins ValueError vs panic 77079 for invalid
ASCII, and confirms a deliberate, loud Unicode profile difference.
