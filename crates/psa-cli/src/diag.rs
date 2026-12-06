//! Structured diagnostics for psa (clear-error-feedback project,
//! stage 1). One `Diagnostic` object per error; the human text and
//! the NDJSON form are both renderings of it, so they can never
//! drift apart (ERROR-FORMAT-DESIGN.md sections 2-4).
//!
//! Pipeline stages build diagnostics through `Diagnostic::lex`,
//! `::parse` and `::emit`, which classify the historical message
//! text against the template registry (diag_registry.rs) to attach
//! a stable code, a rule name, and -- where written -- a note, a
//! hint and a cleaned-up message. Codes are stable and never
//! reused; unregistered messages fall back to a per-stage
//! unclassified code rather than losing the diagnostic.

use std::fmt;

use crate::ast::SourceAnchor;

/// Which pipeline stage produced the diagnostic. `Internal` is a
/// psa bug, not a user error (design section 2); `Runtime` is used
/// only by `psa explain` renderings of panic codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Lex,
    Parse,
    Emit,
    Runtime,
    Host,
    Internal,
}

impl Kind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Kind::Lex => "lex",
            Kind::Parse => "parse",
            Kind::Emit => "emit",
            Kind::Runtime => "runtime",
            Kind::Host => "host",
            Kind::Internal => "internal",
        }
    }
}

/// One source position. `col` is `Some` when the reporting
/// stage knew the column (P0a sourcemap: the lexer and AST now
/// carry real columns; P0b: parse errors raised by
/// `Parser::expect` carry the offending token's column); it
/// stays `None` for positions built from a line number alone,
/// and the text rendering keeps its old `:line` form in that
/// case. `snippet` is the source line text at the position
/// when the caller had the source at hand (filled by the
/// driver, which owns the file text); the text rendering prints
/// it with a `^` caret under `col` when both are present.
/// The JSON shape is unchanged. (P3: `snippet` is also the psa
/// side of a dual host diagnostic; `None` when no line text was
/// available, e.g. a multi-file segment — see hostdiag.)
#[derive(Debug, Clone)]
pub struct Site {
    pub line: u32,
    pub col: Option<u32>,
    pub role: String,
    pub snippet: Option<String>,
    /// G-24: 0-based byte offset of the position within its file
    /// (map-file parse positions). `None` for positions that have
    /// no byte offset (psa-source sites, generated-segment sites,
    /// query sites). Rendered in JSON only when present; the text
    /// rendering keeps its `--> line:col` form.
    pub byte_offset: Option<u64>,
}

impl Site {
    pub fn new(line: u32, role: &str) -> Site {
        Site {
            line,
            col: None,
            role: role.to_string(),
            snippet: None,
            byte_offset: None,
        }
    }

    /// A site with a known column (P0a sourcemap).
    pub fn at(line: u32, col: u32, role: &str) -> Site {
        Site {
            line,
            col: Some(col),
            role: role.to_string(),
            snippet: None,
            byte_offset: None,
        }
    }

    /// Attach the source line text for the text rendering's
    /// excerpt + caret. The caret points at `col`; when the
    /// site has no column the excerpt prints without a caret.
    pub fn with_snippet(mut self, snippet: String) -> Site {
        self.snippet = Some(snippet);
        self
    }

    /// Attach a 0-based byte offset (G-24, map-file parse
    /// positions): the offset is kept alongside the converted
    /// 1-based line/column so JSON consumers can pin the exact
    /// byte while humans read line/column.
    pub fn with_byte_offset(mut self, offset: u64) -> Site {
        self.byte_offset = Some(offset);
        self
    }
}

#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub code: String,
    pub rule: String,
    pub kind: Kind,
    pub file: Option<String>,
    pub sites: Vec<Site>,
    pub message: String,
    pub note: Option<String>,
    pub hint: Option<String>,
    /// G-20 explain-only metadata: the panic family of a runtime
    /// code (`runtime-core`, `json`, ...) and the CPython exception
    /// it surfaces as. `None` for every real diagnostic; rendered
    /// in JSON only.
    pub category: Option<String>,
    pub cp_surface: Option<String>,
    /// G-20 explain-only: the `clean` rendering of a registry
    /// template (the text `shown as:` line). `message` keeps the raw
    /// template; `None` for every real diagnostic.
    pub shown_as: Option<String>,
    /// P3: the captured host invocation behind a PSA-H003
    /// (its parsed diagnostics carry their own mappings).
    /// `None` for every non-host diagnostic.
    pub host: Option<crate::hostdiag::HostReport>,
    /// P3: the top-level mapping of the host failure — the
    /// first diagnostic's mapping, or the whole-report outcome
    /// when the host produced no parsable diagnostic. `None`
    /// for every non-host diagnostic.
    pub mapping: Option<crate::hostdiag::MappingOutcome>,
}

/// One row of the message-template registry (generated; see
/// diag_registry.rs). `pattern` is the verbatim format template of
/// an err/perr/eerr call site, with `{...}` placeholders.
pub struct RegistryEntry {
    pub kind: Kind,
    pub pattern: &'static str,
    pub code: &'static str,
    pub rule: &'static str,
    pub note: Option<&'static str>,
    pub hint: Option<&'static str>,
    pub clean: Option<&'static str>,
    pub internal: bool,
}

