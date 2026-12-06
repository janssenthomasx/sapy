#!/usr/bin/env python3
# G-29 with-open nesting threshold bisection (census section 3).
# OLD = pre-fix binary (96b02e7a tree); NEW = current-head binary.
# Usage: python3 run_withopen_bisect.sh
import subprocess
OLD = '/media/vdb/psa-g26-target/release/psa'
NEW = '/media/vdb/psa-g29-target/release/psa'
def emit(binary, n):
    p = '/tmp/diag_g29/wo-%d.psa' % n
    with open(p, 'w') as f:
        for i in range(n):
            f.write('    ' * i + 'with open("f"):\n')
        f.write('    ' * n + 'x = 1\n')
    r = subprocess.run([binary, 'emit', p],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return r.returncode
lo, hi = 850, 875  # lo passes (rc 0), hi aborts (rc 134)
assert emit(OLD, lo) == 0 and emit(OLD, hi) == 134
while hi - lo > 1:
    mid = (lo + hi) // 2
    if emit(OLD, mid) == 0:
        lo = mid
    else:
        hi = mid
print('THRESHOLD-INTERVAL: (%d, %d] first abort at %d' % (lo, hi, hi))
print('new wo-256 rc=%d wo-257 rc=%d (expect 0 / 1 P064)' % (
    emit(NEW, 256), emit(NEW, 257)))
