//! psa — the SA-Py compiler driver (v0.1).
//!
//! Pipeline: .psa source -> lexer/parser (subset) -> type inference ->
//! SLA source -> the `sla` binary's pipeline (check / SA emission) ->
//! the `sa` toolchain (build-exe). The psa layer never claims a feature
//! it cannot carry through that whole chain.

mod annotation_profile;
mod ast;
mod diag;
mod diag_registry;
mod emit;
mod hostdiag;
mod lexer;
mod minijson;
mod panic_codes;
mod parser;
mod srcmap;

use diag::{json_str, Diagnostic, ErrFormat};
use std::path::{Path, PathBuf};
use std::process::{exit, Command};

fn main() {
    let raw: Vec<String> = std::env::args().collect();
    // Global --error-format flag (design section 4.1): accepted
    // before or after the subcommand, as `--error-format=json` or
    // `--error-format json`; PSA_ERROR_FORMAT is the env fallback.
    // Every diagnostic psa prints goes through it.
    // PSA_ERROR_FORMAT is the env fallback for --error-format.
    // The env value is only consulted when no --error-format
    // flag is given on the command line (G-21 / G18-05): a
    // set-but-invalid env value is a loud usage failure, never a
    // silent fallback to text. (ErrFormat::parse is exact-match
    // "text"/"json".)
    let env_format_raw = std::env::var("PSA_ERROR_FORMAT").ok();
    let mut format = env_format_raw
        .as_deref()
        .and_then(ErrFormat::parse)
        .unwrap_or(ErrFormat::Text);
    let mut cli_format = false;
    // --no-cache (unified contract v2, muse 32772): accepted before or
    // after the subcommand / file, like --error-format; stripped here
    // and carried into run(). Only check / build-exe forward it.
    let mut no_cache = false;
    let mut args: Vec<String> = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        let a = raw[i].clone();
        if a == "--error-format" {
            match raw.get(i + 1).and_then(|v| ErrFormat::parse(v)) {
                Some(f) => {
                    format = f;
                    cli_format = true;
                    i += 2;
                }
                None => {
                    usage_fail(format, "psa: --error-format needs a value (text|json)", false);
                }
            }
            continue;
        }
        if let Some(v) = a.strip_prefix("--error-format=") {
            match ErrFormat::parse(v) {
                Some(f) => {
                    format = f;
                    cli_format = true;
                }
                None => {
                    usage_fail(format, &format!("psa: bad --error-format value `{}` (text|json)", v), false);
                }
            }
            i += 1;
            continue;
        }
        if a == "--no-cache" {
            no_cache = true;
            i += 1;
            continue;
        }
        args.push(a);
        i += 1;
    }
    // G-21 / G18-05: reject a set-but-invalid env value loudly
    // (PSA-H001, rc=2) when the flag did not override it. The
    // failure renders in text: no valid format is selected yet.
    if !cli_format {
        if let Some(raw) = env_format_raw.as_deref() {
            if ErrFormat::parse(raw).is_none() {
                usage_fail(
                    ErrFormat::Text,
                    &format!("psa: bad PSA_ERROR_FORMAT value `{}` (text|json)", raw),
                    false,
                );
            }
        }
    }
    if args.len() < 2 {
        usage_fail(format, "psa: missing command", true);
    }
    let cmd = args[1].as_str();
    // Rule 4 (§4.2): a non-compiling command given --no-cache must
    // fail loudly (rc=1), never silently ignore the flag.
    if no_cache && !matches!(cmd, "check" | "build-exe") {
        let msg = if cmd == "emit" {
            "Error: --no-cache only applies to commands that compile; psa emit only writes .sla and uses no cache".to_string()
        } else {
            format!("Error: --no-cache only applies to commands that compile; psa {} does not compile and uses no cache", cmd)
        };
        // G-32 / G31-03 (supersedes the G-19 text-form carve-out):
        // both formats render the same H001 diagnostic object, so
        // the rejection carries its stable code in text form too
        // (error[PSA-H001]: ...). The contract message template is
        // unchanged and rc stays 1. Text mode still prints the
        // usage text after the diagnostic; JSON mode suppresses it
        // so the output stays parseable.
        let d = Diagnostic::host("PSA-H001", "usage-error", msg)
            .with_hint("run `psa help` for usage".to_string());
        eprintln!("{}", d.render(format));
        if format != ErrFormat::Json {
            usage();
        }
        exit(1);
    }
    match cmd {
        "emit" | "check" | "build-exe" => {
            if args.len() < 3 {
                usage_fail(format, &format!("psa {}: missing .psa file", cmd), false);
            }
            // G-21 / G18-04: a flag-like token in the file slot
            // is a misplaced flag, not a file; reject it loudly
            // instead of reporting the flag as a missing file.
            if args[2].starts_with('-') {
                usage_fail(format, &format!("psa {}: expected a .psa file, got flag-like `{}`", cmd, args[2]), false);
            }
            // G-21 / G18-04: only the documented flags are
            // accepted after the file (-o / --map-out take values,
            // --embed-sources is bare); anything else is a loud
            // usage failure, never a silent ignore. (-o and
            // --map-out are parsed for all three commands today,
            // as before; only build-exe uses -o and only emit
            // uses --map-out.)
            validate_rest_args(&args[3..], &[("-o", true), ("--map-out", true), ("--embed-sources", false), ("--bounded-stdin", false), ("--bounded-argv-stdin", false), ("--stream-argv-stdin", false), ("--bounded-read-count", false), ("--checked-input", false)], cmd, format);
            let file = PathBuf::from(&args[2]);
            let out_path = parse_out(&args[3..]);
            // P2: `emit` writes a map only when asked
            // (--map-out); `check` / `build-exe` always write one
            // next to the generated .sla. --embed-sources embeds
            // the source text in the map instead of only its hash.
            let map_out = parse_map_out(&args[3..]);
            let embed_sources = has_flag(&args[3..], "--embed-sources");
            let bounded_stdin = has_flag(&args[3..], "--bounded-stdin");
            let bounded_args = has_flag(&args[3..], "--bounded-argv-stdin");
            let streaming = has_flag(&args[3..], "--stream-argv-stdin");
            let file_input = has_flag(&args[3..], "--bounded-read-count");
            let checked = has_flag(&args[3..], "--checked-input");
            if [bounded_stdin, bounded_args, streaming, file_input, checked].into_iter().filter(|f| *f).count() > 1 {
                usage_fail(format, "choose only one input profile", false);
            }
            let profile = if checked { Some(emit::bounded_stdin::Mode::Choice) }
                else if file_input { Some(emit::bounded_stdin::Mode::File) }
                else if streaming { Some(emit::bounded_stdin::Mode::Lines) }
                else if bounded_args { Some(emit::bounded_stdin::Mode::Argument) }
                else if bounded_stdin { Some(emit::bounded_stdin::Mode::Literal) }
                else { None };
            if let Err(mut d) = run(cmd, &file, out_path.as_deref(), map_out.as_deref(), embed_sources, no_cache, profile, format) {
                d.fill_file(&file.display().to_string());
                d.fill_snippets();
                // G-25 (1): the diagnostic render is a checked
                // stderr write: when stderr is broken too, exit 1
                // anyway instead of panicking in eprintln!.
                write_stderr_checked(&d.render(format));
                exit(1);
            }
        }
        "map-loc" => {
            // `psa map-loc <map.json> --psa <file>:<line> [--col N]`
            // or `--sla <line>` (SOURCEMAP-DESIGN §3.3): prints
            // JSON on stdout; exit 0 for a query result (including
            // an explicit unmapped result), 1 for map/lookup
            // errors, 2 for bad arguments.
            exit(map_loc(&args[2..], format));
        }
        "explain" => {
            if args.len() < 3 {
                usage_fail(format, "psa explain: missing code (e.g. `psa explain 77069`)", false);
            }
            // G-21 / G18-04: explain takes exactly one argument.
            validate_rest_args(&args[3..], &[], "explain", format);
            exit(explain(&args[2], format));
        }
        "version" | "--version" | "-V" => {
            // G-21 / G18-04: version takes no extra arguments.
            validate_rest_args(&args[2..], &[], "version", format);
            emit_stdout(
                concat!("psa 1.0.0 (sapy v1: D0-D7 complete: static + dynamic faces, kwargs/defaults, ordered dict, lambdas, classes with runtime class-attribute registry, tuples/sets/comprehensions, methods, exceptions with cross-function propagation, with/files, imports incl. psa_std json via `import json`, generators/coroutines, match, overflow guards; unified batch green on the SLA->SA text route; dual-face bench beats CPython)", "\n").as_bytes(),
                "the version",
                format,
            );
        }
        "help" | "--help" | "-h" => {
            // G-21 / G18-04: help takes no extra arguments.
            validate_rest_args(&args[2..], &[], "help", format);
            usage();
            write_stderr_checked("Experimental flags after the source file for emit/check/build-exe:\n  --bounded-stdin       1..8 literal bytes in sys.stdin.buffer.read(0..65)\n  --bounded-argv-stdin  source-guarded printable ASCII argument, 1..8 bytes\n  --stream-argv-stdin   first matching line or checked matching-line count; same argument guards\n  --bounded-read-count  one authorized regular file; ASCII alphanumeric basename; source cap <=65536 bytes\n  --checked-input       source-guarded listing, counting, bounded ASCII lines or one-file count/list/line display (display <=65536 or exact 262144-byte bound, optional ASCII NUL notice and one internal hyphen); optional checked bare stdin up to 262144 bytes; optional single exact file followed by stdin <=65536 each; optional count or list with or without a barrier of one explicitly granted ASCII file <=262144 bytes; explicit two-file action only after barrier, <=262144 per non-NUL ASCII file, each independently authorized; optional three-file count action only for non-leading-dash printable ASCII patterns <=8 with the same per-file limits; optional source-listed dash basename only in -- PATTERN FILE with existing read authorization; optional source-guarded redundant flag projection for explicit single-file commands; optionally admit one exact source-listed ASCII basename containing one interior dot; a matching pair of source limits may increase only that exact file to <=100000000 bytes, using one capped host buffer and 64 KiB display staging; separately, for an ordinary single-file basename with no literal alternatives, explicit source read(N+1) and len(data) > N may select 262145..100000000 bytes in display with binary notice or checked count/list; one exact source-listed dotted basename can have a strictly larger declared extent up to 100000000 when both read and guard test that name; the default, multi-file and mixed limits do not increase\nThese profiles do not grant permissions or provide general sys or file support.\n");
        }
        other => {
            usage_fail(format, &format!("psa: unknown command `{}`", other), true);
        }
    }
}

/// Usage-class failure (PSA-H001, G-08): a command-line usage
/// error. Prints the diagnostic in the selected format and exits
/// 2 (the exit code is unchanged). In text mode the usage text
/// follows when `show_usage` is set, as before; in JSON mode only
/// the diagnostic object is printed, so the output stays
/// parseable. The --no-cache refusal is NOT routed here (it exits
/// 1, not 2), but it builds the same H001 diagnostic object, so
/// the code appears in text form there too; the contract message
/// template is verbatim.
fn usage_fail(fmt: ErrFormat, message: &str, show_usage: bool) -> ! {
    let d = Diagnostic::host("PSA-H001", "usage-error", message.to_string())
        .with_hint("run `psa help` for usage".to_string());
    eprintln!("{}", d.render(fmt));
    if show_usage && fmt == ErrFormat::Text {
        usage();
    }
    exit(2);
}

fn usage() {
    eprintln!(
        "usage: psa [--error-format=text|json] <command> <file.psa> [options]\n\nCommands:\n  emit      print the generated SLA source\n            [--map-out <path>] write the source map there (default: no map file)\n            [--embed-sources] embed source text in the map\n  check     type-check through the sla pipeline (writes <stem>.sla + <stem>.psa-map.json)\n            [--no-cache] bypass every cache for one run (forwarded to sla)\n  build-exe build a native executable (delegates to sla + sa)\n            [-o <output>] (default: ./<stem>)\n            [--no-cache] bypass every cache for one run (forwarded to sla)\n            (also copies <output>.psa-map.json next to the binary)\n  map-loc   query a .psa-map.json: psa map-loc <map.json> --psa <file>:<line> [--col N]\n            | --sla <line>  (prints JSON; see SOURCEMAP-DESIGN §3.3)\n  explain   explain a diagnostic or panic code (e.g. psa explain 77069)\n  version   print the psa version"
    );
}

/// G-25 (muse 34873 (3)): the single checked stdout write point.
/// Every stdout write in this crate goes through here: the caller
/// assembles the whole segment, then one write_all + flush.
/// EPIPE exits silently with 141 (pipe convention, no panic text,
/// no diagnostic); any other write error is returned so the caller
/// reports it as PSA-H014 (rc=1).
fn write_stdout(bytes: &[u8]) -> Result<(), std::io::Error> {
    use std::io::Write;
    let mut so = std::io::stdout().lock();
    match so.write_all(bytes).and_then(|_| so.flush()) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => exit(141),
        Err(e) => Err(e),
    }
}

/// G-25: write an assembled stdout segment; on a non-EPIPE failure
/// report PSA-H014 on stderr (selected format) and exit 1. Never
/// returns on error. Callers that return i32 use this in place of
/// println!; callers inside run() return Err instead (same code/rc).
fn emit_stdout(bytes: &[u8], what: &str, format: ErrFormat) {
    if let Err(e) = write_stdout(bytes) {
        stdout_write_failed(e, what, format);
    }
}

/// G-25: report a non-EPIPE stdout write failure as PSA-H014 on
/// stderr and exit 1. Never returns. The stderr write itself is
/// checked (see write_stderr_checked): if stderr is broken too,
/// exit 1 anyway (ruling (1): both streams broken still means a
/// non-zero exit, never a panic).
fn stdout_write_failed(e: std::io::Error, what: &str, format: ErrFormat) -> ! {
    let d = Diagnostic::host(
        "PSA-H014",
        "broken-pipe",
        format!("cannot write {} to stdout: {}", what, e),
    );
    write_stderr_checked(&d.render(format));
    exit(1);
}

/// G-25: a checked stderr write for diagnostics. eprintln! would
/// panic on a broken stderr (rc=101); this one silently drops the
/// text and lets the caller exit with the intended code.
fn write_stderr_checked(text: &str) {
    use std::io::Write;
    let stderr = std::io::stderr();
    let mut se = stderr.lock();
    let _ = writeln!(se, "{}", text);
}