/// Split a template into literal segments around `{...}`
/// placeholders.
fn segments(pattern: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = pattern;
    loop {
        match rest.find('{') {
            None => {
                out.push(rest);
                break;
            }
            Some(i) => match rest[i..].find('}') {
                Some(j) => {
                    out.push(&rest[..i]);
                    rest = &rest[i + j + 1..];
                }
                None => {
                    out.push(rest);
                    break;
                }
            },
        }
    }
    out
}

/// Literal length of a template: the total length of its literal
/// segments (placeholders excluded). Used by `classify_at` to pick the
/// most specific matching entry (G-39).
fn literal_len(pattern: &str) -> usize {
    segments(pattern).iter().map(|s| s.len()).sum()
}

/// Match `msg` against a registry `pattern`. On success returns the
/// captured placeholder fillings in order. A pattern without
/// placeholders requires exact equality; otherwise the first/last
/// literal segments anchor at the start/end when non-empty and the
/// middle segments must appear in order.
fn match_template(pattern: &str, msg: &str) -> Option<Vec<String>> {
    let segs = segments(pattern);
    if segs.len() == 1 {
        return if segs[0] == msg {
            Some(Vec::new())
        } else {
            None
        };
    }
    let mut caps: Vec<String> = Vec::new();
    let mut pos = 0usize;
    for (idx, seg) in segs.iter().enumerate() {
        if seg.is_empty() {
            if idx == segs.len() - 1 {
                caps.push(msg[pos..].to_string());
            }
            continue;
        }
        if idx == 0 {
            if !msg.starts_with(seg) {
                return None;
            }
            pos = seg.len();
            continue;
        }
        if idx == segs.len() - 1 && !pattern.ends_with('}') {
            if !msg.ends_with(seg) {
                return None;
            }
            let end = msg.len() - seg.len();
            if end < pos {
                return None;
            }
            caps.push(msg[pos..end].to_string());
            pos = msg.len();
            continue;
        }
        match msg[pos..].find(seg) {
            Some(off) => {
                caps.push(msg[pos..pos + off].to_string());
                pos += off + seg.len();
            }
            None => return None,
        }
    }
    if pos != msg.len() && !pattern.ends_with('}') {
        return None;
    }
    Some(caps)
}

/// Fill a `clean` template's placeholders with captured values, in
/// order. The generator guarantees the counts agree.
fn fill(template: &str, caps: &[String]) -> String {
    let segs = segments(template);
    if segs.len() == 1 {
        return template.to_string();
    }
    let mut out = String::new();
    for (i, seg) in segs.iter().enumerate() {
        out.push_str(seg);
        if i < caps.len() {
            out.push_str(&caps[i]);
        }
    }
    out
}

/// Shared hint texts (G-32): the fallback / internal hints live
/// in exactly one place. `classify` (runtime) and `explain_compile`
/// (main.rs) both read these, so the two surfaces cannot drift.
/// The use-after templates use `{name}` / `{use_line}` /
/// `{move_line}` placeholders filled with `.replace`, so the
/// same text serves runtime (real names/lines) and explain
/// (placeholder words) without a second copy.
pub const UNCLASSIFIED_HINT: &str =
    "this error is not in the diagnostic registry yet; please report it with the source file";
pub const INTERNAL_HINT: &str = "please report this with the source file";
pub const USE_AFTER_MOVE_HINT: &str =
    "re-bind `{name}` before line {use_line}, or bind a copy at line {move_line}";
pub const USE_AFTER_DEL_HINT: &str = "re-bind `{name}` before line {use_line}";

/// Classify a pipeline message: find its most specific registry entry
/// and build the diagnostic. Falls back to a per-stage unclassified code
/// (the message is preserved verbatim) when nothing matches.
fn classify(kind: Kind, line: u32, role: &str, msg: &str) -> Diagnostic {
    classify_at(kind, line, None, role, msg)
}

/// `classify` with a known column: the primary site is built
/// with `col` (P0a sourcemap).
fn classify_at(kind: Kind, line: u32, col: Option<u32>, role: &str, msg: &str) -> Diagnostic {
    let site = match col {
        Some(c) => Site::at(line, c, role),
        None => Site::new(line, role),
    };
    // Specificity-first (G-39, DEF-PSA-CLASSIFY-SHADOW): among all entries
    // whose pattern matches, pick the one with the longest literal text;
    // registry order breaks ties. First-match used to let a generic entry
    // (PSA-E4075, "{}.{} takes {} positional argument(s) in v1") shadow
    // module-specific ones (PSA-E4005 and friends) whose messages it also
    // matches. Message text and hints are untouched: only the winning
    // entry -- and therefore the code -- can change, and only where two
    // entries match the same message (see the unit test below).
    let mut best: Option<(&RegistryEntry, Vec<String>)> = None;
    let mut best_len = 0usize;
    for e in crate::diag_registry::REGISTRY.iter() {
        if e.kind != kind {
            continue;
        }
        if let Some(caps) = match_template(e.pattern, msg) {
            let lit = literal_len(e.pattern);
            if best.is_none() || lit > best_len {
                best_len = lit;
                best = Some((e, caps));
            }
        }
    }
    if let Some((e, caps)) = best {
        let message = match e.clean {
            Some(clean) => fill(clean, &caps),
            None => msg.to_string(),
        };
        return Diagnostic {
            code: e.code.to_string(),
            rule: e.rule.to_string(),
            kind: if e.internal { Kind::Internal } else { kind },
            file: None,
            sites: vec![site.clone()],
            message,
            note: e.note.map(|s| s.to_string()),
            hint: e.hint.map(|s| s.to_string()),
            category: None,

            cp_surface: None,

            shown_as: None,

            host: None,
            mapping: None,
        };
    }
    // Unclassified fallbacks. A message that calls itself internal
    // is a psa bug even when its exact text is unregistered.
    if kind == Kind::Emit && (msg.starts_with("internal error:") || msg.starts_with("internal:")) {
        return Diagnostic {
            code: "PSA-E6009".to_string(),
            rule: "internal-unclassified".to_string(),
            kind: Kind::Internal,
            file: None,
            sites: vec![site.clone()],
            message: msg.to_string(),
            note: Some("this is a psa internal error, not a problem in your code".to_string()),
            hint: Some(INTERNAL_HINT.to_string()),
            category: None,

            cp_surface: None,

            shown_as: None,

            host: None,
            mapping: None,
        };
    }
    let (code, rule) = match kind {
        Kind::Lex => ("PSA-L900", "unclassified-lex-error"),
        Kind::Parse => ("PSA-P900", "unclassified-parse-error"),
        _ => ("PSA-E9000", "unclassified-emit-error"),
    };
    // Unclassified fallbacks carry one generic hint (G-03): the
    // message is unregistered, so the user is told to report it
    // instead of being left with a bare error line.
    Diagnostic {
        code: code.to_string(),
        rule: rule.to_string(),
        kind,
        file: None,
        sites: vec![site],
        message: msg.to_string(),
        note: None,
        hint: Some(UNCLASSIFIED_HINT.to_string()),
        category: None,

        cp_surface: None,

        shown_as: None,

        host: None,
        mapping: None,
    }
}

