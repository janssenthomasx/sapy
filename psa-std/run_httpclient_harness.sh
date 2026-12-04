#!/bin/bash
# psa_std httpclient harness: splices
# probe_httpclient.psa's emitted runtime (main
# cut) + httpclient.sla + the harness main, builds
# with the box's sa, and runs it against a stub
# CPython HTTP server on 127.0.0.1:18716
# (endpoints: /hello, /echo). A CPython
# http.client mirror performs the identical
# operations; stdout is diffed byte for byte.
# Negative phases: getheaders (77323) and
# getresponse-before-request (77321) must each
# exit non-zero. Run on the box after syncing sapy.
set -u
SCI=${SCI:-/media/vdb/sa_all/sci}
SAPY=${SAPY:-/media/vdb/sa_all/sapy}
SA=${SA:-$SCI/zig-out/bin/sa}
PSA_BIN=${PSA_BIN:-/media/vdb/sapy-tails/target/release/psa}
cd "$SAPY/psa-std" || exit 1
WORK=${WORK:-$(mktemp -d /tmp/psa-httpclient-harness.XXXXXX)}
mkdir -p "$WORK"
export SA_STD_DIR=$SCI/sa_std
export SLA_STD_DIR=${SLA_STD_DIR:-$SAPY/../sla/sla_std}
export SA_PLUGIN_DEV=1
export SLA_NO_FRESHNESS_CACHE=1

# ---- phase 0: stub HTTP server ----
cat > "$WORK/stub_http.py" <<'PYEOF'
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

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
        else:
            self._send(404, "nope")
    def do_POST(self):
        if self.path == "/echo":
            n = int(self.headers.get("Content-Length", "0"))
            self._send(200, self.rfile.read(n).decode())
        else:
            self._send(404, "nope")

ThreadingHTTPServer(("127.0.0.1", 18716), H).serve_forever()
PYEOF
python3 - <<'PYEOF'
import socket, sys
s = socket.socket()
s.settimeout(0.2)
if s.connect_ex(("127.0.0.1", 18716)) == 0:
    print("port 18716 already in use; refusing to run")
    sys.exit(1)
s.close()
PYEOF
if [ $? -ne 0 ]; then exit 1; fi
python3 "$WORK/stub_http.py" &
STUB_PID=$!
trap 'kill $STUB_PID 2>/dev/null' EXIT
python3 - <<'PYEOF'
import time, urllib.request, sys
for _ in range(50):
    try:
        urllib.request.urlopen("http://127.0.0.1:18716/hello", timeout=2).read()
        sys.exit(0)
    except Exception:
        time.sleep(0.1)
print("stub server did not come up")
sys.exit(1)
PYEOF
if [ $? -ne 0 ]; then echo "FAIL: stub server"; exit 1; fi

# ---- build ----
"$PSA_BIN" emit probe_httpclient.psa > "$WORK/probe_full.sla" || { echo "FAIL: psa emit"; exit 1; }
awk '/^fn main/{exit} {print}' "$WORK/probe_full.sla" > "$WORK/probe_nomain.sla"
for name in main neg_main neg2_main; do
    cat "$WORK/probe_nomain.sla" httpclient.sla "harness_httpclient_${name}.sla" > "$WORK/combined_${name}.sla"
    (cd "$WORK" && "$SA" build-exe "combined_${name}.sla" -o "harness_${name}") || { echo "FAIL: build $name"; exit 1; }
done

# ---- phase 1: mirror ----
"$WORK/harness_main" > "$WORK/actual.out" || { echo "FAIL: harness run"; exit 1; }
python3 - > "$WORK/expected.out" <<'PYEOF'
import http.client
conn = http.client.HTTPConnection("127.0.0.1", 18716, timeout=2.0)
print(conn.host)
print(conn.port)
conn.request("GET", "/hello")
resp = conn.getresponse()
print(resp.status)
print(resp.getheader("X-Psa"))
print(resp.read().decode())
resp.close()
conn2 = http.client.HTTPConnection("127.0.0.1", 18716)
conn2.request("POST", "/echo", body="abc123")
resp2 = conn2.getresponse()
print(resp2.status)
print(resp2.read(2).decode())
print(resp2.read().decode())
print(resp2.getheader("X-Psa", "abc123"))
resp2.close()
conn.close()
conn2.close()
PYEOF
if diff -u "$WORK/expected.out" "$WORK/actual.out"; then
    echo "HTTPCLIENT HARNESS: PASS"
else
    echo "HTTPCLIENT HARNESS: FAIL"
    exit 1
fi

# ---- negative phases ----
for name in neg_main neg2_main; do
    "$WORK/harness_${name}" > "$WORK/${name}.out" 2> "$WORK/${name}.err"
    NEG_RC=$?
    if [ $NEG_RC -eq 0 ]; then
        echo "FAIL: $name exited 0 (bad input was swallowed)"
        exit 1
    fi
    echo "HTTPCLIENT NEGATIVE $name: PASS (exit $NEG_RC)"
done
echo "HTTPCLIENT HARNESS: ALL PASS"