fn parse_out(args: &[String]) -> Option<PathBuf> {
    let mut i = 0;
    while i < args.len() {
        if args[i] == "-o" && i + 1 < args.len() {
            return Some(PathBuf::from(&args[i + 1]));
        }
        i += 1;
    }
    None
}

/// `--map-out <path>` (or `--map-out=<path>`): where `emit`
/// writes the source map when explicitly asked for one.
fn parse_map_out(args: &[String]) -> Option<PathBuf> {
    parse_flag_value(args, "--map-out").map(PathBuf::from)
}

/// The value of `--flag <value>` or `--flag=<value>`, if present.
fn parse_flag_value(args: &[String], flag: &str) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        if args[i] == flag && i + 1 < args.len() {
            return Some(args[i + 1].clone());
        }
        if let Some(v) = args[i].strip_prefix(&format!("{}=", flag)) {
            return Some(v.to_string());
        }
        i += 1;
    }
    None
}

/// Whether a bare `--flag` is present in the arguments.
fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

/// CLI strictness (G-21 / G18-04): after the subcommand, only the
/// flags the command documents are accepted. An unknown flag, an
/// extra positional, or a value flag without a value is a loud
/// usage failure (PSA-H001, rc=2), never a silent ignore.
/// `known` lists (flag, takes_value). A space-separated value
/// must exist and must not look like another flag (a following
/// token starting with `-` is not a value — otherwise
/// `--map-out --embed-sources` would silently write a map file
/// literally named `--embed-sources`); an attached `=value` must
/// be non-empty.
fn validate_rest_args(rest: &[String], known: &[(&str, bool)], cmd: &str, format: ErrFormat) {
    let mut i = 0;
    while i < rest.len() {
        let a = &rest[i];
        // `--flag=value` form: only long flags take `=`.
        if a.starts_with("--") {
            if let Some(eq) = a.find('=') {
                let flag = &a[..eq];
                let value = &a[eq + 1..];
                match known.iter().find(|(f, _)| *f == flag) {
                    Some((_, true)) => {
                        if value.is_empty() {
                            usage_fail(format, &format!("psa {}: {} needs a value", cmd, flag), false);
                        }
                    }
                    Some((_, false)) => {
                        usage_fail(format, &format!("psa {}: flag {} takes no value", cmd, flag), false);
                    }
                    None => {
                        usage_fail(format, &format!("psa {}: unknown flag `{}`", cmd, flag), false);
                    }
                }
                i += 1;
                continue;
            }
        }
        match known.iter().find(|(f, _)| *f == a.as_str()) {
            Some((_, false)) => {
                i += 1;
            }
            Some((_, true)) => match rest.get(i + 1) {
                Some(v) if !v.is_empty() && !v.starts_with('-') => {
                    i += 2;
                }
                _ => {
                    usage_fail(format, &format!("psa {}: {} needs a value", cmd, a), false);
                }
            },
            None => {
                if a.starts_with('-') {
                    usage_fail(format, &format!("psa {}: unknown flag `{}`", cmd, a), false);
                } else {
                    usage_fail(format, &format!("psa {}: unexpected argument `{}`", cmd, a), false);
                }
            }
        }
    }
}

