//! Embed compiled React/Vite frontend assets from `../../ui/app/dist/` directly into the
//! single static Rust binary with zero extra crate dependencies and zero `unsafe`.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

fn walk_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        if p.is_dir() {
            walk_files(root, &p, out);
        } else if p.is_file()
            && let Ok(rel) = p.strip_prefix(root)
        {
            let key = rel.to_string_lossy().replace('\\', "/");
            out.push((key, p));
        }
    }
}

fn mime_for(path: &str) -> &'static str {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "application/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("ico") => "image/x-icon",
        Some("json") => "application/json; charset=utf-8",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    }
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let dist_dir = manifest_dir.join("../../ui/app/dist");
    println!("cargo:rerun-if-changed={}", dist_dir.display());

    let mut files = Vec::new();
    if dist_dir.is_dir() {
        walk_files(&dist_dir, &dist_dir, &mut files);
        for (_, p) in &files {
            println!("cargo:rerun-if-changed={}", p.display());
        }
    }

    let mut code = String::new();
    if files.is_empty() {
        code.push_str(
            "#[must_use]\npub(crate) fn lookup_ui_asset(_rel_path: &str) -> Option<(&'static [u8], &'static str)> {\n    None\n}\n",
        );
    } else {
        code.push_str(
            "#[must_use]\npub(crate) fn lookup_ui_asset(rel_path: &str) -> Option<(&'static [u8], &'static str)> {\n    match rel_path.trim_start_matches('/') {\n",
        );
        for (rel, abs) in &files {
            let abs_canon = fs::canonicalize(abs).unwrap_or_else(|_| abs.clone());
            let abs_str = abs_canon.to_string_lossy();
            let mime = mime_for(rel);
            let _ = writeln!(
                code,
                "        {rel:?} => Some((include_bytes!({abs_str:?}), {mime:?})),"
            );
        }
        code.push_str("        _ => None,\n    }\n}\n");
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap_or_default());
    let dest = out_dir.join("embedded_ui.rs");
    fs::write(dest, code).expect("write embedded_ui.rs");
}
