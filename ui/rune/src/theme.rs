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
        // Default Stark Varg palette: Stark Obsidian (dark) & Stark Chalk (high-contrast daylight).
        let mut p = if system_dark {
            Self {
                bg: parse_hex("#09090b", Color::BLACK),
                surface: parse_hex("#111114", Color::BLACK),
                border: parse_hex("#232329", Color::BLACK),
                fg: parse_hex("#f4f4f5", Color::WHITE),
                muted: parse_hex("#a1a1aa", Color::WHITE),
                accent: parse_hex("#e11d48", Color::WHITE),
                ok: parse_hex("#10b981", Color::WHITE),
                warn: parse_hex("#f59e0b", Color::WHITE),
                shadow: parse_hex("#000000", Color::BLACK).alpha(0.5),
                omarchy_loaded: false,
            }
        } else {
            Self {
                bg: parse_hex("#f7f7f5", Color::WHITE),
                surface: parse_hex("#ffffff", Color::WHITE),
                border: parse_hex("#d4d4d8", Color::BLACK),
                fg: parse_hex("#0a0a0c", Color::BLACK),
                muted: parse_hex("#52525b", Color::BLACK),
                accent: parse_hex("#d90429", Color::BLACK),
                ok: parse_hex("#047857", Color::BLACK),
                warn: parse_hex("#b45309", Color::BLACK),
                shadow: parse_hex("#0a0a0c", Color::BLACK).alpha(0.10),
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
