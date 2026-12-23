//! Pure-Rust PDF text-stream extraction (`FlateDecode` via `flate2` + PDF `Tj`/`TJ` operators)
//! with deadlock-free, bounded, timed `pdftotext` and `tesseract` (`deu+eng`) OCR helpers.

use std::io::{Read as _, Write as _};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use flate2::read::ZlibDecoder;

const MAX_EXTRACTED_CHARS: usize = 64_000;
const MAX_DECOMPRESSED_STREAM_BYTES: u64 = 4 * 1024 * 1024;
const MAX_PDF_STREAMS: usize = 64;
const MAX_TOTAL_INFLATED_BYTES: usize = 16 * 1024 * 1024;
const MAX_CHILD_STDOUT_BYTES: u64 = 512 * 1024;
const CHILD_TIMEOUT: Duration = Duration::from_secs(8);

fn find_bin(name: &str) -> Option<String> {
    let std_usr = format!("/usr/bin/{name}");
    if std::path::Path::new(&std_usr).is_file() {
        return Some(std_usr);
    }
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join(name);
        if cand.is_file() {
            return Some(cand.to_string_lossy().into_owned());
        }
    }
    None
}

/// Spawn an external text extractor without pipe deadlock: feeds `stdin` and drains `stdout`
/// concurrently on scoped threads, enforces `MAX_CHILD_STDOUT_BYTES`, and kills the child on timeout.
fn run_external_extractor(bin: &str, args: &[&str], raw_bytes: &[u8]) -> Option<String> {
    let mut cmd = Command::new(bin);
    cmd.env_clear()
        .env("LC_ALL", "C.UTF-8")
        .current_dir(std::env::temp_dir())
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Ok(path_val) = std::env::var("PATH") {
        cmd.env("PATH", path_val);
    }
    let mut child = cmd.spawn().ok()?;
    let mut stdin = child.stdin.take()?;
    let stdout = child.stdout.take()?;
    let input = raw_bytes.to_vec();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&input);
        drop(stdin);
    });
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.take(MAX_CHILD_STDOUT_BYTES).read_to_end(&mut buf);
        buf
    });
    let deadline = Instant::now() + CHILD_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let _ = writer.join();
    let out_bytes = reader.join().ok()?;
    if !status.is_some_and(|s| s.success()) {
        return None;
    }
    let text = String::from_utf8_lossy(&out_bytes).trim().to_owned();
    if text.is_empty() { None } else { Some(text) }
}

fn try_pdftotext(raw_bytes: &[u8]) -> Option<String> {
    let bin = find_bin("pdftotext")?;
    run_external_extractor(&bin, &["-", "-"], raw_bytes)
}

fn try_tesseract_image(raw_bytes: &[u8]) -> Option<String> {
    let bin = find_bin("tesseract")?;
    run_external_extractor(&bin, &["stdin", "stdout", "-l", "deu+eng"], raw_bytes)
}

fn unescape_pdf_literal(bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < bytes.len() && out.len() < MAX_EXTRACTED_CHARS {
        let b = bytes[i];
        if b == b'\\' && i + 1 < bytes.len() {
            i += 1;
            match bytes[i] {
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'(' => out.push('('),
                b')' => out.push(')'),
                b'\\' => out.push('\\'),
                c if (b'0'..=b'7').contains(&c) => {
                    let mut val = u32::from(c - b'0');
                    for _ in 0..2 {
                        if i + 1 < bytes.len() && (b'0'..=b'7').contains(&bytes[i + 1]) {
                            i += 1;
                            val = val * 8 + u32::from(bytes[i] - b'0');
                        }
                    }
                    if let Some(ch) = char::from_u32(val) {
                        out.push(ch);
                    }
                }
                other => out.push(char::from(other)),
            }
        } else if (0x20..=0x7E).contains(&b) || b >= 0xA0 {
            out.push(char::from(b));
        } else if b == b'\n' || b == b'\r' || b == b'\t' {
            out.push(' ');
        }
        i += 1;
    }
    out
}