/// Host rules: the actual (code, rule) pairs the driver emits,
/// with a one-line summary and an actionable hint. `Diagnostic::host`
/// attaches the hint automatically, and `psa explain` renders this
/// same table (G-01/G-02). The old explain table named
/// `host-file-error` / `host-pipeline-error`, rules that never appear
/// in real output; those names are gone. (code, rule, summary, hint)
pub static HOST_RULES: &[(&str, &str, &str, &str)] = &[
    ("PSA-H002", "cannot-read-file", "a file could not be read", "check the path exists and is readable by psa"),
    ("PSA-H002", "invalid-utf8", "the .psa source file is not valid UTF-8", "remove or re-encode the invalid byte; the file must be valid UTF-8"),
    ("PSA-H002", "cannot-write-file", "a file could not be written", "check the directory exists and is writable by psa"),
    ("PSA-H002", "cannot-copy-file", "a file could not be copied", "check the destination directory exists and is writable by psa"),
    ("PSA-H002", "cannot-read-module", "an imported module file could not be read", "check the module file exists next to the importing file and is readable"),
    ("PSA-H002", "not-a-psa-file", "the input is not a .psa file", "pass a .psa source file"),
    ("PSA-H002", "runtime-file-foreign", "the runtime module path holds a foreign file psa refuses to overwrite", "move the existing file aside; psa needs this path for its generated runtime module"),
    ("PSA-H003", "cannot-run-host", "the sla binary could not be started", "set PSA_SLA to the sla binary"),
    ("PSA-H003", "host-output-missing", "the host reported success but produced no output.bin", "re-run with --no-cache; if it still happens, run the sla command by hand and check .sa_cache/build-exe"),
    ("PSA-H003", "host-pipeline-failed", "the sla/sa host pipeline failed", "run `psa emit` on the source to inspect the generated code; if it looks right, the failure is below psa"),
    ("PSA-H004", "circular-import", "modules import each other in a cycle", "break the cycle: move the shared definition into a third module and import it from both sides"),
    ("PSA-H005", "module-top-level", "a module top level holds something other than defs, classes and literal assignments", "keep module top levels to defs, classes and literal assignments; move other statements into a function"),
    ("PSA-H006", "module-class-collision", "two modules define a class of the same name (the class registry is program-wide in v1)", "rename one of the two classes so the names no longer collide"),
    ("PSA-H007", "from-import-collision", "a from-import collides with an existing definition", "rename the from-import or the existing definition so the names no longer collide"),
    ("PSA-H008", "from-import-class-alias", "a class cannot be aliased by a from-import in v1", "import the class by its plain name, or import the module and qualify the class"),
    ("PSA-H009", "from-import-name-collision", "a from-import collides with an existing imported name", "rename the from-import or the earlier imported name so they no longer collide"),
    ("PSA-H010", "from-import-std-module", "from-imports of psa_std modules are not supported; use `import` and call through the module", "use `import <module>` and call its functions through the module instead of a from-import"),
    ("PSA-H012", "io-error", "the source map file could not be read", "check the map path exists and is readable by psa"),
    ("PSA-H012", "bad-map", "the source map file could not be parsed", "the map file is not a valid .psa-map.json; re-generate it with psa check or psa build-exe"),
    ("PSA-H012", "unsupported-version", "the source map version is not supported by this psa", "re-generate the map with the current psa; the map was written by another map format version"),
    ("PSA-H012", "stale-map", "the source map is stale: a source file changed since the map was written", "re-generate the map; a source file changed since the map was written"),
    ("PSA-H012", "not-in-map", "the queried source file is not listed in the source map", "check the --psa file path matches a source listed in the map"),
    ("PSA-H012", "source-index-out-of-range", "a resolved source index exceeds the map format's range", "the map lists more sources than the map format can index; split the build so no single map exceeds 65535 sources"),
    ("PSA-H013", "map-too-large", "the source map file exceeds the 16 MiB size limit", "split the build so no single map exceeds 16 MiB; the map is refused without being parsed"),
    ("PSA-H014", "broken-pipe", "stdout output could not be written because the output pipe was closed", "keep the output reader open until psa finishes, or redirect the output to a file"),
    ("PSA-H014", "current-dir-unknown", "the current working directory could not be determined", "change to a directory that exists and rebuild; the working directory was removed during the build"),
];

