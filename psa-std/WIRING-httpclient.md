# Wiring spec — `import http.client` (psa_std httpclient.sla)

Status: **implemented** (psa 1.0.0). The emitter wires
`import http.client` end to end: the module splices
httpclient.sla into the emitted program, the
constructors and method calls resolve to the .sla
functions below, and a same-named local .psa still
shadows the stdlib. The module name contains a dot;
it is treated like the other dotted stdlib names the
emitter already keys on (`os.path` style), with the
import spelling `http.client`. Verified end to end
by the p_import probe (`import http.client` +
HTTPConnection + request + getresponse +
resp.status + resp.read, rc=0).

## Where the wiring lives

- `psa-src/src/main.rs`, `is_std_module` (line 610):
  the matches! list includes `"http.client"`.
  From-imports inherit json's loud v1 refusal.
- `psa-src/src/emit.rs`, Emitter fields (lines 269-275):
  `std_httpclient` / `used_psa_httpclient` beside
  `std_string` / `used_psa_string`.
- emit.rs, Emitter construction (lines 859-860):
  initialised from `prog.std_imports` exactly as
  `std_string` is.
- emit.rs, module-text constant (line 16220):
  `PSA_HTTPCLIENT_SLA` beside PSA_STRING_SLA:
  `include_str!("../../../psa-std/httpclient.sla")`.
- emit.rs, assembly splice (lines 1474-1476): when
  `used_psa_httpclient`, PSA_HTTPCLIENT_SLA is
  spliced after the `used_psa_string` block.
- emit.rs, constructor intercept (lines 10157-10171):
  `std_ctor_kind_dotted` recognises
  `http.client.HTTPConnection(...)` /
  `HTTPSConnection(...)`.
- emit.rs, method table (lines 10308-10322): the
  connection / response method intercepts below.
- emit.rs, call rewrites (lines 10570-10579):
  `request` / `read` rewritten to the .sla calls.
- Extra sa_std import: httpclient.sla rides the
  same sa_http_client v2 surface urllib.sla
  already imports; no new externs.

## Constructor + method intercepts

`http.client.HTTPConnection(host[, port[,
timeout]])` and `HTTPSConnection(...)` are
constructor forms mapping to
`psa_httpclient_connection_new` /
`_new_port` / `_new_port_timeout` (and the
`https_` variants). Method calls on a connection
or response value are tracked as std objects
(GAP-net N-1): the .sla face is complete in
function form (record first argument, markers
`"psahttpconn"` / `"psahttpresp"`), with the
method table:

| psa method | httpclient.sla function |
|---|---|
| `conn.request(method, url[, body[, headers]])` | `psa_httpclient_connection_request` |
| `conn.getresponse()` | `psa_httpclient_connection_getresponse` |
| `conn.close()` | `psa_httpclient_connection_close` |
| `conn.host` / `conn.port` (attribute reads) | `psa_httpclient_connection_host` / `_port` |
| `resp.status` (attribute read) | `psa_httpclient_response_status` |
| `resp.read([n])` | `psa_httpclient_response_read` / `_read_n` |
| `resp.getheader(name[, default])` | `psa_httpclient_response_getheader` / `_getheader_default` |
| `resp.close()` | `psa_httpclient_response_close` |
| `resp.getheaders()` / `resp.info()` / `resp.reason` | runtime refusal: wired to `psa_httpclient_response_getheaders` / `_info` / `_reason`, which panic 77323 at run time (GAP-net N-3) — not an emit error; do not wire to a fabricated value |

`resp.getheaders()` therefore compiles and builds,
and refuses loudly at run time with PANIC 77323
(verified by the p_import_neg probe: emit rc=0,
build rc=0, run rc=139, PANIC 77323).
