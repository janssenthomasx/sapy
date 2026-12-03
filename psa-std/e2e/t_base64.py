import base64
import sys

# e2e oracle for psa-std base64 padded-quantum decode (psa-b64).
# CPython rule (binascii.a2b_base64): decode stops at the first
# COMPLETED padded quantum (dcount%4==2 closed by two =, or
# dcount%4==3 closed by one); the rest of the input is ignored.
# Cases: minim 3 (2026-12-04, sent 31204) + edge matrix 16
# (deduplicated: minim case2 QQ==QQ is edge s5).
CASES = [
    "aGVsbG8=YWJjZA==",
    "QQ==QQ",
    "aGVsbG8=Y",
    "QQ==QQ==",
    "QQ===",
    "QUJD",
    "QUI=",
    "QQ==",
    "QUJDRA==",
    "QUJDQQ==QQ==",
    "QQ==\nQQ==",
    "QQ=Q=",
    "QUJD=",
    "QUI==",
    "QQ====QQ==",
    "QQ==QUJD",
    "====",
    "",
]

out = sys.stdout.buffer
for s in CASES:
    d = base64.b64decode(s)
    out.write(d + b"\n")
    out.write(str(len(d)).encode() + b"\n")