impl Diagnostic {
    pub fn lex(line: u32, msg: &str) -> Diagnostic {
        classify(Kind::Lex, line, "offending-token", msg)
    }

    /// `lex` with a known column (P0a sourcemap).
    pub fn lex_at(line: u32, col: u32, msg: &str) -> Diagnostic {
        classify_at(Kind::Lex, line, Some(col), "offending-token", msg)
    }

    pub fn parse(line: u32, msg: &str) -> Diagnostic {
        classify(Kind::Parse, line, "found-token", msg)
    }

    /// Parse error at a known column (P0b): same as `parse`, but
    /// the primary site carries the offending token's 1-based
    /// character column. Used by `Parser::expect`. (P0a's
    /// `parse_at` alias was dropped in the merge — no callers;
    /// `classify_at` stays as the shared helper.)
    pub fn parse_col(line: u32, col: u32, msg: &str) -> Diagnostic {
        let mut d = classify(Kind::Parse, line, "found-token", msg);
        if let Some(s) = d.sites.first_mut() {
            s.col = Some(col);
        }
        d
    }

    pub fn emit(line: u32, msg: &str) -> Diagnostic {
        classify(Kind::Emit, line, "error", msg)
    }

    /// `emit` with a known column (P0a sourcemap).
    pub fn emit_at(line: u32, col: u32, msg: &str) -> Diagnostic {
        classify_at(Kind::Emit, line, Some(col), "error", msg)
    }

    /// Host / CLI / IO diagnostic with an explicit code (main.rs).
    /// The hint comes from HOST_RULES when the (code, rule) pair
    /// is listed there, so every call site and `psa explain`
    /// render the same hint (G-02); call sites must not repeat
    /// the hint inline.
    pub fn host(code: &str, rule: &str, message: String) -> Diagnostic {
        let hint = HOST_RULES
            .iter()
            .find(|(c, r, _, _)| *c == code && *r == rule)
            .map(|(_, _, _, h)| h.to_string());
        Diagnostic {
            code: code.to_string(),
            rule: rule.to_string(),
            kind: Kind::Host,
            file: None,
            sites: Vec::new(),
            message,
            note: None,
            hint,
            category: None,

            cp_surface: None,

            shown_as: None,

            host: None,
            mapping: None,
        }
    }

    /// Attach a captured host report (P3: main.rs host failure).
    pub fn with_host(mut self, host: crate::hostdiag::HostReport) -> Diagnostic {
        self.host = Some(host);
        self
    }

    /// Attach the top-level mapping of a host failure (P3).
    pub fn with_mapping(mut self, mapping: crate::hostdiag::MappingOutcome) -> Diagnostic {
        self.mapping = Some(mapping);
        self
    }

    /// Append a psa-source site with column + snippet (P3: the
    /// psa side of a dual host diagnostic).
    pub fn with_psa_site(mut self, line: u32, col: u32, snippet: Option<String>) -> Diagnostic {
        let mut site = Site::new(line, "psa-source");
        site.col = Some(col);
        site.snippet = snippet;
        self.sites.push(site);
        self
    }

    /// use-after-move (emit.rs check_alive): the one diagnostic
    /// with two structured sites in v1 (design section 3).
    /// Ruling #8 (sourcemap P0): the use and move sites are full
    /// `Site`s, so the caller supplies the name-span columns; the
    /// `file` is filled in by the caller (emit's `check_alive`
    /// resolves it from `Ctx.sources`).
    pub fn use_after_move(name: &str, use_site: Site, move_site: Site) -> Diagnostic {
        let (use_line, move_line) = (use_site.line, move_site.line);
        Diagnostic {
            code: "PSA-E1001".to_string(),
            rule: "use-after-move".to_string(),
            kind: Kind::Emit,
            file: None,
            sites: vec![use_site, move_site],
            message: format!("use of `{}` after it was moved", name),
            note: Some(
                "container assignment moves the value; the binding is dead until it is re-bound"
                    .to_string(),
            ),
            hint: Some(
                USE_AFTER_MOVE_HINT
                    .replace("{name}", name)
                    .replace("{use_line}", &use_line.to_string())
                    .replace("{move_line}", &move_line.to_string()),
            ),
            category: None,

            cp_surface: None,

            shown_as: None,

            host: None,
            mapping: None,
        }
    }

    /// use-after-del (emit.rs check_not_deleted). Block 3: like
    /// use-after-move, the caller supplies full `Site`s, so both
    /// the use and the del site carry their real columns when the
    /// emitter had them (the del anchor is stored at the `del`
    /// statement; the use anchor comes from the name span or the
    /// emission anchor -- see check_not_deleted).
    pub fn use_after_del(name: &str, use_site: Site, del_site: Site) -> Diagnostic {
        let use_line = use_site.line;
        Diagnostic {
            code: "PSA-E1002".to_string(),
            rule: "use-after-del".to_string(),
            kind: Kind::Emit,
            file: None,
            sites: vec![use_site, del_site],
            message: format!("use of `{}` after `del`", name),
            note: Some("Python raises NameError for a name used after `del`".to_string()),
            hint: Some(
                USE_AFTER_DEL_HINT
                    .replace("{name}", name)
                    .replace("{use_line}", &use_line.to_string()),
            ),
            category: None,

            cp_surface: None,

            shown_as: None,

            host: None,
            mapping: None,
        }
    }

