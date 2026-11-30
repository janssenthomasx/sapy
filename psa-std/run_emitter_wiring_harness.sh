#!/bin/bash
# psa_std emitter-wiring harness (N-1 / N-2): builds the
# object-form and attribute-form probes END TO END --
# `psa emit` the .psa, `sa build-exe` the emitted program
# directly, run it, and diff stdout against a CPython
# mirror performing the same operations.
#   probe_socket_obj.psa   tracked socket objects
#     (echo servers on 18721 TCP / 18722 UDP started by
#     this script; the probe self-serves on 18724)
#   probe_urllib_obj.psa   Request / response objects
#     (stub HTTP server on 18725 started by this script)
#   probe_struct_obj.psa   struct module functions +
#     Struct object (R1/R2; pure computation)
#   probe_httpclient_obj.psa  http.client connection /
#     response objects (R3; stub server on 18725, with
#     probe_httpclient_neg_runtime.psa expecting the
#     getheaders 77323 runtime refusal)
#   probe_argparse_obj.psa ArgumentParser object
#   probe_argparse_ns_write.psa Namespace attribute
#     writes (overwrite / new key / augmented) read back
#   probe_logging_obj.psa  Logger object (+ stderr text)
#   probe_os.psa           os module calls (fresh cwd)
#   probe_attrs.psa        bare module constant reads
#   probe_elif_temps.psa   elif-condition temps / walrus
#     land on the elif path (pure computation)
# Negative probes (probe_neg_*.psa) must FAIL at
# `psa emit` with the pinned loud error.
# Run on the box after syncing sapy. PSA_BIN selects the
# emitter build (before / after wiring).
set -u
SCI=${SCI:-/content/sa_all/sci}
SAPY=${SAPY:-/content/sa_all/sapy}
SA=${SA:-$SCI/zig-out/bin/sa}
PSA_BIN=${PSA_BIN:-$SAPY/target/release/psa}
cd "$SAPY/psa-std" || exit 1
WORK=$SAPY/psa-std/.harness-wiring
rm -rf "$WORK"
mkdir -p "$WORK"
export SA_STD_DIR=$SCI/sa_std
export SLA_STD_DIR=${SLA_STD_DIR:-$SAPY/../sla/sla_std}
# The sla frontend only registers in dev mode; the other
# harnesses inherit this from the box's ambient env.
export SA_PLUGIN_DEV=${SA_PLUGIN_DEV:-1}
# sa's linker shells out to `zig cc`; ambient shells on
# the box carry /tools/zig, bare ssh shells do not.
if [ -x /tools/zig/zig ]; then
    PATH="/tools/zig:$PATH"
fi
export PSA_PROBE_KEY=probe-val
FAILURES=0

# ---- phase 0: servers ----
python3 - <<'PYEOF'
import socket, sys
for port in (18721, 18722, 18724, 18725):
    s = socket.socket()
    s.settimeout(0.2)
    if s.connect_ex(("127.0.0.1", port)) == 0:
        print("port %d already in use; refusing to run" % port)
        sys.exit(1)
    s.close()
PYEOF
if [ $? -ne 0 ]; then exit 1; fi
cat > "$WORK/servers.py" <<'PYEOF'
import socket, threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

def handle(c):
    try:
        while True:
            d = c.recv(4096)
            if not d:
                break
            c.sendall(d)
    except OSError:
        pass
    finally:
        c.close()

def tcp():
    srv = socket.socket()
    srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    srv.bind(("127.0.0.1", 18721))
    srv.listen(8)
    while True:
        c, _ = srv.accept()
        threading.Thread(target=handle, args=(c,), daemon=True).start()

def udp():
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.bind(("127.0.0.1", 18722))
    while True:
        d, a = s.recvfrom(4096)
        s.sendto(d, a)

class H(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass
    def _send(self, code, body, extra=None):
        data = body.encode()
        self.send_response(code)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(data)))
        if extra:
            for k, v in extra.items():
                self.send_header(k, v)
        self.end_headers()
        self.wfile.write(data)
    def do_GET(self):
        if self.path == "/hello":
            self._send(200, "hello-http", {"X-Psa": "yes"})
        elif self.path == "/lines":
            self._send(200, "one\ntwo\nthree")
        else:
            self._send(404, "nope")
    def do_POST(self):
        n = int(self.headers.get("Content-Length", 0))
        body = self.rfile.read(n) if n else b""
        if self.path == "/echo":
            self._send(200, body.decode())
        else:
            self._send(404, "nope")

