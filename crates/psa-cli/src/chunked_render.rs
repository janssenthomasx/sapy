// The host has already acquired one immutable, bounded file buffer under
// the matching read grant. This action never owns or closes that handle.
// Validate the entire input first (including late NUL). Copy only matching
// rows into bounded output blocks; no input-sized scratch allocation.
use super::wide_words;
use std::fmt::Write;

pub(super) fn emit(raw: &mut String, cap: i64) {
    writeln!(raw, "    if n > {cap} {{ return 2; }};").unwrap();
    raw.push_str(CHECK_INPUT);
    raw.push_str(wide_words::SCALE);
    raw.push_str(ROWS);
    push_byte(raw, "decimal[j as i64]", "                        ");
    raw.push_str(CONTENTS);
    push_byte(raw, "b as u8", "                    ");
    raw.push_str("                    off = off + 1;\n                }\n");
    push_byte(raw, "10", "                ");
    raw.push_str(RESET);
    raw.push_str(wide_words::SEARCH);
    raw.push_str(DRAIN);
}
fn push_byte(raw: &mut String, value: &str, pad: &str) {
    writeln!(raw, "{pad}if used >= 65536 {{ return 2; }};").unwrap();
    writeln!(raw, "{pad}stage[used as i64] = {value};").unwrap();
    writeln!(raw, "{pad}used = used + 1;").unwrap();
    writeln!(raw, "{pad}if used == 65536 {{").unwrap();
    writeln!(raw, "{pad}    if sla_io_write_all(out_handle, PTR_BYTE_ADD(&stage, 0), used) != 0 {{ return 2; }};").unwrap();
    writeln!(raw, "{pad}    used = 0;").unwrap();
    writeln!(raw, "{pad}}};").unwrap();
}
const CHECK_INPUT: &str = r#"    let source = sa_fs_read_buffer_data(data_handle);
    let has_nul: bool = false;
    let pos: u64 = 0;
    while pos < n {
        let code = sa_string_code_point_at(source, n, pos);
        if code < 0 { return 2; };
        if code > 127 { return 2; };
        if code == 0 { has_nul = true; };
        pos = pos + 1;
    }
"#;
const ROWS: &str = r#"    let out_handle = sla_io_stdout();
    let stage = [0u8; 65536];
    let decimal = [0u8; 32];
    let used: u64 = 0;
    let digits: u64 = 0;
    let i: u64 = 0;
    let start: u64 = 0;
    let __psa_line_seen: u64 = 0;
    let __psa_line_window: u64 = 0;
    let number: i64 = 1;
    let __psa_line_hit: bool = false;
    let found: bool = false;
    while i <= n {
        let __psa_line_byte: i32 = 10;
        if i < n {
            __psa_line_byte = sa_string_code_point_at(source, n, i);
            if __psa_line_byte < 0 { return 2; };
            if __psa_line_byte > 127 { return 2; };
        };
        if __psa_line_byte == 10 {
            if __psa_line_hit {
                if has_nul { return 3; };
                if start >= i { return 2; };
                if i > n { return 2; };
                if numbered {
                    digits = 0;
                    if sla_fmt_i64_into(number, 10, PTR_BYTE_ADD(&decimal, 0), 32, &digits) != 0 { return 2; };
                    if digits == 0 { return 2; };
                    if digits >= 32 { return 2; };
                    decimal[digits as i64] = 58;
                    let j: u64 = 0;
                    while j <= digits {
"#;
const CONTENTS: &str = r#"                        j = j + 1;
                    }
                };
                let off = start;
                while off < i {
                    let b = sa_string_code_point_at(source, n, off);
                    if b < 0 { return 2; };
                    if b > 127 { return 2; };
"#;
const RESET: &str = r#"                found = true;
            };
            __psa_line_hit = false;
            __psa_line_seen = 0;
            __psa_line_window = 0;
            start = i + 1;
            number = number + 1;
        } else if !__psa_line_hit {
            if folded {
                if __psa_line_byte >= 65 {
                    if __psa_line_byte <= 90 { __psa_line_byte = __psa_line_byte + 32; };
                };
            };
"#;
const DRAIN: &str = r#"        i = i + 1;
    }
    if used > 0 {
        if used >= 65536 { return 2; };
        if sla_io_write_all(out_handle, PTR_BYTE_ADD(&stage, 0), used) != 0 { return 2; };
    };
    if found { return 0; };
    return 1;
}

"#;
