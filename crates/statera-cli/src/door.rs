//! Omarchy Server BBS Door (`statera door`).
//!
//! Honors `omacom/omarchy/plans/server.md`: reads `~/.config/omarchy/current/theme/colors.toml`
//! when present, degrades gracefully to clean ASCII on `TERM=linux` or `NO_COLOR`, and never
//! prints banners on non-interactive JSON commands.

use std::env;
use std::fs;
use std::path::Path;

use statera_store::db::StateraDb;

fn detect_accent_hex() -> Option<String> {
    let home = env::var("HOME").ok()?;
    let path = Path::new(&home).join(".config/omarchy/current/theme/colors.toml");
    let content = fs::read_to_string(path).ok()?;
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("accent")
            && let Some((_, val)) = rest.split_once('=')
        {
            return Some(val.trim().trim_matches('"').to_owned());
        }
    }
    None
}

pub(crate) fn render_bbs_door(db_path: &Path) -> Result<String, Box<dyn std::error::Error>> {
    let db = StateraDb::open(db_path)?;
    let company = db.company_name(1)?;
    let rep = db.verify_all()?;
    let term = env::var("TERM").unwrap_or_default();
    let ascii_only = term == "linux" || env::var_os("NO_COLOR").is_some();
    let theme = detect_accent_hex().unwrap_or_else(|| "default".to_owned());

    let rule = if ascii_only {
        "+------------------------------------------------------------------+"
    } else {
        "╔══════════════════════════════════════════════════════════════════╗"
    };
    let bot = if ascii_only {
        "+------------------------------------------------------------------+"
    } else {
        "╚══════════════════════════════════════════════════════════════════╝"
    };
    let bar = if ascii_only { "|" } else { "║" };
    let status = if rep.ok { "PASS (0 issues)" } else { "FAIL" };

    Ok(format!(
        "{rule}\n\
{bar}  STATERA ERP · OMARCHY SERVER DOOR    theme={theme:<20} {bar}\n\
{bar}  Company: {company:<55} {bar}\n\
{bar}  Self-Proof: {status:<52} {bar}\n\
{bar}  Posted Moves: {:<6}  ML-DSA-65 Audit Links: {:<19} {bar}\n\
{bar}  Trial Balance: {}.{:02} EUR == {}.{:02} EUR{:>27} {bar}\n\
{bar}  PQC Posture: X25519MLKEM768 + ML-DSA-65 + age1pq1                {bar}\n\
{bar}  [V] statera verify  [M] statera mcp  [B] statera backup  [Q] Out {bar}\n\
{bot}",
        rep.posted_moves_checked,
        rep.audit_entries_verified,
        rep.total_debit_minor / 100,
        rep.total_debit_minor % 100,
        rep.total_credit_minor / 100,
        rep.total_credit_minor % 100,
        ""
    ))
}