threading.Thread(target=udp, daemon=True).start()
threading.Thread(
    target=lambda: ThreadingHTTPServer(("127.0.0.1", 18725), H).serve_forever(),
    daemon=True,
).start()
tcp()
PYEOF
python3 "$WORK/servers.py" &
SRV_PID=$!
trap 'kill $SRV_PID 2>/dev/null' EXIT
python3 - <<'PYEOF'
import socket, time, sys
for port in (18721, 18725):
    ok = False
    for _ in range(50):
        s = socket.socket()
        s.settimeout(0.2)
        if s.connect_ex(("127.0.0.1", port)) == 0:
            s.close()
            ok = True
            break
        s.close()
        time.sleep(0.1)
    if not ok:
        print("server on %d did not come up" % port)
        sys.exit(1)
PYEOF
if [ $? -ne 0 ]; then echo "FAIL: servers"; exit 1; fi

# ---- probe runner: emit -> build -> run -> diff ----
# $1 = probe stem, $2 = mirror file, $3 = run subdir mode
run_probe() {
    local stem=$1 mirror=$2 mode=${3:-plain}
    if ! "$PSA_BIN" emit "$stem.psa" > "$WORK/$stem.sla" 2> "$WORK/$stem.emit.err"; then
        echo "FAIL($stem): psa emit"; cat "$WORK/$stem.emit.err"
        FAILURES=$((FAILURES + 1)); return
    fi
    if ! (cd "$WORK" && "$SA" build-exe "$stem.sla" -o "$stem.bin") > "$WORK/$stem.build.log" 2>&1; then
        echo "FAIL($stem): sa build-exe"; tail -5 "$WORK/$stem.build.log"
        FAILURES=$((FAILURES + 1)); return
    fi
    local psa_dir="$WORK/run-$stem-psa" py_dir="$WORK/run-$stem-py"
    mkdir -p "$psa_dir" "$py_dir"
    if [ "$mode" = freshcwd ]; then
        (cd "$psa_dir" && timeout 30 "$WORK/$stem.bin" > "$WORK/$stem.out" 2> "$WORK/$stem.err")
    else
        timeout 30 "$WORK/$stem.bin" > "$WORK/$stem.out" 2> "$WORK/$stem.err"
    fi
    local rc=$?
    if [ $rc -ne 0 ]; then
        echo "FAIL($stem): run rc=$rc"; tail -5 "$WORK/$stem.err"
        FAILURES=$((FAILURES + 1)); return
    fi
    if [ "$mode" = freshcwd ]; then
        (cd "$py_dir" && python3 "$mirror" > "$WORK/$stem.expected" 2> "$WORK/$stem.py.err")
    else
        python3 "$mirror" > "$WORK/$stem.expected" 2> "$WORK/$stem.py.err"
    fi
    if [ $? -ne 0 ]; then
        echo "FAIL($stem): CPython mirror"; tail -5 "$WORK/$stem.py.err"
        FAILURES=$((FAILURES + 1)); return
    fi
    if diff -u "$WORK/$stem.expected" "$WORK/$stem.out" > "$WORK/$stem.diff"; then
        echo "PASS($stem)"
    else
        echo "FAIL($stem): stdout diff"; cat "$WORK/$stem.diff"
        FAILURES=$((FAILURES + 1))
    fi
}

# ---- mirrors ----
cat > "$WORK/mirror_socket_obj.py" <<'PYEOF'
import socket
host = "127.0.0.1"
srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
srv.bind((host, 18724))
srv.listen(1)
c = socket.socket()
c.settimeout(2.0)
print(c.gettimeout() == 2.0)
c.connect((host, 18724))
conn, addr = srv.accept()
print(addr[0])
c.sendall(b"ping-123")
print(conn.recv(1024).decode())
conn.sendall(b"srv-ack")
print(c.recv(1024).decode())
print(c.getpeername()[1])
alias = c
print(alias.send(b"ping-123"))
print(conn.recv(1024).decode())
conn.close()
c.close()
srv.close()
u = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
u.settimeout(2.0)
print(u.sendto(b"ping-123", (host, 18722)))
data, uaddr = u.recvfrom(1024)
print(data.decode())
print(uaddr[1])
u.close()
s2 = socket.create_connection((host, 18721))
print(s2.gettimeout())
s2.sendall(b"ping-123")
print(s2.recv(1024).decode())
s2.close()
PYEOF

