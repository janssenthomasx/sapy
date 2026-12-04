#!/bin/bash
# psa_std datetime harness: splices
# probe_datetime.psa's emitted runtime (main cut) +
# datetime.sla + the harness main, builds with the
# box's sa on the text route, and diffs stdout
# against a CPython datetime mirror performing the
# identical operations (including the calendar core
# -- this harness is also the first oracle pass
# over the previously unverified date surface).
# Phases 2-3 are negatives: an unsupported strptime
# directive (77163) and an out-of-range timedelta
# (77177) must each exit non-zero. Run on the box
# after syncing sapy.
set -u
SCI=${SCI:-/media/vdb/sa_all/sci}
SAPY=${SAPY:-/media/vdb/sa_all/sapy}
SA=${SA:-$SCI/zig-out/bin/sa}
# No release psa build lives inside the sapy tree on this box; the
# working binary is in sapy-tails. Override with PSA_BIN if yours differs.
PSA_BIN=${PSA_BIN:-/media/vdb/sapy-tails/target/release/psa}
cd "$SAPY/psa-std" || exit 1
# WORK is a fresh scratch dir per run. Never point it at
# .harness-datetime/ and never delete that directory: it holds the
# 2026-11-29 harness artifacts (actual.out / expected.out / binaries)
# and is the oracle record for the datetime module.
WORK=${WORK:-$(mktemp -d /tmp/psa-datetime-harness.XXXXXX)}
mkdir -p "$WORK"
export SA_STD_DIR=$SCI/sa_std
export SLA_STD_DIR=${SLA_STD_DIR:-$SAPY/../sla/sla_std}
export SA_PLUGIN_DEV=1
export SLA_NO_FRESHNESS_CACHE=1

"$PSA_BIN" emit probe_datetime.psa > "$WORK/probe_full.sla" || { echo "FAIL: psa emit"; exit 1; }
awk '/^fn main/{exit} {print}' "$WORK/probe_full.sla" > "$WORK/probe_nomain.sla"
for name in main neg_main neg2_main; do
    cat "$WORK/probe_nomain.sla" datetime.sla "harness_datetime_${name}.sla" > "$WORK/combined_${name}.sla"
    (cd "$WORK" && "$SA" build-exe "combined_${name}.sla" -o "harness_${name}") || { echo "FAIL: build $name"; exit 1; }
done

"$WORK/harness_main" > "$WORK/actual.out" || { echo "FAIL: harness run"; exit 1; }
python3 - > "$WORK/expected.out" <<'PYEOF'
from datetime import date, datetime, timedelta

def print_td(td):
    print(td.days)
    print(td.seconds)
    print(td.microseconds)
    print(str(td))

def print_dt(dt):
    for v in (dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second, dt.microsecond):
        print(v)

dates = [date(*f) for f in [[2021, 3, 4], [2000, 2, 29], [1900, 1, 1], [1, 1, 1], [9999, 12, 31], [1970, 1, 1]]]
base_date = dates[0]
for i, d in enumerate(dates):
    print(d.toordinal())
    print(d.weekday())
    if i != 4:
        print((d + timedelta(days=365)).toordinal())
    print(date.fromordinal(d.toordinal()) == d)
    print((d - base_date).days)

dts = [datetime(*f) for f in [[2021, 3, 4, 5, 6, 7, 123456], [2020, 12, 31, 23, 59, 59, 999999], [2000, 1, 1, 0, 0, 0, 0], [2021, 1, 1, 0, 0, 0, 0]]]
base_dt = dts[0]
EPOCH = datetime(1970, 1, 1)
for dt in dts:
    delta = dt - EPOCH
    print(delta.days * 86400000 + delta.seconds * 1000 + delta.microseconds // 1000)
    print_td(dt - base_dt)

tds = [timedelta(days=a, seconds=b, microseconds=c) for a, b, c in [[0, 0, 0], [1, 3600, 0], [0, -1, 0], [-1, -1, -1], [0, 0, 1], [999999999, 0, 0], [0, 90061, 0], [2, 0, 1500000], [0, -90061, -1500000]]]
base_td = tds[1]
for k, td in enumerate(tds):
    print_td(td)
    print(int(td.total_seconds() * 1000000) if k != 5 else -777)
    if k != 5:
        print_td(td + base_td)
        print_td(td - base_td)
    print_td(-td)
    print(td == base_td)
    print(td < base_td)

td7 = tds[7]
print_td(td7 * 3)
print_td(td7 // 2)
print_td(td7 // -2)
print(td7 // base_td)
print_td(tds[2] // 2)
print_td(timedelta(weeks=2, hours=3))

dt0 = dts[3]
print_dt(dt0 + td7)
print_dt(dt0 - timedelta(microseconds=1))
td25h = timedelta(hours=25)
print((base_date + td25h).toordinal())
print((base_date + timedelta(seconds=-1)).toordinal())
print((base_date - td25h).toordinal())

cases = [["2021-03-04", "%Y-%m-%d"], ["99-03-04", "%y-%m-%d"], ["68-01-01", "%y-%m-%d"], ["69-01-01", "%y-%m-%d"], ["2021 60", "%Y %j"], ["2020 60", "%Y %j"], ["2021-03-04 3:05 PM", "%Y-%m-%d %I:%M %p"], ["2021-03-04 12:05 AM", "%Y-%m-%d %I:%M %p"], ["2021-03-04 12:05 PM", "%Y-%m-%d %I:%M %p"], ["Mar 04 2021", "%b %d %Y"], ["March 04 2021", "%B %d %Y"], ["Thu Mar 04 2021", "%a %b %d %Y"], ["Thursday, March 4, 2021", "%A, %B %d, %Y"], ["2021-03-04 05:06:07.123", "%Y-%m-%d %H:%M:%S.%f"], ["05:06:07", "%H:%M:%S"], ["2021 03 04", "%Y  %m   %d"], ["20210304", "%Y%m%d"], ["2021-3-4", "%Y-%m-%d"], ["15 March 2021 3pm", "%d %B %Y %I%p"], ["fri 2021-03-04", "%a %Y-%m-%d"]]
for data, fmt in cases:
    print_dt(datetime.strptime(data, fmt))
PYEOF
if diff -u "$WORK/expected.out" "$WORK/actual.out"; then
    echo "DATETIME HARNESS: PASS"
else
    echo "DATETIME HARNESS: FAIL"
    exit 1
fi

for name in neg_main neg2_main; do
    "$WORK/harness_${name}" > "$WORK/${name}.out" 2> "$WORK/${name}.err"
    NEG_RC=$?
    if [ $NEG_RC -eq 0 ]; then
        echo "FAIL: $name exited 0 (bad input was swallowed)"
        exit 1
    fi
    echo "DATETIME NEGATIVE $name: PASS (exit $NEG_RC)"
done
echo "DATETIME HARNESS: ALL PASS"
