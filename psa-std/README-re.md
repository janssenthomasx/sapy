# README fragment — re (merge into README.md)

Written 2026-11-26, **verified 2026-11-26**
(batch harness run_re_harness.sh + wiring e2e,
byte-compared against CPython). Panic codes
registered by this module (7717x block):

| code | meaning |
|---|---|
| 77170 | argument of the wrong type (CPython TypeError) |
| 77171 | bad pattern syntax (CPython re.error at compile) |
| 77172 | unsupported construct, refused loudly (see gaps) |
| 77173 | backtrack step limit (1,000,000) exceeded |
| 77174 | bad escape in a sub replacement string |
| 77175 | invalid flags value |
| 77176 | bad group reference in a sub replacement |
| 77177–77179 | reserved, unassigned |

- `re.sla` — a byte-level backtracking regex
  engine over PsaVal: the pattern is parsed into
  a node tree (12 node types: CHAR, ANY, CLASS,
  ALT, GROUP, REP, BOL, EOL, WB, NWB, BOS, EOS)
  carried in dyn lists, and matched by a
  recursive backtracker over an explicit
  continuation stack; choice points snapshot and
  restore the capture array. Repetitions of a
  single CHAR / ANY / CLASS node run iteratively
  (no recursion per byte). Entry points
  (CPython argument order pattern, string,
  flags): `psa_re_match`, `psa_re_search`,
  `psa_re_fullmatch`, `psa_re_findall`,
  `psa_re_split`, `psa_re_split_maxsplit`
  (CPython's maxsplit keyword as a separate
  entry), `psa_re_sub`, `psa_re_sub_count`,
  `psa_re_subn`, `psa_re_subn_count`,
  `psa_re_escape`, and the flag constants as
  zero-arg producers `psa_re_ignorecase` (2),
  `psa_re_multiline` (8), `psa_re_dotall` (16),
  `psa_re_ascii` (256), `psa_re_verbose` (64 —
  the true CPython value; verbose mode itself is
  refused loudly, see the (?x) note below) —
  std-module attribute reads are not wired in
  the emitter yet, the string-module stance.
  There is no compiled-pattern object and no
  match object: every call re-parses the pattern
  (results are unaffected), and a match is
  returned as a dyn list `[whole, g1, ..., gN]`
  with None for a non-participating group —
  CPython's `m.group(0)` / `m.groups()` values
  in list form (see WIRING-re.md for the
  group()/groups()/span() spelling).

## Syntax surface (implemented)

Literals and '.'; character classes `[...]`
with ranges, negation, a literal ']' first and
'-' at the edges, and class escapes; escapes
`\d \D \s \S \w \W`, `\b \B`, `\A \Z`, the
control escapes `\a \f \n \r \t \v`, `\xhh`,
`\uhhhh`, `\Uhhhhhhhh` (encoded to UTF-8 bytes),
`\0oo` octal, escaped punctuation; anchors
`^` `$`; quantifiers `* + ? {m} {m,} {m,n}
{,n}` in greedy and lazy (`*? +? ?? {..}?`)
forms, applied to any atom including groups;
alternation `|`; capturing groups `(...)`;
non-capturing groups `(?:...)`; comment groups
`(?#...)`; inline flags `(?i)`, `(?ims:...)`,
`(?ims-ims:...)` scoped forms, and bare
`(?flags)` at a branch start. `{m,n}` bounds
are capped at 10000 (77171 above). A `{` that
does not open a valid quantifier form is a
literal (CPython's rule); a second quantifier
directly after one is the "multiple repeat"
error (77171). Group nesting deeper than 500
is refused (77171).

## Semantics matched to CPython (3.12, pre-verified)

Leftmost search; alternation branches tried in
order; greedy/lazy preference order; a repeated
group captures its last iteration; the post-3.7
empty-match rule in findall / split / sub (an
empty match is followed by a retry at the same
position that may still match non-empty — so
`findall('|x', 'x') == ['', 'x', '']` and
`sub('x*', '-', 'abxd') == '-a-b--d-'`);
findall's three shapes (no group -> whole
strings, one group -> that group's strings,
more -> tuples) with '' for a non-participating
group there, while match results and split keep
None for it (both CPython's own inconsistency,
kept faithfully); split interleaves the groups
of each match; sub templates `\1`..`\99`,
`\g<n>` (an unmatched group expands to
nothing), `\\`, the control escapes and `\0oo`;
`$` before a final newline; `escape()`'s exact
3.7+ special set. The harness exercises 70
result lines plus the lookahead negative.

## Registered divergences

- **Byte engine (the headline one).** Patterns
  and subjects are UTF-8 bytes; `\d \w \s \b`
  and case folding are the ASCII definitions
  (CPython's re.ASCII behaviour) and '.' matches
  one byte, not one code point: on non-ASCII
  text `re.search('.', 'é')` spans 2 bytes here
  against CPython's 1 character, and `\w+`
  stops at a non-ASCII letter where CPython's
  default Unicode mode would not. Literal
  non-ASCII text still matches byte-exactly
  (for valid UTF-8 that is code-point-exact),
  because a multi-byte character compiles to
  one CHAR node per byte. Non-ASCII bytes
  inside `[...]` are read byte-wise for the
  same reason; `\u` / `\U` escapes above
  U+007F are refused inside classes (77172)
  rather than misread. This is the runtime's
  registered ASCII-only str stance applied to
  regex, not a silent shortcut: pass flags=256
  (re.ASCII) mental model when comparing.
- **Step limit.** A match that needs more than
  1,000,000 backtrack steps panics 77173
  (catastrophic-backtracking guard); CPython
  would keep running. Repetitions whose child
  contains groups recurse per iteration, so a
  pathological pattern on a long subject can
  exhaust the SLA stack before the step guard
  fires — registered limitation, not hidden.
- **Repeat bound cap.** `{m,n}` bounds above
  10000 are a compile error (77171); CPython
  accepts larger bounds.
- **Bare inline flags** are accepted at the
  start of any branch (e.g. after `|` or `(`),
  where CPython 3.11+ only allows them at the
  very start of the whole expression; where
  CPython accepts a pattern, results agree.
- **No pattern cache / no compiled object**:
  every entry point re-parses its pattern.
  Purely a cost, never a result difference.

## Not covered — loud refusal (77172), never faked

- Lookahead / lookbehind `(?=...)` `(?!...)`
  `(?<=...)` `(?<!...)`.
- Named groups `(?P<name>...)`, named
  references `(?P=name)` and `\g<name>` in
  replacement templates.
- Backreferences in patterns `\1`..`\9`
  (outside a class; inside a class they are
  octal escapes, as in CPython, and work).
- Conditionals `(?(...)...)`, atomic groups
  `(?>...)`, possessive quantifiers
  (`a*+`, `a++`, `a?+`, `a{..}+`).
- The verbose flag in pattern spelling `(?x)`
  / `(?x:...)` and locale `(?L)` (the numeric
  flags bit 32 is CPython's UNICODE value for
  str patterns and passes as a no-op).
- Match-object methods and attributes
  (`m.group()`, `m.span()`, `m.re` ...), the
  compiled-pattern API (`re.compile` objects,
  `pattern.search(...)` method spelling,
  `pos` / `endpos` arguments), `re.sub` with a
  callable replacement, `re.finditer`,
  `re.purge`, `Pattern` / `Match` type names.
  The list-form match result plus the module
  functions cover the value surface; see
  WIRING-re.md.
- Flags bits outside {2, 8, 16, 32, 256} —
  LOCALE (4), TEMPLATE (1), DEBUG (128) and
  negative values are refused (77175).