cat > "$WORK/mirror_urllib_obj.py" <<'PYEOF'
import urllib.request
req = urllib.request.Request("http://127.0.0.1:18725/hello")
print(req.get_method())
print(req.get_full_url())
req.add_header("X-Probe", "1")
print(req.get_header("X-probe"))
resp = urllib.request.urlopen(req)
print(resp.getcode())
print(resp.geturl())
print(resp.read().decode())
print(resp.getheader("X-Psa"))
print(resp.getheader("X-Missing", "dflt"))
resp.close()
r2 = urllib.request.urlopen("http://127.0.0.1:18725/lines")
print(r2.readline().decode())
print(r2.read(3).decode())
r2.close()
PYEOF

cat > "$WORK/mirror_argparse_obj.py" <<'PYEOF'
import argparse
p = argparse.ArgumentParser("probe")
p.add_argument("name")
p.add_argument("-n", "--num", type=int, default=3)
ns = p.parse_args(["hello", "-n", "5"])
print(ns.name)
print(ns.num)
ns2 = p.parse_args(["world"])
print(ns2.name)
print(ns2.num)
print(len(p.format_usage()) > 0)
print(len(p.format_help()) > 0)
PYEOF

cat > "$WORK/mirror_argparse_ns_write.py" <<'PYEOF'
import argparse
p = argparse.ArgumentParser("probe")
p.add_argument("name")
p.add_argument("-n", "--num", type=int, default=3)
ns = p.parse_args(["hello", "-n", "5"])
ns.name = "changed"
print(ns.name)
ns.num = 42
print(ns.num)
ns.extra = "new"
print(ns.extra)
ns.num += 8
print(ns.num)
print(ns.name)
PYEOF

cat > "$WORK/mirror_logging_obj.py" <<'PYEOF'
import logging
log = logging.getLogger("probe")
log.setLevel(logging.DEBUG)
print(log.getEffectiveLevel())
log.info("hello %s", "world")
log.warning("careful")
log.log(logging.ERROR, "boom")
print(logging.DEBUG)
PYEOF

cat > "$WORK/mirror_os.py" <<'PYEOF'
import os
print(os.name)
print(os.sep)
print(os.getcwd() == os.getcwd())
print(os.getpid() > 0)
print(os.getenv("PSA_PROBE_KEY"))
print(os.getenv("PSA_PROBE_MISSING", "fallback"))
print(os.getenv("PSA_PROBE_MISSING"))
os.putenv("PSA_PROBE_SET", "yes")
print(os.getenv("PSA_PROBE_SET"))
os.unsetenv("PSA_PROBE_SET")
print(os.getenv("PSA_PROBE_SET", "gone"))
print(len(os.listdir(".")) >= 0)
os.mkdir("psa_os_probe_dir")
print("psa_os_probe_dir" in os.listdir("."))
os.rmdir("psa_os_probe_dir")
print("psa_os_probe_dir" in os.listdir("."))
print(len(os.environ) > 0)
PYEOF

cat > "$WORK/mirror_attrs.py" <<'PYEOF'
import math, string, socket, re, os, logging
print(math.pi == 3.141592653589793)
print(math.e == 2.718281828459045)
print(math.tau == 6.283185307179586)
print(math.inf > 1.0)
print((math.inf - math.inf) != (math.inf - math.inf))
print(math.nan != math.nan)
print(string.digits)
print(string.ascii_lowercase)
print(string.ascii_uppercase)
print(string.ascii_letters)
print(string.hexdigits)
print(string.octdigits)
print(string.punctuation)
print(len(string.whitespace) == 6)
print(len(string.printable) > 90)
print(socket.AF_INET)
print(socket.AF_INET6)
print(socket.SOCK_STREAM)
print(socket.SOCK_DGRAM)
print(socket.SOL_SOCKET)
print(int(re.IGNORECASE))
print(int(re.MULTILINE))
print(int(re.DOTALL))
print(int(re.ASCII))
print(int(re.VERBOSE))
print(os.name)
print(os.sep)
print(logging.DEBUG)
print(logging.INFO)
print(logging.WARNING)
print(logging.ERROR)
print(logging.CRITICAL)
PYEOF