    /// Append a site (e.g. the import statement for module errors).
    pub fn with_site(mut self, line: u32, role: &str) -> Diagnostic {
        self.sites.push(Site::new(line, role));
        self
    }

    /// Append a site with a known column (P0a sourcemap).
    pub fn with_site_at(mut self, line: u32, col: u32, role: &str) -> Diagnostic {
        self.sites.push(Site::at(line, col, role));
        self
    }

    /// Attach an import statement's site (diag block 3, slice
    /// 3e): line + column when the anchor carries a real column,
    /// line-only for a synthetic or column-less anchor -- a
    /// column is never invented.
    pub fn with_import_site(mut self, anchor: SourceAnchor) -> Diagnostic {
        if !anchor.is_synthetic() && anchor.col >= 1 {
            self.sites.push(Site::at(anchor.line, anchor.col, "import"));
        } else {
            self.sites.push(Site::new(anchor.line, "import"));
        }
        self
    }

    /// Fill the primary site's column (P0a sourcemap): for a
    /// diagnostic built line-only by a stage that later learns
    /// the column (e.g. the parser re-anchoring an f-string
    /// diagnostic). No-op when there is no site.
    pub fn with_col(mut self, col: u32) -> Diagnostic {
        if let Some(s) = self.sites.first_mut() {
            s.col = Some(col);
        }
        self
    }

    /// Attach the primary site's source line text (P0a
    /// sourcemap): the text rendering prints it with a caret
    /// under the column. No-op when there is no site.
    pub fn with_snippet(mut self, snippet: String) -> Diagnostic {
        if let Some(s) = self.sites.first_mut() {
            s.snippet = Some(snippet);
        }
        self
    }

    pub fn with_note(mut self, note: String) -> Diagnostic {
        self.note = Some(match self.note {
            Some(old) => format!("{}; {}", old, note),
            None => note,
        });
        self
    }

    pub fn with_hint(mut self, hint: String) -> Diagnostic {
        self.hint = Some(hint);
        self
    }

    /// Attach the source file name when the pipeline did not know
    /// it (main.rs knows the path; lex/parse/emit do not).
    pub fn fill_file(&mut self, file: &str) {
        if self.file.is_none() {
            self.file = Some(file.to_string());
        }
    }

    /// Attach the source line text to every site that lacks one.
    /// Lex errors already carry their snippet from
    /// `lexer::err_at`; parse/emit errors only know (file, line,
    /// col), so the driver fills the excerpt here (P0a corpus
    /// README: "parse diagnostics get their excerpt only once
    /// main.rs attaches it (P3 wiring)" — the wiring lands with
    /// this integration). Reads the file named by `self.file`
    /// once; silently leaves snippets empty when the file cannot
    /// be read (synthetic diagnostic, removed file). Never
    /// overwrites a snippet already present, and never invents
    /// text for a line-0 (synthetic) site.
    pub fn fill_snippets(&mut self) {
        let Some(f) = self.file.clone() else {
            return;
        };
        let Ok(text) = std::fs::read_to_string(&f) else {
            return;
        };
        for site in &mut self.sites {
            if site.snippet.is_none() && site.line >= 1 {
                if let Some(line) = text.lines().nth((site.line as usize).saturating_sub(1)) {
                    site.snippet = Some(line.to_string());
                }
            }
        }
    }

