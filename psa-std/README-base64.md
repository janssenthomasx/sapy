# psa_std module fragment — base64 (for README.md)

Written 2026-11-26, verified 2026-11-26 (harness + negative phase + decode matrix + import e2e byte-compared against CPython); harness:
run_base64_harness.sh. Drop-in text for the README's
module list and panic-code register.

## Representation ruling (decided for this module)

psa has no bytes value type yet (a registered
frontend census gap), and the established psa
convention for byte strings is a dyn str whose byte
buffer IS the byte string — that is what the D6 file
surface does (`__psa_file_read_all` pushes raw file
bytes into a dyn str; `__psa_file_write` writes the
buffer back out unchanged). base64 follows it:
inputs and outputs are dyn strs read and written
byte-wise. Encoding a text str therefore encodes its
UTF-8 byte buffer — exactly CPython's
`b64encode(s.encode())` — and decoding returns a dyn
str holding the raw decoded bytes, whatever they
are. There is no separate latin-1 mapping layer:
byte i of the buffer is byte i of the data, on both
sides.

## Module entry (for the `## Modules` list)

- `base64.sla` — CPython's `base64` module (the
  RFC 4648 codecs) over dyn-str byte buffers (see
  the representation ruling above). Surface:
  `psa_base64_b64encode` / `psa_base64_b64decode`,
  `psa_base64_standard_b64encode` /
  `psa_base64_standard_b64decode` (CPython's
  standard_* are the same functions),
  `psa_base64_urlsafe_b64encode` /
  `psa_base64_urlsafe_b64decode`,
  `psa_base64_b32encode` / `psa_base64_b32decode` /
  `psa_base64_b32decode_casefold` (the
  `casefold=True` form), `psa_base64_b16encode` /
  `psa_base64_b16decode` /
  `psa_base64_b16decode_casefold`. Decode semantics
  were probed case by case against CPython 3.12's
  binascii, not assumed from the RFC: b64 decode
  (validate=False, the CPython default) discards
  non-alphabet bytes while accumulating, and stops
  at the first completed padded quantum: once a
  quantum closes with its padding (d % 4 == 2 with
  tail == 2, or d % 4 == 3 with tail == 1), the
  rest of the input is ignored, data characters
  included (CPython a2b_base64 semantics; corrected
  2026-12-03 -- an earlier revision of this contract
  wrongly described a continuous stream). Validation
  is end-of-input only: with d data characters and
  tail '=' after the last data character, d % 4 == 1
  is an error, as are d % 4 == 2 with tail < 2 and
  d % 4 == 3 with tail < 1; the leftover bits of a
  covered partial quantum are dropped.
  b32 decode is strict: alphabet or exact RFC
  padding only, data after a padded quantum is an
  error, lowercase needs the casefold entry point.
  b16 decode is strict hex of even length. Not
  covered: the `altchars` parameter of
  b64encode / b64decode (urlsafe_* cover the one
  altchars form CPython itself names; arbitrary
  two-byte alphabets are not wired), `validate=True`
  decoding (the strict-validate surface is a
  separate wiring form, not written), b32decode's
  `map01` parameter, and the line-oriented
  `encodebytes` / `decodebytes` armor forms.

## Panic codes (add to the register)

- 77152 — base64: argument of the wrong type
  (CPython TypeError: a non-str where the byte
  string is required)
- 77153 — base64: invalid input (CPython
  binascii.Error, a ValueError: bad padding or
  leftover data characters in b64 decode, a
  non-alphabet character or bad padding counts in
  b32 decode, a non-hex character or odd length in
  b16 decode)