fn extract_pdf_text_operators(stream: &[u8], out: &mut String) {
    let mut i = 0;
    let mut depth = 0_usize;
    let mut start = 0_usize;
    while i < stream.len() && out.len() < MAX_EXTRACTED_CHARS {
        match stream[i] {
            b'\\' if depth > 0 => {
                i += 2;
                continue;
            }
            b'(' => {
                if depth == 0 {
                    start = i + 1;
                }
                depth += 1;
            }
            b')' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    let frag = unescape_pdf_literal(&stream[start..i]);
                    let trimmed = frag.trim();
                    if !trimmed.is_empty() {
                        if !out.is_empty() && !out.ends_with('\n') && !out.ends_with(' ') {
                            out.push(' ');
                        }
                        out.push_str(trimmed);
                    }
                }
            }
            b'T' if depth == 0
                && i + 1 < stream.len()
                && matches!(stream[i + 1], b'd' | b'D' | b'*')
                && !out.ends_with('\n') =>
            {
                out.push('\n');
            }
            _ => {}
        }
        i += 1;
    }
}

/// Pure-Rust fallback extractor for digital PDFs (`stream..endstream` with bounded `FlateDecode`).
pub fn extract_pdf_text_pure_rust(raw_bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut pos = 0;
    let mut streams_seen = 0_usize;
    let mut total_inflated = 0_usize;
    while pos + 6 < raw_bytes.len()
        && out.len() < MAX_EXTRACTED_CHARS
        && streams_seen < MAX_PDF_STREAMS
        && total_inflated < MAX_TOTAL_INFLATED_BYTES
    {
        let Some(rel) = raw_bytes[pos..].windows(6).position(|w| w == b"stream") else {
            break;
        };
        let mut s_start = pos + rel + 6;
        if raw_bytes.get(s_start) == Some(&b'\r') {
            s_start += 1;
        }
        if raw_bytes.get(s_start) == Some(&b'\n') {
            s_start += 1;
        }
        let Some(end_rel) = raw_bytes[s_start..].windows(9).position(|w| w == b"endstream") else {
            break;
        };
        let s_end = s_start + end_rel;
        let slice = &raw_bytes[s_start..s_end];
        streams_seen += 1;
        let remaining = u64::try_from(MAX_TOTAL_INFLATED_BYTES.saturating_sub(total_inflated)).unwrap_or(0);
        let cap = remaining.min(MAX_DECOMPRESSED_STREAM_BYTES);
        let mut inflated = Vec::new();
        let mut dec = ZlibDecoder::new(slice).take(cap);
        if dec.read_to_end(&mut inflated).is_ok() && !inflated.is_empty() {
            total_inflated = total_inflated.saturating_add(inflated.len());
            extract_pdf_text_operators(&inflated, &mut out);
        } else {
            extract_pdf_text_operators(slice, &mut out);
        }
        pos = s_end + 9;
    }
    if out.trim().is_empty() {
        extract_pdf_text_operators(raw_bytes, &mut out);
    }
    out.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
        .chars()
        .take(MAX_EXTRACTED_CHARS)
        .collect()
}

/// Smart multi-stage document text extraction: `pdftotext` → pure-Rust PDF `FlateDecode` →
/// `tesseract` OCR (`deu+eng`) for images → UTF-8 text. Never dumps raw binary garbage for scans.
pub fn extract_text_smart(filename: &str, raw_bytes: &[u8]) -> String {
    let ext = std::path::Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    if ext.eq_ignore_ascii_case("pdf") && raw_bytes.starts_with(b"%PDF") {
        if let Some(txt) = try_pdftotext(raw_bytes) {
            return txt.chars().take(MAX_EXTRACTED_CHARS).collect();
        }
        let pure = extract_pdf_text_pure_rust(raw_bytes);
        if !pure.trim().is_empty() {
            return pure;
        }
        return String::new();
    }
    if ["png", "jpg", "jpeg", "webp", "tiff", "tif"]
        .iter()
        .any(|cand| ext.eq_ignore_ascii_case(cand))
    {
        return try_tesseract_image(raw_bytes)
            .map(|s| s.chars().take(MAX_EXTRACTED_CHARS).collect())
            .unwrap_or_default();
    }
    if let Ok(utf8) = std::str::from_utf8(raw_bytes) {
        return utf8.chars().take(MAX_EXTRACTED_CHARS).collect();
    }
    raw_bytes
        .iter()
        .take(MAX_EXTRACTED_CHARS)
        .map(|&b| {
            if b.is_ascii_graphic() || b == b' ' || b == b'\n' || b == b'\t' {
                char::from(b)
            } else {
                ' '
            }
        })
        .collect()
}