    /// Human rendering (design section 3):
    ///   error[PSA-E1001]: <message>
    ///     --> file:line:col          (col only when known)
    ///      | <source line text>      (only when a snippet is attached)
    ///      |  ^                      (caret under col; single caret —
    ///                                 Site carries no span end)
    ///      = site: <role> (line N[:C])   (for each extra site)
    ///   note: ...
    ///   hint: ...
    /// Without a column the header keeps the old `file:line`
    /// form and no excerpt is printed: the rendering never
    /// invents a column. A snippet counts one character per
    /// Unicode scalar for caret alignment (tabs are not
    /// expanded).
    ///
    /// P3 host rendering (design §3.4 dual presentation) replaces
    /// the `-->` block with one psa/sla/map block per host
    /// diagnostic, then the host output verbatim:
    ///   error[PSA-H003]: <message>
    ///   psa --> demo.psa:2:1
    ///   | def pick(flag):
    ///   sla --> demo.sla:2581 (fn __py_pick)
    ///   map: demo.psa-map.json (mapping: function-level — …)
    ///   host output (verbatim):
    ///   <host stdout+stderr, verbatim>
    ///   hint: ...
    /// The host text is never edited, translated or summarised;
    /// only trailing newlines are stripped for framing.
    pub fn render_text(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("error[{}]: {}\n", self.code, self.message));
        if let Some(host) = &self.host {
            if host.diagnostics.is_empty() {
                self.render_mapping_block(&mut out, self.mapping.as_ref());
            } else {
                for d in &host.diagnostics {
                    self.render_mapping_block(&mut out, d.mapping.as_ref());
                }
            }
            let verbatim = host.verbatim();
            if !verbatim.is_empty() {
                out.push_str("host output (verbatim):\n");
                out.push_str(&verbatim);
                out.push('\n');
            }
            if let Some(note) = &self.note {
                out.push_str(&format!("note: {}\n", note));
            }
            if let Some(hint) = &self.hint {
                out.push_str(&format!("hint: {}\n", hint));
            }
            return out.trim_end_matches('\n').to_string();
        }
        if let Some(primary) = self.sites.first() {
            match (&self.file, primary.col) {
                (Some(f), Some(c)) => {
                    out.push_str(&format!("  --> {}:{}:{}\n", f, primary.line, c))
                }
                (Some(f), None) => out.push_str(&format!("  --> {}:{}\n", f, primary.line)),
                (None, Some(c)) => {
                    out.push_str(&format!("  --> line {}:{}\n", primary.line, c))
                }
                (None, None) => out.push_str(&format!("  --> line {}\n", primary.line)),
            }
            render_site_excerpt(&mut out, primary);
            for s in &self.sites[1..] {
                match s.col {
                    Some(c) => {
                        out.push_str(&format!("   = site: {} (line {}:{})\n", s.role, s.line, c))
                    }
                    None => out.push_str(&format!("   = site: {} (line {})\n", s.role, s.line)),
                }
                render_site_excerpt(&mut out, s);
            }
        }
        if let Some(note) = &self.note {
            out.push_str(&format!("note: {}\n", note));
        }
        if let Some(hint) = &self.hint {
            out.push_str(&format!("hint: {}\n", hint));
        }
        out.trim_end_matches('\n').to_string()
    }

    /// One psa/sla/map block of the dual presentation. `mapping`
    /// is the diagnostic's own outcome; when it is missing (a
    /// caller forgot to resolve) nothing psa-side is printed —
    /// the verbatim host output below still carries the error,
    /// and no position is ever invented.
    fn render_mapping_block(
        &self,
        out: &mut String,
        mapping: Option<&crate::hostdiag::MappingOutcome>,
    ) {
        let Some(m) = mapping else {
            return;
        };
        use crate::hostdiag::MappingStatus;
        match m.status {
            MappingStatus::Mapped | MappingStatus::FunctionLevel => {
                if let Some(line) = m.psa_line {
                    // The psa file comes from the mapping itself
                    // (a module hit names the module file); the
                    // diagnostic's own file is the main-file
                    // fallback (name-bridge hits).
                    let psa_file = m.psa_file.as_ref().or(self.file.as_ref());
                    match (psa_file, m.psa_col) {
                        (Some(f), Some(c)) => {
                            out.push_str(&format!("psa --> {}:{}:{}\n", f, line, c))
                        }
                        (Some(f), None) => {
                            out.push_str(&format!("psa --> {}:{}\n", f, line))
                        }
                        (None, _) => out.push_str(&format!("psa --> line {}\n", line)),
                    }
                    if let Some(snippet) = &m.snippet {
                        out.push_str(&format!("| {}\n", snippet));
                    }
                } else {
                    out.push_str("psa --> unmapped (reason: no-psa-line)\n");
                }
            }
            MappingStatus::Unmapped => {
                let reason = m.reason.unwrap_or("no-host-location");
                out.push_str(&format!("psa --> unmapped (reason: {})\n", reason));
            }
        }
        if let (Some(f), Some(l)) = (&m.generated_file, m.generated_line) {
            // Label by the generated file's kind: a `.sa`
            // position is not a `.sla` position, and the label
            // must not pretend otherwise.
            let label = if f.ends_with(".sa") { "sa" } else { "sla" };
            match &m.generated_fn {
                Some(name) => match &m.segment_origin {
                    Some(origin) => out.push_str(&format!(
                        "{} --> {}:{} (fn {}, segment origin={})\n",
                        label, f, l, name, origin
                    )),
                    None => {
                        out.push_str(&format!("{} --> {}:{} (fn {})\n", label, f, l, name))
                    }
                },
                None => out.push_str(&format!("{} --> {}:{}\n", label, f, l)),
            }
        }
        out.push_str(&format!(
            "map: {} (mapping: {} — {})\n",
            m.map_file,
            m.status.as_str(),
            m.note
        ));
    }

    /// NDJSON rendering (design section 4.2): one object, fields
    /// in schema order; optional fields are omitted when absent.
    /// P3 adds the design §3.4 `host` / `mapping` objects; old
    /// fields keep their meaning (sites carries the psa-source
    /// site when a mapping resolved, and stays empty when the
    /// host failure is unmapped).
    pub fn render_json(&self) -> String {
        let mut out = String::new();
        out.push('{');
        out.push_str(&format!("\"code\":{}", json_str(&self.code)));
        out.push_str(&format!(",\"rule\":{}", json_str(&self.rule)));
        out.push_str(&format!(",\"kind\":{}", json_str(self.kind.as_str())));
        if let Some(category) = &self.category {
            out.push_str(&format!(",\"category\":{}", json_str(category)));
        }
        if let Some(cp) = &self.cp_surface {
            out.push_str(&format!(",\"cp_surface\":{}", json_str(cp)));
        }
        if let Some(f) = &self.file {
            out.push_str(&format!(",\"file\":{}", json_str(f)));
        }
        out.push_str(",\"sites\":[");
        for (i, s) in self.sites.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let col = match s.col {
                Some(c) => c.to_string(),
                None => "null".to_string(),
            };
            out.push_str(&format!(
                "{{\"line\":{},\"col\":{}",
                s.line,
                col
            ));
            // G-24: the 0-based byte offset of a map-file parse
            // position, kept next to the converted 1-based
            // line/column; omitted when the site has none.
            if let Some(b) = s.byte_offset {
                out.push_str(&format!(",\"byte_offset\":{}", b));
            }
            out.push_str(&format!(",\"role\":{}", json_str(&s.role)));
            if let Some(snippet) = &s.snippet {
                out.push_str(&format!(",\"snippet\":{}", json_str(snippet)));
            }
            out.push('}');
        }
        out.push(']');
        out.push_str(&format!(",\"message\":{}", json_str(&self.message)));
        if let Some(shown) = &self.shown_as {
            out.push_str(&format!(",\"shown_as\":{}", json_str(shown)));
        }
        if let Some(host) = &self.host {
            out.push_str(&format!(",\"host\":{}", host.render_json()));
        }
        if let Some(mapping) = &self.mapping {
            out.push_str(&format!(",\"mapping\":{}", mapping.render_json()));
        }
        if let Some(note) = &self.note {
            out.push_str(&format!(",\"note\":{}", json_str(note)));
        }
        if let Some(hint) = &self.hint {
            out.push_str(&format!(",\"hint\":{}", json_str(hint)));
        }
        out.push('}');
        out
    }

    pub fn render(&self, format: ErrFormat) -> String {
        match format {
            ErrFormat::Text => self.render_text(),
            ErrFormat::Json => self.render_json(),
        }
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.render_text())
    }
}

