# psa_std module fragment — datetime (for README.md)

Status: feasibility landing, written 2026-11-26;
the cross-check this file asked for (ordinal /
weekday / unix-ms against CPython, range corners
included) is run by run_datetime_harness.sh,
added 2026-11-29 with the §3 completion below.

## §3 completion (2026-11-29, A line)

GAP-datetime §3 is closed. timedelta is a
registered tag-10 triple (days, seconds,
microseconds) with CPython normalization, and
datetime.sla now also provides:
`psa_datetime_timedelta_new` /
`psa_datetime_timedelta_new_full` (the seven
CPython constructor components),
`psa_datetime_timedelta_days` / `_seconds` /
`_microseconds`, `psa_datetime_timedelta_total_seconds`,
`psa_datetime_timedelta_add` / `_sub` / `_neg` /
`_mul` / `psa_datetime_timedelta_floordiv_int` /
`psa_datetime_timedelta_floordiv` /
`psa_datetime_timedelta_div`,
`psa_datetime_timedelta_eq` / `_lt`,
`psa_datetime_timedelta_to_str` (CPython's
`[D day[s],]H:MM:SS[.ffffff]` text),
`psa_datetime_date_add_timedelta` /
`psa_datetime_date_sub_timedelta` (days component
only — oracle-probed CPython behaviour),
`psa_datetime_datetime_add_timedelta` /
`psa_datetime_datetime_sub_timedelta` (full
precision), `psa_datetime_datetime_sub`
(datetime − datetime → timedelta),
`psa_datetime_date_sub` (date − date →
timedelta; `psa_datetime_date_diff_days` is kept
for compatibility), and
`psa_datetime_strptime` (directives %Y %y %m %d
%H %M %S %f %j %I %p %a %A %b %B %%; week-number
and zone directives refuse loudly).
New panic codes: 77177 timedelta result out of
range (CPython OverflowError), 77178 timedelta
division by zero. Registered divergence: float
timedelta constructor components are refused
(77163) — CPython rounds them by exact rational
arithmetic, a path this layer does not reproduce
rather than approximate silently.

- `datetime.sla` — the exact calendar core of
  CPython's `datetime` over PsaVal, plus the UTC
  field surface of the sa_std time externs.
  Representation (registered, not a fake class):
  a date is a tag-10 tuple of three ints
  (year, month, day); a datetime is a tag-10 tuple
  of seven ints (year, month, day, hour, minute,
  second, microsecond). Functions:
  `psa_datetime_is_leap_year`,
  `psa_datetime_days_in_month`,
  `psa_datetime_date_new` (validated exactly as
  CPython validates),
  `psa_datetime_date_to_ordinal` /
  `psa_datetime_date_from_ordinal` (ordinal 1 is
  0001-01-01; range 1..3652059),
  `psa_datetime_date_weekday` (Monday 0),
  `psa_datetime_date_add_days`,
  `psa_datetime_date_diff_days` (the `.days` of the
  CPython timedelta difference),
  `psa_datetime_datetime_new` (validated),
  `psa_datetime_datetime_to_unix_ms` (fields read
  as UTC; microsecond truncated to milliseconds),
  `psa_datetime_datetime_from_unix_ms` (UTC field
  extraction via sa_time_get_*),
  `psa_datetime_now_unix_ms`,
  `psa_datetime_utcnow` (fields tuple),
  `psa_datetime_today_utc`. All calendar arithmetic
  is exact integer math (Hinnant's civil
  algorithms), independent of the host clock.
  Panic code: 77163 invalid date / time value
  (CPython ValueError, and a wrong-shaped tuple or
  non-int field where a date / datetime / int is
  required). Divergences and blocked surface are
  in GAP-datetime.md: no class instances (no
  methods, no attribute access, no strftime), and no
  local
  timezone (sa_std has no tz surface), so
  `date.today()`, naive `.timestamp()` and
  `datetime.now()` without tz are NOT provided —
  only their UTC-named counterparts are.
