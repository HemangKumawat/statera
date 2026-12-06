//! Omarchy `colors.toml` theme adapter and Rune typography tokens for Statera.

use std::env;
use std::fs;
use std::path::PathBuf;

use rune::{Color, TextStyle};

fn parse_hex(s: &str, fallback: Color) -> Color {
    rune::color::hex(s).unwrap_or(fallback)
}

/// Active visual palette resolved from `~/.config/omarchy/current/theme/colors.toml`
/// or a crisp Tokyo Night / warm-paper fallback.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Palette {
    pub(crate) bg: Color,
    pub(crate) surface: Color,
    pub(crate) border: Color,
    pub(crate) fg: Color,
    pub(crate) muted: Color,
    pub(crate) accent: Color,
    pub(crate) ok: Color,
    pub(crate) warn: Color,
    pub(crate) shadow: Color,
    pub(crate) omarchy_loaded: bool,
}

impl Palette {
    pub(crate) fn load(system_dark: bool) -> Self {
        let mut p = if system_dark {
            Self {
                bg: parse_hex("#0d1017", Color::BLACK),
                surface: parse_hex("#141923", Color::BLACK),
                border: parse_hex("#252d3d", Color::BLACK),
                fg: parse_hex("#e6edf3", Color::WHITE),
                muted: parse_hex("#8b949e", Color::WHITE),
                accent: parse_hex("#7aa2f7", Color::WHITE),
                ok: parse_hex("#9ece6a", Color::WHITE),
                warn: parse_hex("#f7768e", Color::WHITE),
                shadow: parse_hex("#000000", Color::BLACK).alpha(0.45),
                omarchy_loaded: false,
            }
        } else {
            Self {
                bg: parse_hex("#f6f3ec", Color::WHITE),
                surface: parse_hex("#fffdf8", Color::WHITE),
                border: parse_hex("#d8d0c0", Color::BLACK),
                fg: parse_hex("#1f2430", Color::BLACK),
                muted: parse_hex("#5a6270", Color::BLACK),
                accent: parse_hex("#2a5bd7", Color::BLACK),
                ok: parse_hex("#2e7d32", Color::BLACK),
                warn: parse_hex("#c62828", Color::BLACK),
                shadow: parse_hex("#1f2430", Color::BLACK).alpha(0.12),
                omarchy_loaded: false,
            }
        };

        if let Some(home) = env::var_os("HOME") {
            let path = PathBuf::from(home)
                .join(".config")
                .join("omarchy")
                .join("current")
                .join("theme")
                .join("colors.toml");
            if let Ok(raw) = fs::read_to_string(path)
                && let Ok(tbl) = raw.parse::<toml::Table>()
            {
                if let Some(s) = tbl.get("background").and_then(toml::Value::as_str) {
                    p.bg = parse_hex(s, p.bg);
                }
                if let Some(s) = tbl.get("foreground").and_then(toml::Value::as_str) {
                    p.fg = parse_hex(s, p.fg);
                }
                if let Some(s) = tbl.get("accent").and_then(toml::Value::as_str) {
                    p.accent = parse_hex(s, p.accent);
                }
                if let Some(s) = tbl.get("color2").and_then(toml::Value::as_str) {
                    p.ok = parse_hex(s, p.ok);
                }
                if let Some(s) = tbl.get("color1").and_then(toml::Value::as_str) {
                    p.warn = parse_hex(s, p.warn);
                }
                if let Some(s) = tbl.get("color8").and_then(toml::Value::as_str) {
                    p.muted = parse_hex(s, p.muted);
                }
                p.omarchy_loaded = true;
            }
        }
        p
    }
}

pub(crate) const EYEBROW: TextStyle = TextStyle::new(11.0, 700.0).lh(15.0).tracking(1.4);
pub(crate) const H1: TextStyle = TextStyle::new(30.0, 700.0).lh(36.0).tracking(-0.4);
pub(crate) const H2: TextStyle = TextStyle::new(16.0, 700.0).lh(22.0);
pub(crate) const KPI: TextStyle = TextStyle::new(24.0, 700.0).lh(30.0);
pub(crate) const BODY: TextStyle = TextStyle::new(14.0, 400.0).lh(21.0);
pub(crate) const BADGE: TextStyle = TextStyle::new(11.0, 700.0).lh(15.0).tracking(0.6);