cat > "$WORK/mirror_struct_obj.py" <<'PYEOF'
import struct
print(struct.calcsize(">h"))
print(struct.calcsize("@ih"))
data = struct.pack(">h", 258)
print(len(data))
print(data[0])
print(data[1])
t = struct.unpack(">h", data)
print(t[0])
vals = struct.unpack_from(">2h", struct.pack(">3h", 10, 20, 30), 2)
print(vals[0])
print(vals[1])
v2 = struct.unpack_from(">h", struct.pack(">h", 77))
print(v2[0])
buf = struct.pack("8s", b"abcdefgh")
_b = bytearray(buf)
struct.pack_into(">h", _b, 1, 258)
buf2 = bytes(_b)
print(len(buf2))
print(buf2[0])
print(buf2[1])
print(buf2[2])
print(buf2[3])
it = list(struct.iter_unpack(">h", struct.pack(">3h", 1, 2, 3)))
print(len(it))
print(it[0][0])
print(it[2][0])
s = struct.Struct(">ih")
print(s.size)
print(s.format)
d2 = s.pack(7, 300)
print(len(d2))
u = s.unpack(d2)
print(u[0])
print(u[1])
u2 = s.unpack_from(d2)
print(u2[0])
sh = struct.Struct(">h")
u3 = sh.unpack_from(d2, 4)
print(u3[0])
_b2 = bytearray(buf)
s.pack_into(_b2, 0, 1, 2)
b3 = bytes(_b2)
print(b3[0])
print(b3[4])
print(b3[5])
print(b3[6])
it2 = list(s.iter_unpack(d2))
print(len(it2))
print(it2[0][1])
PYEOF

cat > "$WORK/mirror_httpclient_obj.py" <<'PYEOF'
import http.client
conn = http.client.HTTPConnection("127.0.0.1", 18725)
print(conn.host)
print(conn.port)
conn.request("GET", "/hello")
resp = conn.getresponse()
print(resp.status)
print(resp.getheader("X-Psa"))
print(resp.read().decode())
resp.close()
conn2 = http.client.HTTPConnection("127.0.0.1", 18725, 5)
conn2.request("POST", "/echo", "abc123", {"X-Psa": "hdr"})
r2 = conn2.getresponse()
print(r2.status)
print(r2.read(2).decode())
print(r2.read().decode())
print(r2.getheader("X-Psa", "abc123"))
r2.close()
conn.close()
conn2.close()
secure = http.client.HTTPSConnection("example.com")
print(secure.host)
print(secure.port)
secure.close()
plain = http.client.HTTPConnection("example.com")
print(plain.port)
plain.close()
PYEOF

cat > "$WORK/mirror_elif_temps.py" <<'PYEOF'
n = 0
s = "b"
if s == "a":
    out = s + "-first"
    print(out)
elif s + "" == "b":
    out = s + "-second"
    print(out)
else:
    out = s + "-third"
    print(out)
k = "zz"
r = k + "?"
if n > 0:
    r = k + "-pos"
    print(r)
elif k + "y" == "zzy":
    r = k + "-elif"
    print(r)
else:
    r = k + "-else"
    print(r)
m = 100
w = "init"
if n > 0:
    w = w + "-pos"
    print(w)
elif (m := n + 7) == 7:
    w = w + "-elif"
    print(w)
else:
    w = w + "-else"
    print(w)
print(m)
print(w)
PYEOF

run_probe probe_socket_obj "$WORK/mirror_socket_obj.py"
run_probe probe_urllib_obj "$WORK/mirror_urllib_obj.py"
run_probe probe_struct_obj "$WORK/mirror_struct_obj.py"
run_probe probe_httpclient_obj "$WORK/mirror_httpclient_obj.py"
run_probe probe_argparse_obj "$WORK/mirror_argparse_obj.py"
run_probe probe_argparse_ns_write "$WORK/mirror_argparse_ns_write.py"
run_probe probe_os "$WORK/mirror_os.py" freshcwd
run_probe probe_attrs "$WORK/mirror_attrs.py"
run_probe probe_elif_temps "$WORK/mirror_elif_temps.py"