/// Print a site's source excerpt + caret for the text
/// rendering (P0a sourcemap). Nothing prints when the site
/// carries no snippet; the caret prints only when the site
/// also carries a column, positioned under that column (one
/// space per preceding Unicode scalar; tabs not expanded).
fn render_site_excerpt(out: &mut String, s: &Site) {
    if let Some(snippet) = &s.snippet {
        out.push_str(&format!("   | {}\n", snippet));
        if let Some(c) = s.col {
            let pad = " ".repeat(c.saturating_sub(1) as usize);
            out.push_str(&format!("   | {}^\n", pad));
        }
    }
}

impl std::error::Error for Diagnostic {}

/// The `--error-format` / `PSA_ERROR_FORMAT` selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrFormat {
    Text,
    Json,
}

impl ErrFormat {
    pub fn parse(s: &str) -> Option<ErrFormat> {
        match s {
            "text" => Some(ErrFormat::Text),
            "json" => Some(ErrFormat::Json),
            _ => None,
        }
    }
}

/// Look up a compile-time code (PSA-L/P/E/H...) in the registry,
/// for `psa explain`. Returns the registry row, if any.
pub fn lookup_compile_code(code: &str) -> Option<&'static RegistryEntry> {
    crate::diag_registry::REGISTRY.iter().find(|e| e.code == code)
}