/// Byte offset of the first invalid UTF-8 byte -> (line, column).
/// Line is 1-based and counts b'\n' bytes; column is 1-based and
/// counts Unicode scalar values from the start of the line. The
/// prefix before the bad byte is valid UTF-8 by construction
/// (valid_up_to), so the character count is exact. The byte offset
/// itself is 0-based from the start of the file and is the primary
/// position; line/column are derived from it (G-23 / G18-08).
/// G-24: also used by srcmap.rs for map-file parse positions
/// (same conversion rule: 0-based byte offset in, 1-based
/// line/column out; line counts newlines, column counts Unicode
/// scalar values from the start of the line).
pub(crate) fn utf8_error_position(bytes: &[u8], offset: usize) -> (u32, u32) {
    let valid = &bytes[..offset];
    let line = 1 + valid.iter().filter(|&&b| b == b'\n').count() as u32;
    let line_start = valid
        .iter()
        .rposition(|&b| b == b'\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    let col = 1 + std::str::from_utf8(&valid[line_start..])
        .unwrap()
        .chars()
        .count() as u32;
    (line, col)
}

/// Read a .psa source file as UTF-8 text. An unreadable file keeps
/// the caller's rule (`cannot-read-file` / `cannot-read-module`)
/// with the OS error; a file that is not valid UTF-8 is reported
/// under the same code (PSA-H002) with the `invalid-utf8` rule
/// (G-23): the message carries the 0-based byte offset of the
/// first invalid byte and its 1-based line/column, the note states
/// the conversion, and the position is also attached as a
/// structured site so both formats render it from the same
/// numbers. The diagnostic's file is filled in here (the module
/// path for an imported module), so the site's line/column always
/// belong to the file named in the header.
fn read_psa_source(path: &Path, rule: &str, what: String) -> Result<String, Diagnostic> {
    let bytes = std::fs::read(path).map_err(|e| {
        Diagnostic::host("PSA-H002", rule, format!("{}: {}", what, e))
    })?;
    match String::from_utf8(bytes) {
        Ok(text) => Ok(text),
        Err(e) => {
            let offset = e.utf8_error().valid_up_to();
            let bytes = e.into_bytes();
            let (line, col) = utf8_error_position(&bytes, offset);
            let mut d = Diagnostic::host(
                "PSA-H002",
                "invalid-utf8",
                format!(
                    "{}: invalid UTF-8 at byte {} (line {}, column {})",
                    what, offset, line, col
                ),
            )
            .with_note(
                "byte offset is 0-based from the start of the file; line is 1-based; column is 1-based and counts Unicode scalar values from the start of the line"
                    .to_string(),
            )
            .with_site_at(line, col, "error");
            d.fill_file(&path.display().to_string());
            Err(d)
        }
    }
}

fn run(
    cmd: &str,
    file: &Path,
    out_path: Option<&Path>,
    map_out: Option<&Path>,
    embed_sources: bool,
    no_cache: bool,
    profile: Option<emit::bounded_stdin::Mode>,
    format: ErrFormat,
) -> Result<(), Diagnostic> {
    if file.extension().map(|e| e != "psa").unwrap_or(true) {
        return Err(Diagnostic::host(
            "PSA-H002",
            "not-a-psa-file",
            format!("{} is not a .psa file", file.display()),
        ));
    }
    // G-23 / G18-08: a .psa file that is not valid UTF-8 is
    // reported with its byte offset (invalid-utf8), not the bare
    // std "stream did not contain valid UTF-8" text.
    let src = read_psa_source(file, "cannot-read-file", format!("cannot read {}", file.display()))?;
    let toks = lexer::lex(&src)?;
    let mut p = parser::Parser::standalone_entry(toks);
    let mut prog = p.parse_program()?;
    // sources[0] is always the main file (P0b); merge_imports
    // appends each imported module file in first-load order.
    prog.sources.push(file.display().to_string());
    let base_dir = file
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let input = if let Some(mode) = profile {
        Some(emit::bounded_stdin::resolve(&mut prog, &base_dir, mode)?)
    } else {
        merge_imports(&mut prog, &base_dir)?;
        None
    };
    // P2: the map's `sources` header — one entry per .psa file
    // in the program (main first, merged modules after, in
    // first-load order; P0b `prog.sources`). Entry 0 reuses the
    // exact bytes already read; each module file is read and
    // hashed here (merge_imports read the same paths a moment
    // ago, so a read failure now is a loud driver error, never
    // a silent omission). Content is embedded only under
    // --embed-sources (default: null, path + sha only).
    let mut sources: Vec<srcmap::SourceEntry> = Vec::new();
    for (i, spath) in prog.sources.iter().enumerate() {
        let text = if i == 0 {
            src.clone()
        } else {
            std::fs::read_to_string(spath).map_err(|e| {
                Diagnostic::host(
                    "PSA-H002",
                    "cannot-read-file",
                    format!("cannot read {}: {}", spath, e),
                )
            })?
        };
        sources.push(srcmap::SourceEntry {
            path: spath.clone(),
            sha256: srcmap::sha256_hex(text.as_bytes()),
            content: if embed_sources { Some(text) } else { None },
        });
    }
    // The generated .sla and its map live next to the source,
    // same stem, different suffix (design §3.3; §6 un-decided 4:
    // the map copy travels with the product, not with the host
    // cache — see RESULT.md for the alignment point).
    let stem = file.file_stem().unwrap().to_string_lossy().into_owned();
    let dir = file.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("."));
    let sla_path = dir.join(format!("{}.sla", stem));
    let map_path = dir.join(format!("{}.psa-map.json", stem));
    let generated = sla_path.display().to_string();
    let (sla_src, runtime_src, map) = if input.is_some() {
        emit::emit_driver_program(&prog, sources, &generated, input)?
    } else {
        emit::emit_program_with_map(&prog, sources, &generated)?
    };
    if cmd == "emit" {
        // `emit` keeps its stdout-pipeline semantics: the SLA
        // goes to stdout and no map file is written unless
        // --map-out explicitly asks for one.
        // G-22 / G18-06: print! panics on a closed pipe (rc=101,
        // "failed printing to stdout: Broken pipe"); write
        // explicitly instead and report the failure as a clean
        // host diagnostic (PSA-H014, rc=1). On a stdout failure
        // return here (fail-fast): the runtime sibling and the
        // --map-out file must not be written, or they would point
        // at output that was never delivered.
        // G-25 / muse 34873 (3): the write now goes through the
        // single checked write point: EPIPE exits silently with
        // 141 (the G-22 H014/rc=1 shape survives only for
        // non-EPIPE errors); fail-fast is unchanged either way.
        if let Err(e) = write_stdout(sla_src.as_bytes()) {
            return Err(Diagnostic::host(
                "PSA-H014",
                "broken-pipe",
                format!("cannot write the generated SLA to stdout: {}", e),
            ));
        }
        // Stage B: `emit` also lands the runtime module beside
        // the source, so the printed program's @import resolves
        // when the text is saved next to it.
        write_runtime_sibling(&dir, &runtime_src)?;
        if let Some(mp) = map_out {
            srcmap::write_map_file(mp, &map).map_err(|e| {
                Diagnostic::host(
                    "PSA-H002",
                    "cannot-write-file",
                    format!("cannot write {}: {}", mp.display(), e),
                )
            })?;
        }
        return Ok(());
    }
    // Write the generated SLA next to the source and delegate.
    // `check` / `build-exe` always write the map alongside it
    // (same segment table, zero extra emission cost).
    std::fs::write(&sla_path, &sla_src).map_err(|e| {
        Diagnostic::host(
            "PSA-H002",
            "cannot-write-file",
            format!("cannot write {}: {}", sla_path.display(), e),
        )
    })?;
    // Stage B: the runtime module lands beside the generated
    // .sla before the host runs, so its @import resolves.
    write_runtime_sibling(&dir, &runtime_src)?;
    srcmap::write_map_file(&map_path, &map).map_err(|e| {
        Diagnostic::host(
            "PSA-H002",
            "cannot-write-file",
            format!("cannot write {}: {}", map_path.display(), e),
        )
    })?;
    let sla_bin = std::env::var("PSA_SLA").unwrap_or_else(|_| "sla".to_string());
    let mut command = Command::new(&sla_bin);
    command.arg(cmd);
    if no_cache {
        // Rule 1: forward --no-cache verbatim to the sla compile
        // call (sla <cmd> --no-cache <stem>.sla). The host
        // --no-incremental is propagated by the sla side; psa
        // does not pass it. SLA_NO_FRESHNESS_CACHE=1 below stays:
        // it only closes the freshness gate (face B) and must not
        // substitute for flag forwarding (faces A/C/D).
        command.arg("--no-cache");
    }
    command.arg(&sla_path);
    // Help the sla pipeline find sa_std when the caller has not pinned
    // it: walk ancestors of the source file for sci/sa_std or sa_std.
    if std::env::var_os("SA_STD_DIR").is_none() {
        // Candidates, in order: ancestors of the source file, ancestors
        // of the sla binary (the toolchain tree layout), the cwd.
        let mut found = find_sa_std(&dir);
        if found.is_none() && Path::new(&sla_bin).is_absolute() {
            if let Some(parent) = Path::new(&sla_bin).parent() {
                found = find_sa_std(parent);
            }
        }
        if found.is_none() {
            if let Ok(cwd) = std::env::current_dir() {
                found = find_sa_std(&cwd);
            }
        }
        if let Some(std_dir) = found {
            command.env("SA_STD_DIR", std_dir);
        }
    }
    // Same pinning for the SLA std tree: the emitted file imports
    // `sla_std/...`, which the host resolves through SLA_STD_DIR.
    // Unpinned, the delegation depended on the caller's cwd
    // ancestors happening to contain the tree, and an unreachable
    // std import surfaced as a bogus SyntaxError on an imported
    // struct literal (the BigInt case) instead of FileNotFound.
    if std::env::var_os("SLA_STD_DIR").is_none() {
        let mut found = find_sla_std(&dir);
        if found.is_none() && Path::new(&sla_bin).is_absolute() {
            if let Some(parent) = Path::new(&sla_bin).parent() {
                found = find_sla_std(parent);
            }
        }
        if found.is_none() {
            if let Ok(cwd) = std::env::current_dir() {
                found = find_sla_std(&cwd);
            }
        }
        if let Some(std_dir) = found {
            command.env("SLA_STD_DIR", std_dir);
        }
    }
    command.env("SLA_NO_FRESHNESS_CACHE", "1");
    // Rule 8 (key-based product location): snapshot the build-exe
    // cache entries before delegating, so the product can be
    // identified by the key directory this build produced or
    // refreshed — not by newest mtime. The delegation prints no
    // output path, so observation is the only key signal.
    let (cache_root, legacy_root) = build_exe_cache_roots(&dir);
    let cache_before = if cmd == "build-exe" {
        snapshot_output_bins(&[cache_root, legacy_root])
    } else {
        Vec::new()
    };
    // Same instant: the host rewrites its direct output (the
    // stem-named file in the build directory) only when it really
    // builds, so a direct output newer than this instant belongs
    // to this invocation.
    let build_started = std::time::SystemTime::now();
    // P3 (sourcemap design §3.5): capture the host's output
    // instead of inheriting stdio — psa can only map a failure
    // it can read. `output()` keeps the exit code semantics of
    // the old `status()` call; only the stdio routing changes.
    let output = command.output().map_err(|e| {
        Diagnostic::host(
            "PSA-H003",
            "cannot-run-host",
            format!("cannot run `{}`: {}", sla_bin, e),
        )
    })?;
    if output.status.success() {
        // Success: pass the host output straight through, byte
        // for byte (stdout to stdout, stderr to stderr), so
        // visible behaviour — e.g. deprecation notes — is
        // unchanged. (Interleaving between the two streams is
        // not preserved: capture cannot know it.)
        // G-25 (muse 34873 (1)): the host-output pass-through is
        // checked, never swallowed. A stdout failure reports
        // PSA-H014 to stderr and exits non-zero; the stderr
        // pass-through is tightened the same way, and when both
        // streams are broken the H014 return still exits 1 (the
        // diagnostic render in main() is a checked write, so no
        // panic). EPIPE is not silent here: the host output is a
        // report the caller must know was not delivered.
        use std::io::Write;
        let stdout = std::io::stdout();
        let mut so = stdout.lock();
        if let Err(e) = so.write_all(&output.stdout).and_then(|_| so.flush()) {
            return Err(Diagnostic::host(
                "PSA-H014",
                "broken-pipe",
                format!("cannot write host output to stdout: {}", e),
            ));
        }
        let stderr = std::io::stderr();
        let mut se = stderr.lock();
        if let Err(e) = se.write_all(&output.stderr).and_then(|_| se.flush()) {
            return Err(Diagnostic::host(
                "PSA-H014",
                "broken-pipe",
                format!("cannot write host output to stderr: {}", e),
            ));
        }
    } else {
        // Failure: parse the captured output and present the
        // dual diagnostic (host verbatim + psa mapping).
        // (P2's run() already defined `map_path` above; P3's
        // copy of that line is dropped here.)
        return Err(host_failure_diagnostic(
            cmd,
            &output,
            &prog,
            &src,
            &file.display().to_string(),
            &sla_src,
            &sla_path,
            &map_path,
        ));
    }
    if cmd == "build-exe" {
        // R1379: the text-road host leaves the binary at
        // <dir>/.sa_cache/build-exe/<hash>/output.bin, next to the
        // generated .sla. The previous lookup only searched the
        // SAB-era nested layout (.sla-cache/sab/.sa_cache/...),
        // which the text road never writes — build-exe reported
        // success and then failed to find its own product. The old
        // layout stays as a fallback for older hosts.
        let (cache, legacy) = build_exe_cache_roots(&dir);
        let direct_output = dir.join(&stem);
        let bin = locate_output_bin(&cache, &legacy, &cache_before, &direct_output, build_started, format).ok_or_else(|| {
            Diagnostic::host(
                "PSA-H003",
                "host-output-missing",
                "sla reported success but no output.bin was found under .sa_cache/build-exe".to_string(),
            )
        })?;
        let target = match out_path.map(|p| p.to_path_buf()) {
            Some(p) => p,
            // G-26 (G26-02): the current directory is a host
            // fact, not a constant -- if the working directory
            // was removed during the build, current_dir() fails
            // and psa must say so (PSA-H014) instead of panicking.
            None => match std::env::current_dir() {
                Ok(cwd) => cwd.join(&stem),
                Err(e) => {
                    return Err(Diagnostic::host(
                        "PSA-H014",
                        "current-dir-unknown",
                        format!("cannot determine the current working directory: {}", e),
                    ));
                }
            },
        };
        std::fs::copy(&bin, &target).map_err(|e| {
            Diagnostic::host(
                "PSA-H002",
                "cannot-copy-file",
                format!("cannot copy binary to {}: {}", target.display(), e),
            )
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(&target).unwrap().permissions();
            perms.set_mode(0o755);
            let _ = std::fs::set_permissions(&target, perms);
        }
        // P2: the map travels with the product — a copy sits next
        // to the executable so a debugger can find it from the
        // binary path alone (design §3.3). Same stem as the
        // binary, `.psa-map.json` suffix. (The copy inside the
        // host cache dir, next to output.bin, is deliberately NOT
        // made here: whether a map belongs in the cache layout is
        // design §6 un-decided 4, to align with the host side —
        // see RESULT.md.)
        let exe_map_path = PathBuf::from(format!("{}.psa-map.json", target.display()));
        std::fs::copy(&map_path, &exe_map_path).map_err(|e| {
            Diagnostic::host(
                "PSA-H002",
                "cannot-copy-file",
                format!(
                    "cannot copy source map to {}: {}",
                    exe_map_path.display(),
                    e
                ),
            )
        })?;
        // G-25 (muse 34873 (2)): the status line is a report, not
        // work: a failed write must not present a successful build
        // as a crash. EPIPE exits silently with 141 through the
        // single write point; any other error reports H014 (rc=1).
        // The built product and map stay on disk either way.
        if let Err(e) = write_stdout(format!("psa: built {}\n", target.display()).as_bytes()) {
            return Err(Diagnostic::host(
                "PSA-H014",
                "broken-pipe",
                format!("cannot write the build status line to stdout: {}", e),
            ));
        }
    }
    Ok(())
}

/// P3: build the dual (host verbatim + psa mapping) diagnostic
/// for a failed host invocation (design §3.4/§3.5).
///
/// 1. Parse the captured host output into diagnostics + residual
///    (`hostdiag::parse_host_output` — adapters eat what they
///    recognise; the rest stays verbatim in `host.raw`).
/// 2. Resolve each diagnostic against the P2 segment table when
///    `<stem>.psa-map.json` exists, else against the name bridge
///    (function-level) or to an honest unmapped outcome.
/// 3. Attach the report + top-level mapping to the PSA-H003; the
///    psa-source site mirrors the first mapping so JSON `sites`
///    and the text `psa -->` line agree.
///
/// The old H003 note ("the messages above come from … and refer
/// to the generated file …") is retired: the verbatim block is
/// now labelled, and the generated file + map file are named on
/// the `sla -->` / `map:` lines instead. Message, code, rule
/// and hint text are unchanged from the pre-P3 wording.
#[allow(clippy::too_many_arguments)]
fn host_failure_diagnostic(
    cmd: &str,
    output: &std::process::Output,
    prog: &ast::Program,
    psa_src: &str,
    psa_name: &str,
    sla_src: &str,
    sla_path: &Path,
    map_path: &Path,
) -> Diagnostic {
    let mut report = hostdiag::parse_host_output(
        "sla",
        cmd,
        output.status.code(),
        &output.stdout,
        &output.stderr,
    );
    // The P2 segment table, when one exists next to the
    // generated .sla (loaded + sha-verified by `SourceMap::load`;
    // a stale/corrupt map is a loud load error, never a silent
    // downgrade — see `hostdiag::reason::STALE_MAP` /
    // `BAD_MAP`). A missing map file is not an error: row-level
    // resolution then degrades explicitly (`MAP_UNAVAILABLE`).
    let (map, map_error) = if map_path.exists() {
        match srcmap::SourceMap::load(map_path) {
            Ok(m) => (Some(m), None),
            Err(e) => (None, Some(e)),
        }
    } else {
        (None, None)
    };
    let ctx = hostdiag::MapCtx {
        prog,
        psa_src,
        psa_file: psa_name.to_string(),
        sla_src,
        sla_file: sla_path.display().to_string(),
        map_file: map_path,
        map: map.as_ref(),
        map_error: map_error.as_ref(),
    };
    let mut top_mapping: Option<hostdiag::MappingOutcome> = None;
    if report.diagnostics.is_empty() {
        top_mapping = Some(hostdiag::resolve_empty_report(&report.raw, map_path));
    } else {
        for d in report.diagnostics.iter_mut() {
            let m = hostdiag::resolve_mapping(d, &ctx);
            if top_mapping.is_none() {
                top_mapping = Some(m.clone());
            }
            d.mapping = Some(m);
        }
    }
    let mut diag = Diagnostic::host(
        "PSA-H003",
        "host-pipeline-failed",
        format!(
            "the sla pipeline failed while running `{}` ({})",
            cmd, output.status
        ),
    );
    if let Some(e) = &map_error {
        diag = diag.with_note(format!(
            "source map {} could not be used for row-level mapping ({}); the host output below is still verbatim",
            map_path.display(),
            e
        ));
    }
    diag = diag.with_host(report);
    if let Some(m) = top_mapping {
        if let (Some(line), Some(col)) = (m.psa_line, m.psa_col) {
            diag = diag.with_psa_site(line, col, m.snippet.clone());
        }
        diag = diag.with_mapping(m);
    }
    diag
}

fn find_sla_std(start: &Path) -> Option<PathBuf> {
    let mut cur = Some(start.to_path_buf());
    while let Some(d) = cur {
        let cand = d.join("sla_std");
        if cand.is_dir() {
            return Some(cand);
        }
        cur = d.parent().map(|p| p.to_path_buf());
    }
    None
}

fn find_sa_std(start: &Path) -> Option<PathBuf> {
    let mut cur = Some(start.to_path_buf());
    while let Some(d) = cur {
        let cand = d.join("sci").join("sa_std");
        if cand.is_dir() {
            return Some(cand);
        }
        let cand2 = d.join("sa_std");
        if cand2.is_dir() {
            return Some(cand2);
        }
        cur = d.parent().map(|p| p.to_path_buf());
    }
    None
}

/// D6 import resolution: merge imported module files into the
/// program before emission. A module file lives next to the
/// importing file (dotted names map to subdirectories). Only
/// defs, classes and literal assignments may appear at a
/// module's top level; anything else is refused loudly.
/// Module defs are renamed to dotted keys (`foo.bar`), module
/// classes join the shared class registry under their plain
/// names, and module literal attributes are recorded under
/// dotted keys for read-site evaluation. Circular imports are
/// refused. From-import bindings are program-wide in v1 (a
/// documented simplification of CPython's module-local
/// bindings).
fn merge_imports(prog: &mut ast::Program, base_dir: &Path) -> Result<(), Diagnostic> {
    use std::collections::HashSet;
    let imports = std::mem::take(&mut prog.imports);
    if imports.is_empty() {
        return Ok(());
    }
    let mut visiting: HashSet<String> = HashSet::new();
    let mut done: HashSet<String> = HashSet::new();
    for imp in &imports {
        // psa_std fallback: a module with no .psa file on disk
        // whose name is a known psa_std module binds to the
        // standard library instead (the emitter splices its
        // SLA text). A .psa file of the same name wins, as a
        // local module shadows the stdlib. from-imports of
        // std modules are refused in v1.
        let rel = imp.module.replace('.', "/") + ".psa";
        if !base_dir.join(&rel).exists() && is_std_module(&imp.module) {
            if imp.names.is_some() {
                return Err(Diagnostic::host(
                    "PSA-H010",
                    "from-import-std-module",
                    format!(
                        "`from {} import ...` is not supported for psa_std modules in v1; use `import {}` and call its functions through the module",
                        imp.module, imp.module
                    ),
                )
                .with_import_site(imp.anchor));
            }
            if !prog.std_imports.contains(&imp.module) {
                prog.std_imports.push(imp.module.clone());
            }
            continue;
        }
        load_module(prog, base_dir, &imp.module, &mut visiting, &mut done, imp.anchor)?;
        if let Some(names) = &imp.names {
            bind_from_import(prog, &imp.module, names, imp.anchor)?;
        }
    }
    Ok(())
}

/// The psa_std modules this psa build ships (json, math,
/// string, and the batch-3 modules csv, logging, argparse,
/// collections, itertools, functools, bisect, heapq,
/// base64, random, re, socket, urllib, plus os wired by
/// the emitter-wiring batch -- see
/// psa-std/BATCH-WIRING.md and EMITTER-WIRING-RESULT).
fn is_std_module(key: &str) -> bool {
    matches!(
        key,
        "json" | "math" | "string" | "csv" | "logging" | "argparse" | "collections"
            | "itertools" | "functools" | "bisect" | "heapq" | "base64" | "random" | "re" | "socket" | "urllib" | "pickle" | "datetime" | "os" | "struct" | "http.client"
    )
}

fn load_module(
    prog: &mut ast::Program,
    base_dir: &Path,
    key: &str,
    visiting: &mut std::collections::HashSet<String>,
    done: &mut std::collections::HashSet<String>,
    anchor: ast::SourceAnchor,
) -> Result<(), Diagnostic> {
    use ast::Stmt;
    if done.contains(key) {
        return Ok(());
    }
    if !visiting.insert(key.to_string()) {
        return Err(Diagnostic::host(
            "PSA-H004",
            "circular-import",
            format!("circular import of module `{}`", key),
        )
        .with_import_site(anchor));
    }
    let rel = key.replace('.', "/") + ".psa";
    let path = base_dir.join(&rel);
    // G-23 / G18-08: same UTF-8 offset reporting as the main
    // file; the import site stays as the second site (the UTF-8
    // position is primary, in the module file).
    let src = read_psa_source(
        &path,
        "cannot-read-module",
        format!("cannot import module `{}` ({})", key, path.display()),
    )
    .map_err(|d| d.with_import_site(anchor))?;
    let toks = lexer::lex(&src).map_err(|mut d| {
        d.fill_file(&path.display().to_string());
        d
    })?;
    let mut p = parser::Parser::new(toks);
    let mut sub = p.parse_program().map_err(|mut d| {
        d.fill_file(&path.display().to_string());
        d.with_note(format!("in module `{}`", key))
    })?;
    // Register this module's file in sources[] (P0b) and remember
    // its index: every anchor inside the merged defs/classes is
    // re-stamped to it below, so a diagnostic inside a module
    // function resolves to the module file, not the main file.
    let src_idx = register_source(prog, &path.display().to_string());
    // The module's own imports resolve relative to its own file.
    let sub_dir = path
        .parent()
        .map(|x| x.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let sub_imports = std::mem::take(&mut sub.imports);
    for imp in &sub_imports {
        load_module(prog, &sub_dir, &imp.module, visiting, done, imp.anchor)?;
        if let Some(names) = &imp.names {
            bind_from_import(prog, &imp.module, names, imp.anchor)?;
        }
    }
    // Validate the module top level: statements may only be
    // literal assignments (the module attributes).
    let mut attrs: Vec<(String, ast::Expr)> = Vec::new();
    for st in &sub.top {
        match st {
            Stmt::Assign { name, value, .. } if is_literal(value) => {
                attrs.push((name.clone(), value.clone()));
            }
            _ => {
                return Err(
                    Diagnostic::host(
                        "PSA-H005",
                        "module-top-level",
                        format!(
                            "module `{}` top level may only contain defs, classes and literal assignments",
                            key
                        ),
                    )
                    .with_import_site(anchor),
                );
            }
        }
    }
    // Class name collisions in the shared registry are loud.
    for c in &sub.classes {
        if prog.classes.iter().any(|x| x.name == c.name) {
            return Err(Diagnostic::host(
                "PSA-H006",
                "module-class-collision",
                format!(
                    "class `{}` of module `{}` collides with another class of the same name",
                    c.name, key
                ),
            )
            .with_note("the class registry is program-wide in v1".to_string())
            .with_import_site(anchor));
        }
    }
    let def_names: Vec<String> = sub.funcs.iter().map(|f| f.name.clone()).collect();
    for mut f in sub.funcs {
        rename_module_refs(&mut f, key, &def_names, &attrs);
        f.name = format!("{}.{}", key, f.name);
        // Re-stamp every anchor in the merged function to this
        // module's sources[] index (P0b).
        stamp_source_func(&mut f, src_idx);
        prog.funcs.push(f);
    }
    for c in &mut sub.classes {
        for m in &mut c.methods {
            rename_module_refs(m, key, &def_names, &attrs);
        }
        // Re-stamp the class, its methods and its attributes (P0b).
        stamp_source_class(c, src_idx);
    }
    prog.classes.extend(sub.classes);
    for (n, lit) in &attrs {
        prog.mod_attrs.push((format!("{}.{}", key, n), lit.clone()));
    }
    prog.modules.push(key.to_string());
    visiting.remove(key);
    done.insert(key.to_string());
    Ok(())
}

fn bind_from_import(
    prog: &mut ast::Program,
    key: &str,
    names: &[(String, Option<String>)],
    anchor: ast::SourceAnchor,
) -> Result<(), Diagnostic> {
    for (name, alias) in names {
        let target = alias.clone().unwrap_or_else(|| name.clone());
        let dotted = format!("{}.{}", key, name);
        if let Some(f) = prog.funcs.iter().find(|f| f.name == dotted).cloned() {
            if let Some(existing) = prog.funcs.iter().find(|x| x.name == target) {
                // Re-importing the same def under the same name
                // is a no-op; anything else is a collision.
                if format!("{:?}", existing.body) == format!("{:?}", f.body)
                    && existing.params.len() == f.params.len()
                {
                    continue;
                }
                return Err(Diagnostic::host(
                    "PSA-H007",
                    "from-import-collision",
                    format!(
                        "from-import of `{}` as `{}` collides with an existing definition",
                        dotted, target
                    ),
                )
                .with_import_site(anchor));
            }
            let mut f2 = f;
            f2.name = target.clone();
            prog.funcs.push(f2);
            continue;
        }
        if prog.classes.iter().any(|c| &c.name == name) {
            if target != *name {
                return Err(Diagnostic::host(
                    "PSA-H008",
                    "from-import-class-alias",
                    format!("cannot alias class `{}` as `{}` in v1", name, target),
                )
                .with_import_site(anchor));
            }
            continue;
        }
        if let Some((_, lit)) = prog.mod_attrs.iter().find(|(k, _)| k == &dotted) {
            let lit = lit.clone();
            if prog.const_names.iter().any(|(n, _)| n == &target) {
                return Err(Diagnostic::host(
                    "PSA-H009",
                    "from-import-name-collision",
                    format!(
                        "from-import of `{}` as `{}` collides with an existing imported name",
                        dotted, target
                    ),
                )
                .with_import_site(anchor));
            }
            prog.const_names.push((target, lit));
            continue;
        }
        return Err(Diagnostic::host(
            "PSA-H011",
            "cannot-import-name",
            format!("cannot import name `{}` from module `{}`", name, key),
        )
        .with_import_site(anchor)
        .with_hint("check that the module defines this name".to_string()));
    }
    Ok(())
}

fn is_literal(e: &ast::Expr) -> bool {
    use ast::Expr;
    matches!(
        e,
        Expr::Int(_) | Expr::Float(_) | Expr::Str(_) | Expr::Bytes(_) | Expr::Bool(_)
            | Expr::NoneLit
    )
}

/// Rewrite a merged module's function body: references to
/// sibling defs take their dotted keys, and reads of the
/// module's literal attributes are replaced by the literal
/// itself (the read-site evaluation shape). Names shadowed by
/// parameters or local assignments are left alone.
fn rename_module_refs(
    f: &mut ast::Func,
    key: &str,
    def_names: &[String],
    attrs: &[(String, ast::Expr)],
) {
    use std::collections::HashSet;
    let mut shadow: HashSet<String> = HashSet::new();
    for n in f.param_names() {
        shadow.insert(n);
    }
    collect_assigned(&f.body, &mut shadow);
    rename_stmts(&mut f.body, key, def_names, attrs, &shadow);
}

/// Walrus targets an expression binds in the scope that
/// contains it. (A comprehension's walrus targets bind in
/// the containing scope too, so comprehensions are entered;
/// lambda bodies are not — a walrus there binds in the
/// lambda's own scope.)
/// Walrus targets inside f-string replacement fields, including
/// fields nested inside a format spec (fstring batch: FStrPart::Field
/// replaced the old FStrPart::Expr).
fn collect_fstr_walrus(parts: &[ast::FStrPart], out: &mut std::collections::HashSet<String>) {
    for p in parts {
        if let ast::FStrPart::Field { value, spec, .. } = p {
            collect_expr_walrus(value, out);
            if let Some(spec) = spec {
                collect_fstr_walrus(spec, out);
            }
        }
    }
}

fn collect_expr_walrus(e: &ast::Expr, out: &mut std::collections::HashSet<String>) {
    use ast::Expr;
    match e {
        Expr::Walrus { name, value } => {
            out.insert(name.clone());
            collect_expr_walrus(value, out);
        }
        Expr::Bin { left: a, right: b, .. } => {
            collect_expr_walrus(a, out);
            collect_expr_walrus(b, out);
        }
        Expr::CompareChain { operands, .. } => {
            for operand in operands {
                collect_expr_walrus(operand, out);
            }
        }
        Expr::Unary(_, a) => collect_expr_walrus(a, out),
        Expr::Call(f, args, kwargs, _) => {
            collect_expr_walrus(f, out);
            for a in args {
                collect_expr_walrus(a, out);
            }
            for (_, v) in kwargs {
                collect_expr_walrus(v, out);
            }
        }
        Expr::ListLit(es) | Expr::TupleLit(es) | Expr::SetLit(es) => {
            for a in es {
                collect_expr_walrus(a, out);
            }
        }
        Expr::DictLit(pairs) => {
            for (k, v) in pairs {
                collect_expr_walrus(k, out);
                collect_expr_walrus(v, out);
            }
        }
        Expr::Index(a, b, _) => {
            collect_expr_walrus(a, out);
            collect_expr_walrus(b, out);
        }
        Expr::Slice(a, lo, hi, st) => {
            collect_expr_walrus(a, out);
            for o in [lo, hi, st] {
                if let Some(x) = o {
                    collect_expr_walrus(x, out);
                }
            }
        }
        Expr::MethodCall { args, .. } => {
            for a in args {
                collect_expr_walrus(a, out);
            }
        }
        Expr::Attr(b, _, _) => collect_expr_walrus(b, out),
        Expr::Comp { key, value, clauses, .. } => {
            collect_expr_walrus(key, out);
            if let Some(v) = value {
                collect_expr_walrus(v, out);
            }
            for c in clauses {
                match c {
                    ast::CompClause::For { iter, .. } => collect_expr_walrus(iter, out),
                    ast::CompClause::If(cond) => collect_expr_walrus(cond, out),
                }
            }
        }
        Expr::IfExp { cond, then, els, .. } => {
            collect_expr_walrus(cond, out);
            collect_expr_walrus(then, out);
            collect_expr_walrus(els, out);
        }
        Expr::FStr(parts) => collect_fstr_walrus(parts, out),
        Expr::Await(a) => collect_expr_walrus(a, out),
        _ => {}
    }
}

fn collect_pattern_walrus(p: &ast::Pattern, out: &mut std::collections::HashSet<String>) {
    match p {
        ast::Pattern::Lit(e) => collect_expr_walrus(e, out),
        ast::Pattern::Seq(ps) | ast::Pattern::Or(ps) => {
            for x in ps {
                collect_pattern_walrus(x, out);
            }
        }
        _ => {}
    }
}

/// Walrus targets bound by a statement list, recursing into
/// child statement lists (same scopes as collect_assigned)
/// but never into a nested def's body — that is a child
/// scope, whose own collect_assigned call covers it.
fn collect_stmt_walrus(stmts: &[ast::Stmt], out: &mut std::collections::HashSet<String>) {
    use ast::Stmt;
    for st in stmts {
        match st {
            Stmt::Assign { value, .. }
            | Stmt::AugAssign { value, .. }
            | Stmt::ExprStmt { value, .. }
            | Stmt::Unpack { value, .. } => collect_expr_walrus(value, out),
            Stmt::MultiAssign { values, .. } => {
                for v in values {
                    collect_expr_walrus(v, out);
                }
            }
            Stmt::IndexAssign { index, value, .. } => {
                collect_expr_walrus(index, out);
                collect_expr_walrus(value, out);
            }
            Stmt::AttrAssign { base, value, .. } => {
                collect_expr_walrus(base, out);
                collect_expr_walrus(value, out);
            }
            Stmt::AttrDel { base, .. } => collect_expr_walrus(base, out),
            Stmt::Del { targets, .. } => {
                for (_, idx) in targets {
                    if let Some(i) = idx {
                        collect_expr_walrus(i, out);
                    }
                }
            }
            Stmt::Return { value, .. } | Stmt::Yield { value, .. } => {
                if let Some(v) = value {
                    collect_expr_walrus(v, out);
                }
            }
            Stmt::Assert { cond, .. } => collect_expr_walrus(cond, out),
            Stmt::If { arms, els, .. } => {
                for (c, b) in arms {
                    collect_expr_walrus(c, out);
                    collect_stmt_walrus(b, out);
                }
                if let Some(b) = els {
                    collect_stmt_walrus(b, out);
                }
            }
            Stmt::While { cond, body, els, .. } => {
                collect_expr_walrus(cond, out);
                collect_stmt_walrus(body, out);
                if let Some(b) = els {
                    collect_stmt_walrus(b, out);
                }
            }
            Stmt::ForRange { start, stop, step, body, els, .. } => {
                if let Some(s) = start {
                    collect_expr_walrus(s, out);
                }
                collect_expr_walrus(stop, out);
                if let Some(s) = step.call() {
                    collect_expr_walrus(s, out);
                }
                collect_stmt_walrus(body, out);
                if let Some(b) = els {
                    collect_stmt_walrus(b, out);
                }
            }
            Stmt::ForEach { iter, body, els, .. } => {
                collect_expr_walrus(iter, out);
                collect_stmt_walrus(body, out);
                if let Some(b) = els {
                    collect_stmt_walrus(b, out);
                }
            }
            Stmt::With { items, body, .. } => {
                for (e, _) in items {
                    collect_expr_walrus(e, out);
                }
                collect_stmt_walrus(body, out);
            }
            Stmt::Try { body, handlers, els, finally, .. } => {
                collect_stmt_walrus(body, out);
                for h in handlers {
                    collect_stmt_walrus(&h.body, out);
                }
                if let Some(b) = els {
                    collect_stmt_walrus(b, out);
                }
                if let Some(b) = finally {
                    collect_stmt_walrus(b, out);
                }
            }
            Stmt::Match { subject, cases, .. } => {
                collect_expr_walrus(subject, out);
                for c in cases {
                    collect_pattern_walrus(&c.pattern, out);
                    if let Some(g) = &c.guard {
                        collect_expr_walrus(g, out);
                    }
                    collect_stmt_walrus(&c.body, out);
                }
            }
            _ => {}
        }
    }
}

fn collect_assigned(stmts: &[ast::Stmt], out: &mut std::collections::HashSet<String>) {
    use ast::Stmt;
    // A name bound only by an assignment expression is just
    // as assigned as one bound by a statement (without this,
    // the rename pass would take a walrus-bound local that
    // shares its name with a module literal attribute for a
    // read of that attribute).
    collect_stmt_walrus(stmts, out);
    for st in stmts {
        match st {
            Stmt::Assign { name, .. }
            | Stmt::AugAssign { name, .. }
            | Stmt::IndexAssign { name, .. } => {
                out.insert(name.clone());
            }
            Stmt::MultiAssign { names, .. } | Stmt::Unpack { names, .. } => {
                for n in names {
                    out.insert(n.clone());
                }
            }
            Stmt::ForRange { var, body, els, .. } => {
                out.insert(var.clone());
                collect_assigned(body, out);
                if let Some(b) = els {
                    collect_assigned(b, out);
                }
            }
            Stmt::ForEach { vars, body, els, .. } => {
                for n in vars {
                    out.insert(n.clone());
                }
                collect_assigned(body, out);
                if let Some(b) = els {
                    collect_assigned(b, out);
                }
            }
            Stmt::If { arms, els, .. } => {
                for (_, b) in arms {
                    collect_assigned(b, out);
                }
                if let Some(b) = els {
                    collect_assigned(b, out);
                }
            }
            Stmt::While { body, els, .. } => {
                collect_assigned(body, out);
                if let Some(b) = els {
                    collect_assigned(b, out);
                }
            }
            Stmt::With { items, body, .. } => {
                for (_, bind) in items {
                    if let Some(n) = bind {
                        out.insert(n.clone());
                    }
                }
                collect_assigned(body, out);
            }
            Stmt::Try {
                body,
                handlers,
                els,
                finally,
                ..
            } => {
                collect_assigned(body, out);
                for h in handlers {
                    if let Some(n) = &h.bind {
                        out.insert(n.clone());
                    }
                    collect_assigned(&h.body, out);
                }
                if let Some(b) = els {
                    collect_assigned(b, out);
                }
                if let Some(b) = finally {
                    collect_assigned(b, out);
                }
            }
            Stmt::Del { targets, .. } => {
                for (n, _) in targets {
                    out.insert(n.clone());
                }
            }
            Stmt::Match { cases, .. } => {
                for c in cases {
                    collect_pattern_names(&c.pattern, out);
                    collect_assigned(&c.body, out);
                }
            }
            _ => {}
        }
    }
}

fn collect_pattern_names(
    p: &ast::Pattern,
    out: &mut std::collections::HashSet<String>,
) {
    match p {
        ast::Pattern::Capture(n) => {
            out.insert(n.clone());
        }
        ast::Pattern::Seq(pats) | ast::Pattern::Or(pats) => {
            for x in pats {
                collect_pattern_names(x, out);
            }
        }
        ast::Pattern::Lit(_) | ast::Pattern::Wildcard => {}
    }
}

fn rename_stmts(
    stmts: &mut [ast::Stmt],
    key: &str,
    def_names: &[String],
    attrs: &[(String, ast::Expr)],
    shadow: &std::collections::HashSet<String>,
) {
    use ast::Stmt;
    for st in stmts.iter_mut() {
        match st {
            Stmt::Assign { value, .. }
            | Stmt::AugAssign { value, .. }
            | Stmt::ExprStmt { value, .. } => {
                rename_expr(value, key, def_names, attrs, shadow)
            }
            Stmt::IndexAssign {
                index, value, ..
            } => {
                rename_expr(index, key, def_names, attrs, shadow);
                rename_expr(value, key, def_names, attrs, shadow);
            }
            Stmt::AttrAssign { base, value, .. } => {
                rename_expr(base, key, def_names, attrs, shadow);
                rename_expr(value, key, def_names, attrs, shadow);
            }
            Stmt::AttrDel { base, .. } => rename_expr(base, key, def_names, attrs, shadow),
            Stmt::If { arms, els, .. } => {
                for (c, b) in arms.iter_mut() {
                    rename_expr(c, key, def_names, attrs, shadow);
                    rename_stmts(b, key, def_names, attrs, shadow);
                }
                if let Some(b) = els {
                    rename_stmts(b, key, def_names, attrs, shadow);
                }
            }
            Stmt::While { cond, body, els, .. } => {
                rename_expr(cond, key, def_names, attrs, shadow);
                rename_stmts(body, key, def_names, attrs, shadow);
                if let Some(b) = els {
                    rename_stmts(b, key, def_names, attrs, shadow);
                }
            }
            Stmt::ForRange {
                start, stop, step, body, els, ..
            } => {
                if let Some(s) = start {
                    rename_expr(s, key, def_names, attrs, shadow);
                }
                rename_expr(stop, key, def_names, attrs, shadow);
                if let Some(s) = step.call_mut() {
                    rename_expr(s, key, def_names, attrs, shadow);
                }
                rename_stmts(body, key, def_names, attrs, shadow);
                if let Some(b) = els {
                    rename_stmts(b, key, def_names, attrs, shadow);
                }
            }
            Stmt::ForEach { iter, body, els, .. } => {
                rename_expr(iter, key, def_names, attrs, shadow);
                rename_stmts(body, key, def_names, attrs, shadow);
                if let Some(b) = els {
                    rename_stmts(b, key, def_names, attrs, shadow);
                }
            }
            Stmt::Unpack { value, .. } => rename_expr(value, key, def_names, attrs, shadow),
            Stmt::Return { value, .. } => {
                if let Some(v) = value {
                    rename_expr(v, key, def_names, attrs, shadow);
                }
            }
            Stmt::Assert { cond, .. } => rename_expr(cond, key, def_names, attrs, shadow),
            Stmt::Del { targets, .. } => {
                for (_, idx) in targets.iter_mut() {
                    if let Some(e) = idx {
                        rename_expr(e, key, def_names, attrs, shadow);
                    }
                }
            }
            Stmt::MultiAssign { values, .. } => {
                for v in values.iter_mut() {
                    rename_expr(v, key, def_names, attrs, shadow);
                }
            }
            Stmt::Try {
                body,
                handlers,
                els,
                finally,
                ..
            } => {
                rename_stmts(body, key, def_names, attrs, shadow);
                for h in handlers.iter_mut() {
                    rename_stmts(&mut h.body, key, def_names, attrs, shadow);
                }
                if let Some(b) = els {
                    rename_stmts(b, key, def_names, attrs, shadow);
                }
                if let Some(b) = finally {
                    rename_stmts(b, key, def_names, attrs, shadow);
                }
            }
            Stmt::Raise { value, .. } => {
                if let Some(v) = value {
                    rename_expr(v, key, def_names, attrs, shadow);
                }
            }
            Stmt::With { items, body, .. } => {
                for (e, _) in items.iter_mut() {
                    rename_expr(e, key, def_names, attrs, shadow);
                }
                rename_stmts(body, key, def_names, attrs, shadow);
            }
            Stmt::Yield { value, .. } => {
                if let Some(v) = value {
                    rename_expr(v, key, def_names, attrs, shadow);
                }
            }
            Stmt::Match { subject, cases, .. } => {
                rename_expr(subject, key, def_names, attrs, shadow);
                for c in cases.iter_mut() {
                    rename_pattern(&mut c.pattern, key, def_names, attrs, shadow);
                    if let Some(g) = &mut c.guard {
                        rename_expr(g, key, def_names, attrs, shadow);
                    }
                    rename_stmts(&mut c.body, key, def_names, attrs, shadow);
                }
            }
            Stmt::Def(f) => {
                // A nested def can appear in an imported
                // module's function body: this pass runs on the
                // raw parsed AST, before closure conversion.
                // Rename inside it; its parameters shadow the
                // enclosing scope, its defaults evaluate in it.
                let mut inner = shadow.clone();
                for (p, _) in f.params.iter() {
                    inner.insert(p.clone());
                }
                if let Some(v) = &f.vararg {
                    inner.insert(v.clone());
                }
                if let Some(k) = &f.kwarg {
                    inner.insert(k.clone());
                }
                for (_, d) in f.params.iter_mut() {
                    if let Some(d) = d {
                        rename_expr(d, key, def_names, attrs, shadow);
                    }
                }
                rename_stmts(&mut f.body, key, def_names, attrs, &inner);
            }
            Stmt::Global { .. } | Stmt::Nonlocal { .. } | Stmt::PublishModEnv { .. } => {}
            Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Pass { .. } => {}
        }
    }
}

/// Rename inside one f-string part: the field's value
/// expression and, recursively, the expressions inside its
/// format spec.
fn rename_fstr_part(
    p: &mut ast::FStrPart,
    key: &str,
    def_names: &[String],
    attrs: &[(String, ast::Expr)],
    shadow: &std::collections::HashSet<String>,
) {
    if let ast::FStrPart::Field { value, spec, .. } = p {
        rename_expr(value, key, def_names, attrs, shadow);
        if let Some(parts) = spec {
            for sp in parts.iter_mut() {
                rename_fstr_part(sp, key, def_names, attrs, shadow);
            }
        }
    }
}

fn rename_expr(
    e: &mut ast::Expr,
    key: &str,
    def_names: &[String],
    attrs: &[(String, ast::Expr)],
    shadow: &std::collections::HashSet<String>,
) {
    use ast::Expr;
    match e {
        Expr::Name(n, span) => {
            if shadow.contains(n) {
                return;
            }
            if def_names.iter().any(|d| d == n) {
                // The reference keeps its original span (P0b): the
                // span identifies WHERE the name was written, and the
                // rewritten dotted name is longer than the source text.
                *e = Expr::Name(format!("{}.{}", key, n), *span);
            } else if let Some((_, lit)) = attrs.iter().find(|(a, _)| a == n) {
                *e = lit.clone();
            }
        }
        Expr::Bin { left: a, right: b, .. } => {
            rename_expr(a, key, def_names, attrs, shadow);
            rename_expr(b, key, def_names, attrs, shadow);
        }
        Expr::CompareChain { operands, .. } => {
            for operand in operands {
                rename_expr(operand, key, def_names, attrs, shadow);
            }
        }
        Expr::Unary(_, a) => rename_expr(a, key, def_names, attrs, shadow),
        Expr::Call(f, args, kwargs, _) => {
            rename_expr(f, key, def_names, attrs, shadow);
            for a in args.iter_mut() {
                rename_expr(a, key, def_names, attrs, shadow);
            }
            for (_, v) in kwargs.iter_mut() {
                rename_expr(v, key, def_names, attrs, shadow);
            }
        }
        Expr::ListLit(xs) | Expr::TupleLit(xs) | Expr::SetLit(xs) => {
            for x in xs.iter_mut() {
                rename_expr(x, key, def_names, attrs, shadow);
            }
        }
        Expr::DictLit(pairs) => {
            for (k, v) in pairs.iter_mut() {
                rename_expr(k, key, def_names, attrs, shadow);
                rename_expr(v, key, def_names, attrs, shadow);
            }
        }
        Expr::Comp {
            key: k,
            value,
            clauses,
            ..
        } => {
            let mut inner = shadow.clone();
            for cl in clauses.iter() {
                if let ast::CompClause::For { var, .. } = cl {
                    inner.insert(var.clone());
                }
            }
            for cl in clauses.iter_mut() {
                match cl {
                    ast::CompClause::For { iter, .. } => {
                        rename_expr(iter, key, def_names, attrs, shadow)
                    }
                    ast::CompClause::If(c) => {
                        rename_expr(c, key, def_names, attrs, &inner)
                    }
                }
            }
            rename_expr(k, key, def_names, attrs, &inner);
            if let Some(v) = value {
                rename_expr(v, key, def_names, attrs, &inner);
            }
        }
        Expr::Index(a, b, _) => {
            rename_expr(a, key, def_names, attrs, shadow);
            rename_expr(b, key, def_names, attrs, shadow);
        }
        Expr::Attr(a, _, _) => rename_expr(a, key, def_names, attrs, shadow),
        Expr::Slice(a, lo, hi, step) => {
            rename_expr(a, key, def_names, attrs, shadow);
            for part in [lo, hi, step] {
                if let Some(x) = part {
                    rename_expr(x, key, def_names, attrs, shadow);
                }
            }
        }
        Expr::MethodCall { args, .. } => {
            for a in args.iter_mut() {
                rename_expr(a, key, def_names, attrs, shadow);
            }
        }
        Expr::IfExp { cond, then, els, .. } => {
            rename_expr(cond, key, def_names, attrs, shadow);
            rename_expr(then, key, def_names, attrs, shadow);
            rename_expr(els, key, def_names, attrs, shadow);
        }
        Expr::FStr(parts) => {
            for p in parts.iter_mut() {
                rename_fstr_part(p, key, def_names, attrs, shadow);
            }
        }
        Expr::Lambda { params, body, .. } => {
            let mut inner = shadow.clone();
            for p in params.iter() {
                inner.insert(p.clone());
            }
            rename_expr(body, key, def_names, attrs, &inner);
        }
        Expr::Await(a) => rename_expr(a, key, def_names, attrs, shadow),
        Expr::Walrus { value, .. } => {
            // The target binds a plain local name in the merged
            // module (like an assignment target, which this pass
            // leaves alone); the value is evaluated before the
            // binding, so it renames in the current shadow set.
            rename_expr(value, key, def_names, attrs, shadow)
        }
        Expr::CellNew(a) | Expr::CellGet(a) => {
            // Produced only by closure conversion, which runs
            // after this pass; recurse defensively so the pass
            // stays total if it ever runs post-conversion.
            rename_expr(a, key, def_names, attrs, shadow)
        }
        Expr::CellSet(a, b) => {
            rename_expr(a, key, def_names, attrs, shadow);
            rename_expr(b, key, def_names, attrs, shadow);
        }
        Expr::ClosureVal(_, _, env) => rename_expr(env, key, def_names, attrs, shadow),
        Expr::ModEnv => {}
        Expr::Int(_) | Expr::BigInt(_) | Expr::Float(_) | Expr::Str(_) | Expr::Bytes(_) | Expr::Bool(_)
        | Expr::NoneLit | Expr::FnVal(_, _) => {}
    }
}

fn rename_pattern(
    p: &mut ast::Pattern,
    key: &str,
    def_names: &[String],
    attrs: &[(String, ast::Expr)],
    shadow: &std::collections::HashSet<String>,
) {
    match p {
        ast::Pattern::Lit(e) => rename_expr(e, key, def_names, attrs, shadow),
        ast::Pattern::Seq(pats) | ast::Pattern::Or(pats) => {
            for x in pats.iter_mut() {
                rename_pattern(x, key, def_names, attrs, shadow);
            }
        }
        ast::Pattern::Capture(_) | ast::Pattern::Wildcard => {}
    }
}

/// Append `path` to `prog.sources` unless already present, and
/// return its index (P0b). Index 0 is the main file (filled in by
/// the driver); module files follow in first-load order. Paths are
/// display strings as constructed by the driver (not canonicalised);
/// the map writer (P2) owns any canonicalisation.
fn register_source(prog: &mut ast::Program, path: &str) -> u16 {
    if let Some(i) = prog.sources.iter().position(|s| s == path) {
        return i as u16;
    }
    prog.sources.push(path.to_string());
    (prog.sources.len() - 1) as u16
}

/// Re-stamp every anchor/span inside a merged module function to
/// `source` (P0b): the function's own anchor, its parameter
/// defaults, and every statement/expression anchor in its body.
/// `line` values are per-file line numbers and stay untouched —
/// only `source` changes, which is what disambiguates the files.
fn stamp_source_func(f: &mut ast::Func, source: u16) {
    f.anchor.source = source;
    for (_, d) in f.params.iter_mut() {
        if let Some(d) = d {
            stamp_source_expr(d, source);
        }
    }
    stamp_source_stmts(&mut f.body, source);
}

/// Re-stamp a merged module class: its own anchor, its methods
/// (via `stamp_source_func`) and its attribute expressions (P0b).
fn stamp_source_class(c: &mut ast::ClassDef, source: u16) {
    c.anchor.source = source;
    for m in &mut c.methods {
        stamp_source_func(m, source);
    }
    for (_, e) in &mut c.attrs {
        stamp_source_expr(e, source);
    }
}

fn stamp_source_stmts(stmts: &mut [ast::Stmt], source: u16) {
    use ast::Stmt;
    for st in stmts.iter_mut() {
        match st {
            Stmt::Assign { value, anchor, .. }
            | Stmt::AugAssign { value, anchor, .. }
            | Stmt::ExprStmt { value, anchor, .. } => {
                anchor.source = source;
                stamp_source_expr(value, source);
            }
            Stmt::IndexAssign { index, value, anchor, .. } => {
                anchor.source = source;
                stamp_source_expr(index, source);
                stamp_source_expr(value, source);
            }
            Stmt::AttrAssign { base, value, anchor, .. } => {
                anchor.source = source;
                stamp_source_expr(base, source);
                stamp_source_expr(value, source);
            }
            Stmt::AttrDel { base, anchor, .. } => {
                anchor.source = source;
                stamp_source_expr(base, source);
            }
            Stmt::If { arms, els, anchor, .. } => {
                anchor.source = source;
                for (c, b) in arms.iter_mut() {
                    stamp_source_expr(c, source);
                    stamp_source_stmts(b, source);
                }
                if let Some(b) = els {
                    stamp_source_stmts(b, source);
                }
            }
            Stmt::While { cond, body, els, anchor, .. } => {
                anchor.source = source;
                stamp_source_expr(cond, source);
                stamp_source_stmts(body, source);
                if let Some(b) = els {
                    stamp_source_stmts(b, source);
                }
            }
            Stmt::ForRange { start, stop, step, body, els, anchor, .. } => {
                anchor.source = source;
                if let Some(s) = start {
                    stamp_source_expr(s, source);
                }
                stamp_source_expr(stop, source);
                if let ast::RangeStep::Direct { call, at, .. } = step {
                    at.source = source;
                    stamp_source_expr(call, source);
                }
                stamp_source_stmts(body, source);
                if let Some(b) = els {
                    stamp_source_stmts(b, source);
                }
            }
            Stmt::ForEach { iter, body, els, anchor, .. } => {
                anchor.source = source;
                stamp_source_expr(iter, source);
                stamp_source_stmts(body, source);
                if let Some(b) = els {
                    stamp_source_stmts(b, source);
                }
            }
            Stmt::Unpack { value, anchor, .. } => {
                anchor.source = source;
                stamp_source_expr(value, source);
            }
            Stmt::Return { value, anchor, .. } => {
                anchor.source = source;
                if let Some(v) = value {
                    stamp_source_expr(v, source);
                }
            }
            Stmt::Assert { cond, anchor, .. } => {
                anchor.source = source;
                stamp_source_expr(cond, source);
            }
            Stmt::Del { targets, anchor, .. } => {
                anchor.source = source;
                for (_, idx) in targets.iter_mut() {
                    if let Some(e) = idx {
                        stamp_source_expr(e, source);
                    }
                }
            }
            Stmt::MultiAssign { values, anchor, .. } => {
                anchor.source = source;
                for v in values.iter_mut() {
                    stamp_source_expr(v, source);
                }
            }
            Stmt::Try { body, handlers, els, finally, anchor, .. } => {
                anchor.source = source;
                stamp_source_stmts(body, source);
                for h in handlers.iter_mut() {
                    h.anchor.source = source;
                    stamp_source_stmts(&mut h.body, source);
                }
                if let Some(b) = els {
                    stamp_source_stmts(b, source);
                }
                if let Some(b) = finally {
                    stamp_source_stmts(b, source);
                }
            }
            Stmt::Raise { value, anchor, .. } => {
                anchor.source = source;
                if let Some(v) = value {
                    stamp_source_expr(v, source);
                }
            }
            Stmt::With { items, body, anchor, .. } => {
                anchor.source = source;
                for (e, _) in items.iter_mut() {
                    stamp_source_expr(e, source);
                }
                stamp_source_stmts(body, source);
            }
            Stmt::Yield { value, anchor, .. } => {
                anchor.source = source;
                if let Some(v) = value {
                    stamp_source_expr(v, source);
                }
            }
            Stmt::Match { subject, cases, anchor, .. } => {
                anchor.source = source;
                stamp_source_expr(subject, source);
                for c in cases.iter_mut() {
                    c.anchor.source = source;
                    stamp_source_pattern(&mut c.pattern, source);
                    if let Some(g) = &mut c.guard {
                        stamp_source_expr(g, source);
                    }
                    stamp_source_stmts(&mut c.body, source);
                }
            }
            Stmt::Def(f) => {
                // A nested def inside a merged module function: its
                // own anchor and body are stamped by the same rule.
                stamp_source_func(f, source);
            }
            Stmt::Global { anchor, .. }
            | Stmt::Nonlocal { anchor, .. }
            | Stmt::PublishModEnv { anchor, .. } => {
                anchor.source = source;
            }
            Stmt::Break { anchor, .. }
            | Stmt::Continue { anchor, .. }
            | Stmt::Pass { anchor, .. } => {
                anchor.source = source;
            }
        }
    }
}

/// Re-stamp every span inside an expression to `source` (P0b).
/// Stamp each expression span (or start anchor) and recurse into
/// its children. Unspanned children use the enclosing statement.
/// Source stamping inside f-string replacement fields, including
/// fields nested inside a format spec (fstring batch:
/// FStrPart::Field replaced the old FStrPart::Expr).
fn stamp_source_fstr(parts: &mut [ast::FStrPart], source: u16) {
    for p in parts.iter_mut() {
        if let ast::FStrPart::Field { value, spec, .. } = p {
            stamp_source_expr(value, source);
            if let Some(spec) = spec {
                stamp_source_fstr(spec, source);
            }
        }
    }
}

fn stamp_source_expr(e: &mut ast::Expr, source: u16) {
    use ast::Expr;
    match e {
        Expr::Name(_, span) => {
            span.start.source = source;
        }
        Expr::Bin { left: a, right: b, .. } => {
            stamp_source_expr(a, source);
            stamp_source_expr(b, source);
        }
        Expr::CompareChain { operands, anchor, .. } => {
            anchor.source = source;
            for operand in operands {
                stamp_source_expr(operand, source);
            }
        }
        Expr::Unary(_, a) => stamp_source_expr(a, source),
        Expr::Call(f, args, kwargs, span) => {
            span.start.source = source;
            stamp_source_expr(f, source);
            for a in args.iter_mut() {
                stamp_source_expr(a, source);
            }
            for (_, v) in kwargs.iter_mut() {
                stamp_source_expr(v, source);
            }
        }
        Expr::ListLit(xs) | Expr::TupleLit(xs) | Expr::SetLit(xs) => {
            for x in xs.iter_mut() {
                stamp_source_expr(x, source);
            }
        }
        Expr::DictLit(pairs) => {
            for (k, v) in pairs.iter_mut() {
                stamp_source_expr(k, source);
                stamp_source_expr(v, source);
            }
        }
        Expr::Comp { key, value, clauses, .. } => {
            for cl in clauses.iter_mut() {
                match cl {
                    ast::CompClause::For { iter, .. } => stamp_source_expr(iter, source),
                    ast::CompClause::If(c) => stamp_source_expr(c, source),
                }
            }
            stamp_source_expr(key, source);
            if let Some(v) = value {
                stamp_source_expr(v, source);
            }
        }
        Expr::Index(a, b, span) => {
            span.start.source = source;
            stamp_source_expr(a, source);
            stamp_source_expr(b, source);
        }
        Expr::Attr(a, _, span) => {
            span.start.source = source;
            stamp_source_expr(a, source);
        }
        Expr::Slice(a, lo, hi, step) => {
            stamp_source_expr(a, source);
            for part in [lo, hi, step] {
                if let Some(x) = part {
                    stamp_source_expr(x, source);
                }
            }
        }
        Expr::MethodCall { args, .. } => {
            for a in args.iter_mut() {
                stamp_source_expr(a, source);
            }
        }
        Expr::IfExp { cond, then, els, .. } => {
            stamp_source_expr(cond, source);
            stamp_source_expr(then, source);
            stamp_source_expr(els, source);
        }
        Expr::FStr(parts) => stamp_source_fstr(parts, source),
        Expr::Lambda { body, .. } => stamp_source_expr(body, source),
        Expr::Await(a) => stamp_source_expr(a, source),
        Expr::Walrus { value, .. } => stamp_source_expr(value, source),
        Expr::CellNew(a) | Expr::CellGet(a) => stamp_source_expr(a, source),
        Expr::CellSet(a, b) => {
            stamp_source_expr(a, source);
            stamp_source_expr(b, source);
        }
        Expr::ClosureVal(_, _, env) => stamp_source_expr(env, source),
        Expr::ModEnv => {}
        Expr::Int(_) | Expr::BigInt(_) | Expr::Float(_) | Expr::Str(_) | Expr::Bytes(_) | Expr::Bool(_)
        | Expr::NoneLit | Expr::FnVal(_, _) => {}
    }
}

fn stamp_source_pattern(p: &mut ast::Pattern, source: u16) {
    match p {
        ast::Pattern::Lit(e) => stamp_source_expr(e, source),
        ast::Pattern::Seq(pats) | ast::Pattern::Or(pats) => {
            for x in pats.iter_mut() {
                stamp_source_pattern(x, source);
            }
        }
        ast::Pattern::Capture(_) | ast::Pattern::Wildcard => {}
    }
}

/// The two build-exe cache roots, primary then SAB-era legacy.
fn build_exe_cache_roots(dir: &Path) -> (PathBuf, PathBuf) {
    (
        dir.join(".sa_cache").join("build-exe"),
        dir.join(".sla-cache").join("sab").join(".sa_cache").join("build-exe"),
    )
}

/// One build-exe cache entry: its key directory, the directory's own
/// mtime, and the product's mtime + size when present.
struct OutputBinEntry {
    key_dir: PathBuf,
    dir_mtime: Option<std::time::SystemTime>,
    bin_mtime: Option<std::time::SystemTime>,
    bin_size: Option<u64>,
}

/// Snapshot every build-exe cache entry under the given roots.
fn snapshot_output_bins(roots: &[PathBuf]) -> Vec<OutputBinEntry> {
    let mut out = Vec::new();
    for root in roots {
        if let Ok(entries) = std::fs::read_dir(root) {
            for e in entries.flatten() {
                let key_dir = e.path();
                if !key_dir.is_dir() {
                    continue;
                }
                let dir_mtime = e.metadata().ok().and_then(|m| m.modified().ok());
                let cand = key_dir.join("output.bin");
                let (bin_mtime, bin_size) = match cand.metadata() {
                    Ok(m) => (m.modified().ok(), Some(m.len())),
                    Err(_) => (None, None),
                };
                out.push(OutputBinEntry {
                    key_dir,
                    dir_mtime,
                    bin_mtime,
                    bin_size,
                });
            }
        }
    }
    out
}

/// Rule 8: locate this build's product by the key directory the
/// delegation produced or refreshed. An entry counts as touched by
/// this build when its key directory is new, its directory mtime
/// moved, or its output.bin (mtime, size) changed since `before`.
/// Order:
///  1. a touched entry (key-based; the normal fresh-build path);
///  2. the host's direct output (`direct_output`, the stem-named
///     file in the build directory) when it was freshly written by
///     this invocation — with --no-cache the host builds fresh but
///     does not populate .sa_cache/build-exe, so the product lands
///     only there (verified byte-identical to output.bin when both
///     exist);
///  3. newest output.bin by mtime, only when cache entries exist
///     but none were touched (the host reused a cached product) —
///     explicitly logged, never silent (mtime is only an explicit
///     fallback, never the default path).
/// With several touched entries (not expected from one build) the
/// newest touched one wins and a note is logged. When there are no
/// entries at all and no fresh direct output, returns None (the
/// caller reports PSA-H003); no "reused" note is printed for a
/// cache miss.
/// G-32 / G31-04: the notes are text-mode only. In JSON mode the
/// build's stderr must stay parseable JSON, so no bare `psa:
/// note:` line is printed there; the chosen output.bin is
/// already visible in the build result.
fn locate_output_bin(
    primary: &Path,
    legacy: &Path,
    before: &[OutputBinEntry],
    direct_output: &Path,
    build_started: std::time::SystemTime,
    format: ErrFormat,
) -> Option<PathBuf> {
    let after = snapshot_output_bins(&[primary.to_path_buf(), legacy.to_path_buf()]);
    let mut touched: Vec<&OutputBinEntry> = Vec::new();
    for entry in &after {
        let prev = before
            .iter()
            .find(|b| b.key_dir == entry.key_dir);
        let changed = match prev {
            None => true,
            Some(p) => {
                p.dir_mtime != entry.dir_mtime
                    || p.bin_mtime != entry.bin_mtime
                    || p.bin_size != entry.bin_size
            }
        };
        if changed && entry.bin_mtime.is_some() {
            touched.push(entry);
        }
    }
    if touched.len() == 1 {
        return Some(touched[0].key_dir.join("output.bin"));
    }
    if touched.len() > 1 {
        touched.sort_by_key(|e| e.bin_mtime);
        let pick = touched.last().unwrap();
        if format == ErrFormat::Text {
            eprintln!(
                "psa: note: {} build-exe cache entries changed during this build; using the newest changed output.bin ({})",
                touched.len(),
                pick.key_dir.join("output.bin").display()
            );
        }
        return Some(pick.key_dir.join("output.bin"));
    }
    // No touched entry: take the host's direct output when this
    // invocation freshly wrote it (a stale stem-named file from an
    // earlier build has an older mtime and is never taken).
    if let Ok(m) = direct_output.metadata() {
        let fresh = m.is_file()
            && m.len() > 0
            && m.modified().map(|t| t >= build_started).unwrap_or(false);
        if fresh {
            if format == ErrFormat::Text {
                eprintln!(
                    "psa: note: no .sa_cache/build-exe entry for this build; using the host's direct output ({})",
                    direct_output.display()
                );
            }
            return Some(direct_output.to_path_buf());
        }
    }
    if after.is_empty() {
        return None;
    }
    // Entries exist but none changed: the host reused a cached product.
    if format == ErrFormat::Text {
        eprintln!("psa: note: this build reused a cached product (no .sa_cache/build-exe entry changed); falling back to newest output.bin by mtime");
    }
    newest_output_bin(primary).or_else(|| newest_output_bin(legacy))
}

fn newest_output_bin(root: &Path) -> Option<PathBuf> {
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    let entries = std::fs::read_dir(root).ok()?;
    for e in entries.flatten() {
        let cand = e.path().join("output.bin");
        if cand.is_file() {
            if let Ok(meta) = cand.metadata() {
                let mtime = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
                if best.as_ref().map(|(t, _)| mtime > *t).unwrap_or(true) {
                    best = Some((mtime, cand));
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

// ---------------------------------------------------------------------
// psa explain <code>
// ---------------------------------------------------------------------

/// Codes built by hand rather than from registry rows: the two
/// multi-site diagnostics, the unclassified buckets and the host
/// family. (code, rule, one-line summary)
const SPECIAL_CODES: &[(&str, &str, &str)] = &[
    ("PSA-E1001", "use-after-move", "use of a name after it was moved; the diagnostic carries two sites (the use and the move)"),
    ("PSA-E1002", "use-after-del", "use of a name after `del`; the diagnostic carries two sites (the use and the del)"),
    ("PSA-E6009", "internal-unclassified", "an unregistered psa internal error (a psa bug, not a problem in your code)"),
    ("PSA-E9000", "unclassified-emit-error", "an emit error whose message is not in the registry yet"),
    ("PSA-L900", "unclassified-lex-error", "a lexer error whose message is not in the registry yet"),
    ("PSA-P900", "unclassified-parse-error", "a parse error whose message is not in the registry yet"),
    // PSA-H002/PSA-H003/PSA-H012 are multi-rule codes and live in
    // diag::HOST_RULES (G-01/G-15); PSA-H013 has one rule but lives
    // there too (G-17), as does PSA-H014 (G-22). Do not re-add them
    // here.
    ("PSA-H001", "usage-error", "a command-line usage error (missing file, unknown command, bad flag value)"),
    ("PSA-H004", "circular-import", "modules import each other in a cycle"),
    ("PSA-H005", "module-top-level", "a module top level holds something other than defs, classes and literal assignments"),
    ("PSA-H006", "module-class-collision", "two modules define a class of the same name (the class registry is program-wide in v1)"),
    ("PSA-H007", "from-import-collision", "a from-import collides with an existing definition"),
    ("PSA-H008", "from-import-class-alias", "a class cannot be aliased by a from-import in v1"),
    ("PSA-H009", "from-import-name-collision", "a from-import collides with an existing imported name"),
    ("PSA-H010", "from-import-std-module", "from-imports of psa_std modules are not supported; use `import` and call through the module"),
    ("PSA-H011", "cannot-import-name", "the module does not define the imported name"),
];

/// `psa explain <code>`: look a code up in the panic table or the
/// compile registry and print what it means and how to fix it.
/// Accepts 77069, PSA-R77069, PSA-E1001, PSA-L014, PSA-H003 forms.
/// Unknown codes fail loudly as a usage-class failure
/// (PSA-H001, exit 2).
fn explain(arg: &str, format: ErrFormat) -> i32 {
    let a = arg.trim().to_ascii_uppercase();
    let digits: Option<String> = if let Some(rest) = a.strip_prefix("PSA-R") {
        Some(rest.to_string())
    } else if !a.is_empty() && a.chars().all(|c| c.is_ascii_digit()) {
        Some(a.clone())
    } else {
        None
    };
    if let Some(d) = digits {
        return match d.parse::<u32>() {
            Ok(n) => explain_panic(n, format),
            // G-20: an unparseable panic code is a usage-class
            // failure (PSA-H001, rc=2), rendered as one diagnostic
            // in both formats -- the old bare eprintln gave JSON
            // consumers non-JSON stderr.
            Err(_) => usage_fail(
                format,
                &format!("psa explain: `{}` is not a valid panic code", arg),
                false,
            ),
        };
    }
    explain_compile(&a, arg, format)
}

fn explain_panic(n: u32, format: ErrFormat) -> i32 {
    match panic_codes::lookup_panic(n) {
        Some(info) if info.reserved => {
            // G-20 (G18-07a): JSON mode prints one diagnostic
            // object (was plain text, like the text mode). Text
            // mode is unchanged.
            if format == ErrFormat::Json {
                let d = Diagnostic {
                    code: format!("PSA-R{}", n),
                    rule: info.rule.to_string(),
                    kind: diag::Kind::Runtime,
                    file: None,
                    sites: Vec::new(),
                    message: format!("reserved: {}", info.summary),
                    note: None,
                    hint: None,
                    category: Some(info.category.to_string()),
                    cp_surface: info.cp_surface.map(|s| s.to_string()),
                    shown_as: None,
                    host: None,
                    mapping: None,
                };
                emit_stdout(format!("{}\n", d.render_json()).as_bytes(), "the explain output", format);
            } else {
                emit_stdout(
                    format!("panic {} - reserved: {}\n", n, info.summary).as_bytes(),
                    "the explain output",
                    format,
                );
            }
            0
        }
        Some(info) => {
            if format == ErrFormat::Json {
                let d = Diagnostic {
                    code: format!("PSA-R{}", n),
                    rule: info.rule.to_string(),
                    kind: diag::Kind::Runtime,
                    file: None,
                    sites: Vec::new(),
                    message: info.summary.to_string(),
                    note: None,
                    hint: info.fix.map(|s| s.to_string()),
                    // G-20 (G18-07b): the JSON object carries the
                    // category and CPython surface the text mode
                    // already prints.
                    category: Some(info.category.to_string()),
                    cp_surface: info.cp_surface.map(|s| s.to_string()),
                    shown_as: None,
                    host: None,
                    mapping: None,
                };
                emit_stdout(format!("{}\n", d.render_json()).as_bytes(), "the explain output", format);
            } else {
                // G-25 (3): the multi-line text form is assembled
                // first and written once, so a closed pipe fails
                // atomically instead of after the first line.
                let mut out = format!("panic {} - {} (PSA-R{})\n", n, info.summary, n);
                out.push_str(&format!("  category: {}\n", info.category));
                if let Some(cp) = info.cp_surface {
                    out.push_str(&format!("  CPython surface: {}\n", cp));
                }
                if let Some(fix) = info.fix {
                    out.push_str(&format!("  fix: {}\n", fix));
                }
                emit_stdout(out.as_bytes(), "the explain output", format);
            }
            0
        }
        // G-20: unknown panic code is a usage-class failure
        // (PSA-H001, rc=2) -- see explain().
        None => usage_fail(
            format,
            &format!("psa explain: unknown panic code {}", n),
            false,
        ),
    }
}

/// `psa explain PSA-H002` / `psa explain PSA-H003`: the code covers
/// several real rules, so render the whole rule list from
/// diag::HOST_RULES. Text lists each rule with its summary and hint;
/// JSON prints one diagnostic object per rule (NDJSON).
fn explain_host_code(code: &str, format: ErrFormat) -> i32 {
    let count = diag::HOST_RULES
        .iter()
        .filter(|(c, _, _, _)| *c == code)
        .count();
    // G-25 (3): both forms are assembled first and written once
    // (the JSON form is NDJSON: one object per rule).
    let mut out = String::new();
    if format == ErrFormat::Json {
        for &(c, r, summary, hint) in diag::HOST_RULES
            .iter()
            .filter(|(c, _, _, _)| *c == code)
        {
            let d = Diagnostic {
                code: c.to_string(),
                rule: r.to_string(),
                kind: diag::Kind::Host,
                file: None,
                sites: Vec::new(),
                message: summary.to_string(),
                note: None,
                hint: Some(hint.to_string()),
                category: None,
                cp_surface: None,
                shown_as: None,
                host: None,
                mapping: None,
            };
            out.push_str(&d.render_json());
            out.push('\n');
        }
    } else {
        out.push_str(&format!("{} ({} rules)\n", code, count));
        for &(_, r, summary, hint) in diag::HOST_RULES
            .iter()
            .filter(|(c, _, _, _)| *c == code)
        {
            out.push_str(&format!("  {}: {}\n", r, summary));
            out.push_str(&format!("    hint: {}\n", hint));
        }
    }
    emit_stdout(out.as_bytes(), "the explain output", format);
    0
}

/// `psa explain <rule>`: one host rule, rendered like a
/// SPECIAL_CODES entry but with its hint.
fn explain_host_rule(code: &str, rule: &str, summary: &str, hint: &str, format: ErrFormat) -> i32 {
    if format == ErrFormat::Json {
        let d = Diagnostic {
            code: code.to_string(),
            rule: rule.to_string(),
            kind: diag::Kind::Host,
            file: None,
            sites: Vec::new(),
            message: summary.to_string(),
            note: None,
            hint: Some(hint.to_string()),
            category: None,
            cp_surface: None,
            shown_as: None,
            host: None,
            mapping: None,
        };
        emit_stdout(format!("{}\n", d.render_json()).as_bytes(), "the explain output", format);
    } else {
        let out = format!("{} ({})\n  {}\n  hint: {}\n", code, rule, summary, hint);
        emit_stdout(out.as_bytes(), "the explain output", format);
    }
    0
}

fn explain_compile(code: &str, original: &str, format: ErrFormat) -> i32 {
    // Host codes with several real rules (G-01): PSA-H002/PSA-H003
    // used to be explained under made-up rule names
    // (host-file-error / host-pipeline-error) that never appear in
    // real output. Render the real rules from diag::HOST_RULES.
    // PSA-H012 (G-15, map-loc failures) is multi-rule the same way.
    // PSA-H013 (G-17) has one rule but lives in HOST_RULES too, so
    // it renders through the same list path; PSA-H014 (G-22) likewise.
    if code == "PSA-H002" || code == "PSA-H003" || code == "PSA-H012" || code == "PSA-H013" || code == "PSA-H014" {
        return explain_host_code(code, format);
    }
    // A rule name is a valid query too (G-01): `psa explain
    // cannot-read-file` resolves to its host rule, and likewise
    // for the single-rule host codes in SPECIAL_CODES below.
    let query = original.trim().to_ascii_lowercase();
    if let Some(&(c, r, summary, hint)) = diag::HOST_RULES
        .iter()
        .find(|(_, r, _, _)| *r == query.as_str())
    {
        return explain_host_rule(c, r, summary, hint, format);
    }
    // A SPECIAL_CODES entry, looked up by code or by rule name.
    let special = SPECIAL_CODES
        .iter()
        .find(|(c, _, _)| *c == code)
        .or_else(|| SPECIAL_CODES.iter().find(|(_, r, _)| *r == query.as_str()));
    if let Some((found_code, rule, summary)) = special {
        // G-20 (G18-07d): the hint comes from the same source as
        // the runtime diagnostic -- HOST_RULES for H004-H010 (G-19),
        // the call-site string for H011, the usage-fail string for
        // H001. G-32 (G31-02): the remaining special codes read the
        // same shared constants the runtime uses (diag.rs) -- the
        // use-after templates with placeholder words, the internal
        // hint for E6009, the generic unclassified hint for the
        // fallback buckets. No hint is ever written twice.
        let hint: Option<String> = diag::HOST_RULES
            .iter()
            .find(|(c, _, _, _)| *c == *found_code)
            .map(|(_, _, _, h)| h.to_string())
            .or_else(|| {
                if *found_code == "PSA-H011" {
                    Some("check that the module defines this name".to_string())
                } else if *found_code == "PSA-H001" {
                    Some("run `psa help` for usage".to_string())
                } else if *found_code == "PSA-E1001" {
                    Some(
                        diag::USE_AFTER_MOVE_HINT
                            .replace("{name}", "name")
                            .replace("{use_line}", "use-line")
                            .replace("{move_line}", "move-line"),
                    )
                } else if *found_code == "PSA-E1002" {
                    Some(
                        diag::USE_AFTER_DEL_HINT
                            .replace("{name}", "name")
                            .replace("{use_line}", "use-line"),
                    )
                } else if *found_code == "PSA-E6009" {
                    Some(diag::INTERNAL_HINT.to_string())
                } else if *found_code == "PSA-E9000"
                    || *found_code == "PSA-L900"
                    || *found_code == "PSA-P900"
                {
                    Some(diag::UNCLASSIFIED_HINT.to_string())
                } else {
                    None
                }
            });
        if format == ErrFormat::Json {
            let d = Diagnostic {
                code: found_code.to_string(),
                rule: rule.to_string(),
                kind: if found_code.starts_with("PSA-H") {
                    diag::Kind::Host
                } else if found_code.starts_with("PSA-L") {
                    diag::Kind::Lex
                } else if found_code.starts_with("PSA-P") {
                    diag::Kind::Parse
                } else {
                    diag::Kind::Emit
                },
                file: None,
                sites: Vec::new(),
                message: summary.to_string(),
                note: None,
                hint,
                category: None,
                cp_surface: None,
                shown_as: None,
                host: None,
                mapping: None,
            };
            emit_stdout(format!("{}\n", d.render_json()).as_bytes(), "the explain output", format);
        } else {
            let mut out = format!("{} ({})\n  {}\n", found_code, rule, summary);
            if let Some(h) = &hint {
                out.push_str(&format!("  hint: {}\n", h));
            }
            emit_stdout(out.as_bytes(), "the explain output", format);
        }
        return 0;
    }
    match diag::lookup_compile_code(code) {
        Some(e) => {
            if format == ErrFormat::Json {
                let d = Diagnostic {
                    code: e.code.to_string(),
                    rule: e.rule.to_string(),
                    kind: if e.internal {
                        diag::Kind::Internal
                    } else if e.code.starts_with("PSA-L") {
                        diag::Kind::Lex
                    } else if e.code.starts_with("PSA-P") {
                        diag::Kind::Parse
                    } else {
                        diag::Kind::Emit
                    },
                    file: None,
                    sites: Vec::new(),
                    message: e.pattern.to_string(),
                    note: e.note.map(|s| s.to_string()),
                    hint: e.hint.map(|s| s.to_string()),
                    category: None,
                    cp_surface: None,
                    // G-20 (G18-07c): the JSON object carries
                    // shown_as (the text `shown as:` line); the
                    // message keeps the raw template.
                    shown_as: e.clean.map(|s| s.to_string()),
                    host: None,
                    mapping: None,
                };
                emit_stdout(format!("{}\n", d.render_json()).as_bytes(), "the explain output", format);
            } else {
                let mut out = format!("{} ({})\n  message template: {}\n", e.code, e.rule, e.pattern);
                if let Some(clean) = e.clean {
                    out.push_str(&format!("  shown as: {}\n", clean));
                }
                if let Some(n) = e.note {
                    out.push_str(&format!("  note: {}\n", n));
                }
                if let Some(h) = e.hint {
                    out.push_str(&format!("  hint: {}\n", h));
                }
                emit_stdout(out.as_bytes(), "the explain output", format);
            }
            0
        }
        // G-20: unknown code is a usage-class failure (PSA-H001,
        // rc=2) -- see explain().
        None => usage_fail(
            format,
            &format!("psa explain: unknown code `{}`", original),
            false,
        ),
    }
}

// ---------------------------------------------------------------------
// psa map-loc <map.json> --psa <file>:<line> [--col N] | --sla <line>
// (SOURCEMAP-DESIGN §3.3; implementation package P2.)
//
// Prints one JSON object on stdout. Exit codes: 0 for a query
// result — including an explicit `unmapped` result, which is an
// answer, not a failure; 1 for map errors (unreadable /
// unparseable / stale sha / source not in map); 2 for bad
// arguments. The map's sources are sha-verified before any query
// is answered, so a stale map is a loud refusal, never a
// degraded answer.
// ---------------------------------------------------------------------

fn report_map_error(
    e: &srcmap::MapError,
    format: ErrFormat,
    extra_site: Option<diag::Site>,
) {
    // G-15 / DEF-PSA-MAPLOC-NO-DIAG-CODE: map failures carry the
    // stable code PSA-H012 (one rule per MapErrorKind, in
    // diag::HOST_RULES), rendered as one Diagnostic in both
    // formats so text and JSON can never drift apart; rc stays 1.
    // G-17: the size guardrail carries its own code PSA-H013
    // (rule map-too-large); every other map failure stays H012.
    // The message keeps the old kind + detail so nothing is lost.
    // G-24 (muse 34726): sites carry real positions only. A
    // position the MapError itself carries (bad-map parse /
    // segment positions) is attached from `e.site`; the query
    // site for not-in-map / source-index-out-of-range is
    // attached here from `extra_site` — the query line is only
    // known at the map-loc call site. File-level failures keep
    // honestly empty sites (no position to structure).
    let code = if e.kind == srcmap::MapErrorKind::MapTooLarge {
        "PSA-H013"
    } else {
        "PSA-H012"
    };
    let mut d = Diagnostic::host(
        code,
        e.kind_str(),
        format!("map-loc: {}: {}", e.kind_str(), e.detail),
    );
    if let Some(site) = &e.site {
        d.sites.push(site.clone());
    }
    if let Some(site) = extra_site {
        d.sites.push(site);
    }
    eprintln!("{}", d.render(format));
}

fn map_loc(args: &[String], format: ErrFormat) -> i32 {
    if args.is_empty() {
        usage_fail(format, "psa map-loc: missing <map.json>", true);
    }
    // G-21 / G18-04: a flag-like token in the map-file slot
    // is a misplaced flag, not a file.
    if args[0].starts_with('-') {
        usage_fail(format, &format!("psa map-loc: expected a map file, got flag-like `{}`", args[0]), false);
    }
    // G-21 / G18-04: only --psa / --sla / --col (all taking
    // values) are accepted after the map file.
    validate_rest_args(&args[1..], &[("--psa", true), ("--sla", true), ("--col", true)], "map-loc", format);
    let map_path = PathBuf::from(&args[0]);
    let rest = &args[1..];
    let psa_spec = parse_flag_value(rest, "--psa");
    let sla_spec = parse_flag_value(rest, "--sla");
    let col_spec = parse_flag_value(rest, "--col");
    match (&psa_spec, &sla_spec) {
        (Some(_), Some(_)) => {
            usage_fail(format, "psa map-loc: --psa and --sla are mutually exclusive (one query per invocation)", false);
        }
        (None, None) => {
            usage_fail(format, "psa map-loc: need exactly one of --psa <file>:<line> or --sla <line>", true);
        }
        _ => {}
    }
    let col: Option<u32> = match col_spec {
        Some(c) => match c.parse::<u32>() {
            Ok(n) if n >= 1 => Some(n),
            _ => {
                usage_fail(format, &format!("psa map-loc: --col needs a positive integer, got `{}`", c), false);
            }
        },
        None => None,
    };
    if col.is_some() && sla_spec.is_some() {
        usage_fail(format, "psa map-loc: --col only applies to --psa queries", false);
    }
    let map = match srcmap::SourceMap::read_from(&map_path) {
        Ok(m) => m,
        Err(e) => {
            report_map_error(&e, format, None);
            return 1;
        }
    };
    let map_dir = map_path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    // A stale map is a loud refusal, never a degraded answer.
    if let Err(e) = map.verify_sources(&map_dir) {
        report_map_error(&e, format, None);
        return 1;
    }
    let map_display = map_path.display().to_string();
    if let Some(spec) = psa_spec {
        // <file>:<line>, split at the last ':'.
        let (file, line_s) = match spec.rsplit_once(':') {
            Some((f, l)) if !f.is_empty() => (f, l),
            _ => {
                usage_fail(format, &format!("psa map-loc: --psa needs <file>:<line>, got `{}`", spec), false);
            }
        };
        let line: u32 = match line_s.parse() {
            Ok(n) if n >= 1 => n,
            _ => {
                usage_fail(format, &format!("psa map-loc: bad psa line in `{}`", spec), false);
            }
        };
        let source_idx = match map.resolve_source(file, &map_dir) {
            Ok(i) => i,
            Err(e) => {
                // G-24: the query position is a real position —
                // the site is the queried file:line, role query.
                report_map_error(&e, format, Some(diag::Site::new(line, "query")));
                return 1;
            }
        };
        if source_idx > u16::MAX as usize {
            // G-15: same defect shape as the other map failures
            // (bare message, no code); reachable only for maps
            // with more than 65535 sources. Aligned via PSA-H012.
            report_map_error(
                &srcmap::MapError::new(
                    srcmap::MapErrorKind::SourceIndexOutOfRange,
                    format!(
                        "source index {} exceeds the map format's range",
                        source_idx
                    ),
                ),
                format,
                // G-24: same query site as the not-in-map error
                // above — the queried file:line is a real position.
                Some(diag::Site::new(line, "query")),
            );
            return 1;
        }
        let source_path = map.sources[source_idx].path.clone();
        let col_json = match col {
            Some(c) => c.to_string(),
            None => "null".to_string(),
        };
        let query_json = format!(
            "\"query\":{{\"kind\":\"psa-to-sla\",\"source\":{},\"source_index\":{},\"line\":{},\"col\":{}}}",
            json_str(&source_path),
            source_idx,
            line,
            col_json
        );
        match map.lookup_psa(source_idx as u16, line, col) {
            srcmap::PsaLookup::Mapped {
                segments,
                approximate,
                note,
            } => {
                // All user segments for the line — never just the
                // first (design §3.3).
                let mut segs = String::new();
                for (i, &si) in segments.iter().enumerate() {
                    if i > 0 {
                        segs.push(',');
                    }
                    segs.push_str(&srcmap::segment_to_json(&map.segments[si]));
                }
                let mut out = String::new();
                out.push('{');
                out.push_str(&query_json);
                out.push_str(&format!(
                    ",\"status\":\"mapped\",\"approximate\":{},\"segments\":[{}],\"map\":{}",
                    approximate,
                    segs,
                    json_str(&map_display)
                ));
                if let Some(n) = &note {
                    out.push_str(&format!(",\"note\":{}", json_str(n)));
                }
                out.push('}');
                emit_stdout(format!("{}\n", out).as_bytes(), "the map-loc result", format);
            }
            srcmap::PsaLookup::Unmapped { reason } => {
                emit_stdout(
                    format!(
                        "{{{},\"status\":\"unmapped\",\"approximate\":false,\"reason\":{},\"map\":{}}}\n",
                        query_json,
                        json_str(&reason),
                        json_str(&map_display)
                    )
                    .as_bytes(),
                    "the map-loc result",
                    format,
                );
            }
        }
        return 0;
    }
    // --sla <line>: generated -> psa.
    let line: u32 = match sla_spec.unwrap().parse() {
        Ok(n) if n >= 1 => n,
        _ => {
            // G-15 / DEF-PSA-SLA-BADVALUE-BARE-RC2: bad --sla
            // values are usage failures like bad --col values
            // (PSA-H001, rc=2, JSON form included); the
            // message text is unchanged.
            usage_fail(
                format,
                "psa map-loc: --sla needs a positive integer line number",
                false,
            );
        }
    };
    let query_json = format!(
        "\"query\":{{\"kind\":\"sla-to-psa\",\"line\":{}}}",
        line
    );
    match map.lookup_gen(line) {
        srcmap::GenLookup::Mapped {
            segment,
            approximate,
            note,
        } => {
            let seg = &map.segments[segment];
            let status = if approximate { "approximate" } else { "mapped" };
            let mut out = String::new();
            out.push('{');
            out.push_str(&query_json);
            out.push_str(&format!(
                ",\"status\":\"{}\",\"approximate\":{},\"segment\":{}",
                status,
                approximate,
                srcmap::segment_to_json(seg)
            ));
            match (seg.src.source, seg.src.line) {
                (source, l) if l != 0 => {
                    let path = map
                        .sources
                        .get(source as usize)
                        .map(|s| s.path.clone())
                        .unwrap_or_default();
                    let snippet = map
                        .source_line_text(source, l, &map_dir)
                        .map(|t| json_str(&t))
                        .unwrap_or_else(|| "null".to_string());
                    let col_start = match seg.src.col_start {
                        Some(c) => c.to_string(),
                        None => "null".to_string(),
                    };
                    let col_end = match seg.src.col_end {
                        Some(c) => c.to_string(),
                        None => "null".to_string(),
                    };
                    out.push_str(&format!(
                        ",\"source\":{{\"path\":{},\"source_index\":{},\"line\":{},\"col_start\":{},\"col_end\":{},\"snippet\":{}}}",
                        json_str(&path),
                        source,
                        l,
                        col_start,
                        col_end,
                        snippet
                    ));
                }
                // Prelude / unanchored synthetic: there is no psa
                // line to report, and the segment itself says so
                // (origin + precision none) — no invented source.
                _ => out.push_str(",\"source\":null"),
            }
            out.push_str(&format!(",\"map\":{}", json_str(&map_display)));
            if let Some(n) = &note {
                out.push_str(&format!(",\"note\":{}", json_str(n)));
            }
            out.push('}');
            emit_stdout(format!("{}\n", out).as_bytes(), "the map-loc result", format);
        }
        srcmap::GenLookup::Unmapped { reason } => {
            emit_stdout(
                format!(
                    "{{{},\"status\":\"unmapped\",\"approximate\":false,\"reason\":{},\"map\":{}}}\n",
                    query_json,
                    json_str(&reason),
                    json_str(&map_display)
                )
                .as_bytes(),
                "the map-loc result",
                format,
            );
        }
    }
    0
}

/// Stage B: the outcome of placing the runtime module beside an
/// emitted `.sla`.
#[derive(Debug, PartialEq, Eq)]
enum RuntimeWrite {
    /// The module was (re)written.
    Written,
    /// The module already held exactly this text; left untouched
    /// so its mtime (and any cache keyed on it) stays stable.
    Unchanged,
}

/// Stage B: write the runtime module text as `psa_runtime.sla`
/// in `dir`, under the sibling rules:
/// (a) missing file -> write it;
/// (b) an existing psa-generated module (header marker present)
///     is overwritten only when its content differs;
/// (c) an existing file WITHOUT the marker is never clobbered —
///     the emit fails loudly instead;
/// (d) identical content -> no rewrite.
fn write_runtime_sibling(dir: &Path, runtime_src: &str) -> Result<RuntimeWrite, Diagnostic> {
    let path = dir.join(emit::RUNTIME_FILE_NAME);
    let write = |path: &Path| -> Result<RuntimeWrite, Diagnostic> {
        std::fs::write(path, runtime_src).map_err(|e| {
            Diagnostic::host(
                "PSA-H002",
                "cannot-write-file",
                format!("cannot write {}: {}", path.display(), e),
            )
        })?;
        Ok(RuntimeWrite::Written)
    };
    match std::fs::read(&path) {
        Ok(existing) => {
            if existing == runtime_src.as_bytes() {
                Ok(RuntimeWrite::Unchanged)
            } else if existing.starts_with(emit::RUNTIME_MARKER.as_bytes()) {
                write(&path)
            } else {
                Err(Diagnostic::host(
                    "PSA-H002",
                    "runtime-file-foreign",
                    format!(
                        "refusing to overwrite {}: the file exists but was not generated by psa (no psa header marker)",
                        path.display()
                    ),
                ))
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => write(&path),
        Err(e) => Err(Diagnostic::host(
            "PSA-H002",
            "cannot-read-file",
            format!("cannot read {}: {}", path.display(), e),
        )),
    }
}

#[cfg(test)]
mod stage_b_tests {
    use super::{write_runtime_sibling, RuntimeWrite};
    use crate::emit;
    use std::path::PathBuf;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "psa-stage-b-{}-{}",
            std::process::id(),
            tag
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn runtime_text(body: &str) -> String {
        format!("{}\n{}", emit::RUNTIME_MARKER, body)
    }

    #[test]
    fn sibling_created_when_missing() {
        let dir = scratch("create");
        let text = runtime_text("fn a() {}\n");
        let out = write_runtime_sibling(&dir, &text).unwrap();
        assert_eq!(out, RuntimeWrite::Written);
        let on_disk = std::fs::read_to_string(dir.join(emit::RUNTIME_FILE_NAME)).unwrap();
        assert_eq!(on_disk, text);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sibling_unchanged_when_identical() {
        let dir = scratch("unchanged");
        let text = runtime_text("fn a() {}\n");
        assert_eq!(
            write_runtime_sibling(&dir, &text).unwrap(),
            RuntimeWrite::Written
        );
        let path = dir.join(emit::RUNTIME_FILE_NAME);
        let mtime = std::fs::metadata(&path).unwrap().modified().unwrap();
        let out = write_runtime_sibling(&dir, &text).unwrap();
        assert_eq!(out, RuntimeWrite::Unchanged);
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            mtime,
            "identical content must not be rewritten (mtime stability)"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sibling_overwritten_when_marked_and_different() {
        let dir = scratch("overwrite");
        let old = runtime_text("fn old() {}\n");
        let new = runtime_text("fn new() {}\n");
        assert_eq!(
            write_runtime_sibling(&dir, &old).unwrap(),
            RuntimeWrite::Written
        );
        assert_eq!(
            write_runtime_sibling(&dir, &new).unwrap(),
            RuntimeWrite::Written
        );
        let on_disk = std::fs::read_to_string(dir.join(emit::RUNTIME_FILE_NAME)).unwrap();
        assert_eq!(on_disk, new);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sibling_refuses_foreign_file() {
        let dir = scratch("foreign");
        let path = dir.join(emit::RUNTIME_FILE_NAME);
        std::fs::write(&path, "fn mine() {}\n").unwrap();
        let text = runtime_text("fn a() {}\n");
        let err = write_runtime_sibling(&dir, &text).unwrap_err();
        assert!(
            format!("{}", err).contains("not generated by psa"),
            "unexpected diagnostic: {}",
            err
        );
        // The user file is untouched.
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "fn mine() {}\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