# logging: stdout diff via run_probe, plus the log lines
# themselves must carry the messages on stderr (format
# parity is the logging SLA harness's concern, not this
# one's).
run_probe probe_logging_obj "$WORK/mirror_logging_obj.py"
if grep -q "hello" "$WORK/probe_logging_obj.err"; then
    echo "PASS(probe_logging_obj stderr)"
else
    echo "FAIL(probe_logging_obj stderr): no log text"; cat "$WORK/probe_logging_obj.err"
    FAILURES=$((FAILURES + 1))
fi

# ---- negative probes: emit must fail loudly ----
neg_probe() {
    local stem=$1 needle=$2
    if "$PSA_BIN" emit "$stem.psa" > /dev/null 2> "$WORK/$stem.neg.err"; then
        echo "FAIL($stem): emit succeeded, expected loud refusal"
        FAILURES=$((FAILURES + 1))
        return
    fi
    if grep -q "$needle" "$WORK/$stem.neg.err"; then
        echo "PASS($stem)"
    else
        echo "FAIL($stem): refusal text missing '$needle'"; cat "$WORK/$stem.neg.err"
        FAILURES=$((FAILURES + 1))
    fi
}
neg_probe probe_neg_method "no method \`frobnicate\`"
neg_probe probe_neg_attr "no attribute \`bogus\`"
neg_probe probe_neg_ospath "no attribute \`path\`"
neg_probe probe_neg_struct_fn "no function \`frobnicate\`"
neg_probe probe_neg_struct_method "no method \`frobnicate\`"
neg_probe probe_neg_struct_attr "no attribute \`bogus\`"
neg_probe probe_neg_httpclient_method "no method \`frobnicate\`"
neg_probe probe_neg_httpclient_attr "no attribute \`bogus\`"
neg_probe probe_neg_httpclient_ctor "one to three positional arguments"
neg_probe probe_neg_httpclient_kwarg "found \`=\`"

# ---- runtime negative: resp.getheaders() is wired to
# the .sla refusal stub and must panic 77323 (GAP-net
# N-3), never fabricate a value ----
if ! "$PSA_BIN" emit probe_httpclient_neg_runtime.psa > "$WORK/probe_httpclient_neg_runtime.sla" 2> "$WORK/probe_httpclient_neg_runtime.emit.err"; then
    echo "FAIL(probe_httpclient_neg_runtime): psa emit"; cat "$WORK/probe_httpclient_neg_runtime.emit.err"
    FAILURES=$((FAILURES + 1))
elif ! (cd "$WORK" && "$SA" build-exe probe_httpclient_neg_runtime.sla -o probe_httpclient_neg_runtime.bin) > "$WORK/probe_httpclient_neg_runtime.build.log" 2>&1; then
    echo "FAIL(probe_httpclient_neg_runtime): sa build-exe"; tail -5 "$WORK/probe_httpclient_neg_runtime.build.log"
    FAILURES=$((FAILURES + 1))
else
    timeout 30 "$WORK/probe_httpclient_neg_runtime.bin" > "$WORK/probe_httpclient_neg_runtime.out" 2> "$WORK/probe_httpclient_neg_runtime.err"
    NEG_RC=$?
    if [ $NEG_RC -eq 0 ]; then
        echo "FAIL(probe_httpclient_neg_runtime): exited 0 (getheaders was swallowed)"
        FAILURES=$((FAILURES + 1))
    elif grep -q "77323" "$WORK/probe_httpclient_neg_runtime.err"; then
        echo "PASS(probe_httpclient_neg_runtime)"
    else
        echo "FAIL(probe_httpclient_neg_runtime): panic 77323 not in stderr"; cat "$WORK/probe_httpclient_neg_runtime.err"
        FAILURES=$((FAILURES + 1))
    fi
fi

if [ $FAILURES -eq 0 ]; then
    echo "EMITTER WIRING HARNESS: PASS"
else
    echo "EMITTER WIRING HARNESS: FAIL ($FAILURES)"
    exit 1
fi