/// Minimal JSON string escaping (no serde dependency in psa).
/// Shared with srcmap.rs (map serialization uses the same escaper
/// so both JSON writers stay identical) and with `hostdiag`'s
/// renderers.
pub(crate) fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // G-03: unclassified fallbacks (L900 / P900 / E9000) carry one
    // generic hint, and it renders in both formats.
    #[test]
    fn fallback_carries_generic_hint() {
        for (kind, code) in [
            (Kind::Lex, "PSA-L900"),
            (Kind::Parse, "PSA-P900"),
            (Kind::Emit, "PSA-E9000"),
        ] {
            let d = classify(
                kind,
                1,
                "error",
                "some message that matches no registry entry xyzzy",
            );
            assert_eq!(d.code, code);
            let hint = d.hint.as_deref().unwrap_or("");
            assert!(
                hint.contains("not in the diagnostic registry yet"),
                "fallback {} hint missing: {:?}",
                code,
                d.hint
            );
            assert!(d.render_text().contains("hint:"), "text lacks hint: on {}", code);
            assert!(d.render_json().contains("\"hint\":"), "JSON lacks hint on {}", code);
        }
    }

    // G-12: the f-string Str arm message (emit.rs) is registered
    // as PSA-E5091, so it never falls to PSA-E9000. The arm is
    // unreachable from user source (see KNOWN-GAPS.md), so this
    // unit test -- not a .psa negative -- pins the mapping.
    #[test]
    fn str_arm_message_classifies_e5091() {
        let d = classify(
            Kind::Emit,
            2,
            "error",
            "a dynamically-built string cannot appear in a formatted f-string field (only string literals become dynamic strings)",
        );
        assert_eq!(d.code, "PSA-E5091");
        assert_eq!(d.rule, "fstring-dynamic-string");
        let hint = d.hint.as_deref().unwrap_or("");
        assert!(
            hint.contains("string literal"),
            "E5091 hint missing: {:?}",
            d.hint
        );
        assert_eq!(
            d.message,
            "a dynamically-built string cannot appear in a formatted f-string field (only string literals become dynamic strings)"
        );
        assert!(d.render_text().contains("hint:"), "text lacks hint:");
        assert!(d.render_json().contains("\"hint\":"), "JSON lacks hint");
    }

    // G-32: the f-string debug-field tail message (lexer.rs) is
    // registered as PSA-L032, so it never falls to PSA-L900. The
    // arm is unreachable from user source (see KNOWN-GAPS.md),
    // so this unit test -- not a .psa negative -- pins the mapping.
    #[test]
    fn fstring_debug_field_tail_classifies_l032() {
        let d = classify(
            Kind::Lex,
            2,
            "offending-token",
            "expected '!', ':' or '}' after '=' in f-string debug field",
        );
        assert_eq!(d.code, "PSA-L032");
        assert_eq!(d.rule, "fstring-debug-field-tail");
        let hint = d.hint.as_deref().unwrap_or("");
        assert!(
            hint.contains("debug field"),
            "L032 hint missing: {:?}",
            d.hint
        );
        assert_eq!(
            d.message,
            "expected '!', ':' or '}' after '=' in f-string debug field"
        );
        assert!(d.render_text().contains("hint:"), "text lacks hint:");
        assert!(d.render_json().contains("\"hint\":"), "JSON lacks hint");
    }

    // G-44: the nested-def internal error message (emit.rs) is
    // registered as PSA-E6012, so it never falls to PSA-E6009. The
    // arm is unreachable from user source (see KNOWN-GAPS.md),
    // so this unit test -- not a .psa negative -- pins the mapping.
    // The message carries no def name: clean hides details by
    // design (G-31 X4), so pattern and clean agree at 0 placeholders
    // after the G-44 metadata fix.
    #[test]
    fn nested_def_classifies_e6012() {
        let d = classify(
            Kind::Emit,
            2,
            "error",
            "internal error: nested def reached emission without closure conversion",
        );
        assert_eq!(d.code, "PSA-E6012");
        assert_eq!(d.rule, "internal-nested-def-emission");
        let hint = d.hint.as_deref().unwrap_or("");
        assert!(
            hint.contains("report"),
            "E6012 hint missing: {:?}",
            d.hint
        );
        assert_eq!(
            d.message,
            "internal error in psa (not a problem in your code)"
        );
        assert!(d.render_text().contains("hint:"), "text lacks hint:");
        assert!(d.render_json().contains("\"hint\":"), "JSON lacks hint");
    }

    // G-26: the expression-nesting depth limit classifies as
    // PSA-P064, so it never falls to PSA-P900. The message
    // carries the limit and the actual depth.
    #[test]
    fn depth_limit_classifies_p064() {
        let d = classify(
            Kind::Parse,
            1,
            "found-token",
            "nesting is too deep (depth 257 exceeds the maximum of 256)",
        );
        assert_eq!(d.code, "PSA-P064");
        assert_eq!(d.rule, "expression-nesting-too-deep");
        let hint = d.hint.as_deref().unwrap_or("");
        assert!(
            hint.contains("smaller pieces"),
            "P064 hint missing: {:?}",
            d.hint
        );
        assert_eq!(
            d.message,
            "nesting is too deep (depth 257 exceeds the maximum of 256)"
        );
        assert!(d.render_text().contains("hint:"), "text lacks hint:");
        assert!(d.render_json().contains("\"hint\":"), "JSON lacks hint");
    }

    // Fill every `{...}` placeholder of a pattern with `filler`.
    fn instantiate(pattern: &str, filler: &str) -> String {
        let mut out = String::new();
        let mut rest = pattern;
        loop {
            match rest.find('{') {
                None => {
                    out.push_str(rest);
                    break;
                }
                Some(i) => match rest[i..].find('}') {
                    Some(j) => {
                        out.push_str(&rest[..i]);
                        out.push_str(filler);
                        rest = &rest[i + j + 1..];
                    }
                    None => {
                        out.push_str(rest);
                        break;
                    }
                },
            }
        }
        out
    }

    // G-39 (DEF-PSA-CLASSIFY-SHADOW): no registry entry is shadowed.
    // classify_at picks the longest-literal match, so instantiating any
    // entry's own pattern must classify back to that entry -- including
    // the 8 E4 arg-count codes that PSA-E4075 used to swallow, and
    // PSA-E4038 whose trailing placeholder is empty for re.escape.
    // Two fillers: "x" (names/numbers) and "" (empty trailing values).
    #[test]
    fn no_registry_entry_is_shadowed() {
        for e in crate::diag_registry::REGISTRY.iter() {
            for filler in ["x", ""] {
                let msg = instantiate(e.pattern, filler);
                let d = classify(e.kind, 1, "error", &msg);
                assert_eq!(
                    d.code, e.code,
                    "pattern {} (filler {:?}) classifies as {} (rule {}), expected {}",
                    e.pattern, filler, d.code, d.rule, e.code
                );
            }
        }
    }

    // G-39: the 8 shadowed E4 arg-count messages classify to their own
    // codes now; the generic entry still wins where nothing more
    // specific exists.
    #[test]
    fn shadowed_e4_arg_counts_classify_to_their_own_codes() {
        for (msg, code) in [
            (
                "math.sqrt takes exactly 1 positional argument(s) in v1",
                "PSA-E4005",
            ),
            (
                "csv.reads takes exactly 1 positional argument(s) in v1",
                "PSA-E4009",
            ),
            (
                "logging.getLogger takes exactly 1 positional argument(s) in v1",
                "PSA-E4013",
            ),
            (
                "collections.Counter takes exactly 1 positional argument(s) in v1",
                "PSA-E4017",
            ),
            (
                "functools.wraps takes exactly 1 positional argument(s) in v1",
                "PSA-E4021",
            ),
            (
                "base64.b64encode takes exactly 1 positional argument(s) in v1",
                "PSA-E4028",
            ),
            (
                "re.escape takes 1 positional argument(s) in v1",
                "PSA-E4038",
            ),
            (
                "pickle.dumps takes exactly 1 positional argument(s) in v1",
                "PSA-E4062",
            ),
        ] {
            let d = classify(Kind::Emit, 2, "error", msg);
            assert_eq!(d.code, code, "message {:?} classified as {}", msg, d.code);
        }
        let d = classify(
            Kind::Emit,
            2,
            "error",
            "widget.frobnicate takes 2 positional argument(s) in v1",
        );
        assert_eq!(d.code, "PSA-E4075");
    }
}
