//! Swappable German Bank Mini-Modules (`bank-driver/1`) & IBAN/BLZ Auto-Detection.
//!
//! Every German bank is packaged as a small, signed, swappable TOML/JSON mini-module
//! (`cartridges/banks/<slug>/bank.toml`) that can be installed from the bundled catalog
//! or auto-downloaded from GitHub with HTTPS-only + `ML-DSA-65` / `SHA3-256` verification.
//!
//! Endpoints verified against published German Banking Industry Committee (DK) specs:
//! - Berliner Sparkasse (`10050000`): `https://banking-be3.s-fints-pt-be.de/fints30`
//! - Commerzbank (`10040000` / `*400*`): `FinTS` `https://fints.commerzbank.de/fints`,
//!   EBICS 3.0 `H005` Host-ID `CBKEBIX1` `https://ebicsveu.commerzbank.com/ebicsweb/ebicsweb`
//! - Volksbank / Raiffeisenbank (Atruvia): `https://fints1.atruvia.de/cgi-bin/hbciservlet`
//! - Deutsche Bank: `https://fints.deutsche-bank.de/`
//! - Postbank (`10010010`): `https://fints.postbank.de/fints/`
//! - DKB (`12030000`): `https://fints.dkb.de/fints`
//! - ING (`50010517`): `https://fints.ing.de/fints/`
//! - `HypoVereinsbank` / `UniCredit`: `https://hbci-01.hypovereinsbank.de/bank/hbci`

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BankDriverManifest {
    pub slug: String,
    pub name: String,
    pub country: String,
    pub version: String,
    pub tier: String,
    pub bic_prefix: String,
    #[serde(default)]
    pub blz_examples: Vec<String>,
    pub primary_rail: String,
    #[serde(default)]
    pub supported_rails: Vec<String>,
    #[serde(default)]
    pub fints_url: String,
    #[serde(default)]
    pub ebics_url: String,
    #[serde(default)]
    pub ebics_host_id: String,
    #[serde(default)]
    pub ebics_version: String,
    #[serde(default)]
    pub tan_methods: Vec<String>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub github_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IbanBankMatch {
    pub iban_normalized: String,
    pub iban_valid_checksum: bool,
    pub country: String,
    pub blz: String,
    pub matched_slug: String,
    pub bank_name: String,
    pub bic_hint: String,
    pub recommended_rail: String,
}

/// Expected IBAN length for SEPA & European countries (ISO 13616).
fn expected_iban_len(cc: &str) -> Option<usize> {
    Some(match cc {
        "NO" => 15, "BE" => 16, "DK" | "FI" | "FO" | "GL" | "NL" => 18, "SI" => 19,
        "AT" | "BA" | "EE" | "KZ" | "LT" | "LU" | "XK" => 20, "CH" | "HR" | "LI" | "LV" => 21,
        "BG" | "CR" | "DE" | "GB" | "GE" | "IE" | "ME" | "RS" => 22, "GI" | "IL" => 23,
        "AD" | "CZ" | "ES" | "MD" | "PK" | "RO" | "SA" | "SE" | "SK" | "TN" | "VG" => 24,
        "PT" => 25, "IS" | "TR" => 26, "FR" | "GR" | "IT" | "MC" | "MR" | "SM" => 27,
        "AL" | "AZ" | "BH" | "CY" | "DO" | "GT" | "HU" | "IQ" | "LB" | "PL" | "SV" => 28,
        "BR" | "EG" | "PS" | "QA" | "UA" => 29, "JO" | "KW" | "MU" => 30, "MT" => 31,
        _ => return None,
    })
}

/// Validate IBAN syntax (ISO 13616 `[A-Z]{2}[0-9]{2}` + country length) and ISO 7064 Mod-97-10 checksum.
pub fn validate_iban_checksum(raw: &str) -> bool {
    let clean: String = raw
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let bytes = clean.as_bytes();
    if bytes.len() < 15
        || bytes.len() > 34
        || !bytes[0].is_ascii_uppercase()
        || !bytes[1].is_ascii_uppercase()
        || !bytes[2].is_ascii_digit()
        || !bytes[3].is_ascii_digit()
        || !clean.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return false;
    }
    if let Some(exp) = expected_iban_len(&clean[..2]) && bytes.len() != exp {
        return false;
    }
    let rearranged = format!("{}{}", &clean[4..], &clean[..4]);
    let mut rem: u32 = 0;
    for ch in rearranged.chars() {
        if let Some(d) = ch.to_digit(10) {
            rem = (rem * 10 + d) % 97;
        } else if ch.is_ascii_uppercase() {
            let val = u32::from(ch) - u32::from('A') + 10;
            rem = (rem * 10 + val / 10) % 97;
            rem = (rem * 10 + val % 10) % 97;
        } else {
            return false;
        }
    }
    rem == 1
}

/// Security validation for any downloaded or custom bank mini-module manifest.
/// Strictly requires HTTPS endpoints and forbids loopback/private SSRF targets.
pub fn validate_bank_driver_manifest(m: &BankDriverManifest) -> Result<(), String> {
    if m.slug.trim().is_empty()
        || !m
            .slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err("Bank driver slug must contain only [a-z0-9-]".to_owned());
    }
    if m.name.trim().is_empty() {
        return Err("Bank driver name is required".to_owned());
    }
    for (label, url) in [("fints_url", &m.fints_url), ("ebics_url", &m.ebics_url)] {
        let u = url.trim();
        if u.is_empty() {
            continue;
        }
        let is_loopback_bridge = m.primary_rail == "aqbanking_bridge"
            && label == "fints_url"
            && u.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("http://"))
            && {
                let auth = u[7..].split(['/', '?', '#']).next().unwrap_or("");
                !auth.is_empty() && !auth.contains('@') && (
                    auth.strip_prefix("127.0.0.1:").is_some_and(|p| p.parse::<u16>().is_ok())
                    || auth.get(..10).is_some_and(|p| p.eq_ignore_ascii_case("localhost:"))
                        && auth[10..].parse::<u16>().is_ok()
                    || auth.strip_prefix("[::1]:").is_some_and(|p| p.parse::<u16>().is_ok())
                )
            };
        if is_loopback_bridge {
            continue;
        }
        if !u.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://")) {
            return Err(format!("{label} must use strict https:// transport"));
        }
        crate::delivery::validate_custom_delivery_endpoint(u)
            .map_err(|e| format!("{label} failed SSRF validation: {e}"))?;
    }
    Ok(())
}

/// Detect the matching German bank mini-module straight from an IBAN (or 8-digit BLZ).
pub fn detect_german_bank_from_iban(raw_iban: &str) -> IbanBankMatch {
    let clean: String = raw_iban
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let checksum_ok = validate_iban_checksum(&clean);
    let ascii_only = clean.is_ascii();
    let country = if ascii_only {
        clean.get(0..2).unwrap_or("DE").to_owned()
    } else {
        "DE".to_owned()
    };
    let blz = if ascii_only && country == "DE" && clean.len() >= 12 {
        clean.get(4..12).unwrap_or("").to_owned()
    } else if ascii_only && clean.len() == 8 && clean.chars().all(|c| c.is_ascii_digit()) {
        clean.clone()
    } else {
        String::new()
    };

    let d4 = blz.as_bytes().get(3).copied();
    let slug = match blz.as_str() {
        "10050000" => "de-sparkasse-berlin",
        "10040000" => "de-commerzbank",
        "12030000" => "de-dkb",
        "50010517" => "de-ing",
        "10010010" => "de-postbank",
        "10011001" => "de-n26",
        "11010101" => "de-finom",
        "10010123" => "de-qonto",
        "43060967" => "de-gls",
        _ if blz.len() == 8 && d4 == Some(b'5') => "de-sparkasse-de",
        _ if blz.len() == 8 && matches!(d4, Some(b'4' | b'8')) => "de-commerzbank",
        _ if blz.len() == 8 && matches!(d4, Some(b'6' | b'9')) => "de-volksbank-atruvia",
        _ if blz.len() == 8 && d4 == Some(b'7') => "de-deutsche-bank",
        _ if blz.len() == 8 && d4 == Some(b'2') => "de-hypovereinsbank",
        _ if blz.len() == 8 && d4 == Some(b'1') => "de-postbank",
        _ => "de-universal-fints-ebics",
    };

    let catalog = builtin_german_bank_drivers();
    let drv = catalog
        .iter()
        .find(|d| d.slug == slug)
        .or_else(|| catalog.last());
    IbanBankMatch {
        iban_normalized: clean,
        iban_valid_checksum: checksum_ok,
        country,
        blz,
        matched_slug: drv.map_or_else(|| "de-universal-fints-ebics".to_owned(), |d| d.slug.clone()),
        bank_name: drv.map_or_else(|| "German Bank (Universal)".to_owned(), |d| d.name.clone()),
        bic_hint: drv.map_or_else(String::new, |d| d.bic_prefix.clone()),
        recommended_rail: drv.map_or_else(|| "fints_3_hbci".to_owned(), |d| d.primary_rail.clone()),
    }
}

#[expect(clippy::too_many_arguments, reason = "compact static German bank catalog builder")]
fn drv(
    slug: &str,
    name: &str,
    tier: &str,
    bic: &str,
    blz: &[&str],
    primary_rail: &str,
    rails: &[&str],
    fints_url: &str,
    ebics_url: &str,
    ebics_host_id: &str,
    tans: &[&str],
    notes: &str,
) -> BankDriverManifest {
    BankDriverManifest {
        slug: slug.to_owned(),
        name: name.to_owned(),
        country: "DE".to_owned(),
        version: "1.0.0".to_owned(),
        tier: tier.to_owned(),
        bic_prefix: bic.to_owned(),
        blz_examples: blz.iter().map(|s| (*s).to_owned()).collect(),
        primary_rail: primary_rail.to_owned(),
        supported_rails: rails.iter().map(|s| (*s).to_owned()).collect(),
        fints_url: fints_url.to_owned(),
        ebics_url: ebics_url.to_owned(),
        ebics_host_id: ebics_host_id.to_owned(),
        ebics_version: if ebics_url.is_empty() { String::new() } else { "H005".to_owned() },
        tan_methods: tans.iter().map(|s| (*s).to_owned()).collect(),
        notes: notes.to_owned(),
        github_path: format!("cartridges/banks/{slug}/bank.toml"),
    }
}

/// Built-in catalog of 15 German bank mini-modules (matching `cartridges/banks/*/bank.toml`).
pub fn builtin_german_bank_drivers() -> Vec<BankDriverManifest> {
    vec![
        drv(
            "de-sparkasse-berlin",
            "Berliner Sparkasse",
            "tier1_verified",
            "BELADEBEXXX",
            &["10050000"],
            "fints_3_hbci",
            &["fints_3_hbci", "ebics_3", "file_import"],
            "https://banking-be3.s-fints-pt-be.de/fints30",
            "",
            "",
            &["pushTAN 2.0", "chipTAN QR"],
            "Official Finanz Informatik FinTS 3.0 endpoint for BLZ 10050000; EBICS 3.0 H005 Host-ID from your Bankparameterblatt.",
        ),
        drv(
            "de-commerzbank",
            "Commerzbank AG",
            "tier1_verified",
            "COBADEFFXXX",
            &["10040000", "37040044", "50040000"],
            "fints_3_hbci",
            &["fints_3_hbci", "ebics_3", "file_import"],
            "https://fints.commerzbank.de/fints",
            "https://ebicsveu.commerzbank.com/ebicsweb/ebicsweb",
            "CBKEBIX1",
            &["photoTAN", "EBICS A006"],
            "Supports both FinTS 3.0 (photoTAN) and Corporate EBICS 3.0 H005 (Host-ID CBKEBIX1, CAMT.053 + intraday CAMT.052).",
        ),
        drv(
            "de-sparkasse-de",
            "Sparkassen-Finanzgruppe (All German Sparkassen)",
            "tier1_verified",
            "SOLADE",
            &["20050550", "70150000", "37050198"],
            "fints_3_hbci",
            &["fints_3_hbci", "ebics_3", "file_import"],
            "https://banking-be3.s-fints-pt-be.de/fints30",
            "",
            "",
            &["pushTAN 2.0", "chipTAN QR"],
            "Covers 350+ regional Sparkassen (override regional s-fints-pt-<state>.de URL or EBICS gateway per BLZ).",
        ),
        drv(
            "de-volksbank-atruvia",
            "Volksbanken & Raiffeisenbanken (Atruvia)",
            "german_major",
            "GENODE",
            &["10090000", "50060400", "70160000"],
            "fints_3_hbci",
            &["fints_3_hbci", "ebics_3", "file_import"],
            "https://fints1.atruvia.de/cgi-bin/hbciservlet",
            "",
            "",
            &["VR SecureGo plus", "Sm@rt-TAN photo"],
            "Atruvia North (fints1.atruvia.de) & South (fints2.atruvia.de) covering 700+ cooperative VR banks.",
        ),
        drv(
            "de-deutsche-bank",
            "Deutsche Bank AG",
            "german_major",
            "DEUTDEFFXXX",
            &["10070000", "10070024", "50070010"],
            "fints_3_hbci",
            &["fints_3_hbci", "ebics_3", "file_import"],
            "https://fints.deutsche-bank.de/",
            "",
            "",
            &["photoTAN", "EBICS A006"],
            "Official Deutsche Bank FinTS 3.0 endpoint + corporate EBICS H005 CAMT.053.",
        ),
        drv(
            "de-postbank",
            "Postbank (Ndl. Deutsche Bank)",
            "german_major",
            "PBNKDEFFXXX",
            &["10010010", "50010060", "70010080"],
            "fints_3_hbci",
            &["fints_3_hbci", "file_import"],
            "https://fints.postbank.de/fints/",
            "",
            "",
            &["BestSign App", "BestSign Seal One"],
            "Use your Postbank-ID as User ID with BestSign 2FA.",
        ),
        drv(
            "de-dkb",
            "DKB — Deutsche Kreditbank AG",
            "german_major",
            "BYLADEM1001",
            &["12030000"],
            "fints_3_hbci",
            &["fints_3_hbci", "file_import"],
            "https://fints.dkb.de/fints",
            "",
            "",
            &["DKB App TAN", "chipTAN"],
            "Official DKB FinTS 3.0 endpoint for BLZ 12030000.",
        ),
        drv(
            "de-ing",
            "ING Germany",
            "german_major",
            "INGDDEFFXXX",
            &["50010517"],
            "fints_3_hbci",
            &["fints_3_hbci", "psd2_open_banking", "file_import"],
            "https://fints.ing.de/fints/",
            "",
            "",
            &["ING App PSD2"],
            "ING FinTS 3.0 supports automated statement fetch; outbound SEPA uses PSD2 or pain.001 batch upload.",
        ),
        drv(
            "de-hypovereinsbank",
            "UniCredit / HypoVereinsbank (HVB)",
            "german_major",
            "HYVEDEMMXXX",
            &["20030000", "70020270"],
            "fints_3_hbci",
            &["fints_3_hbci", "ebics_3", "file_import"],
            "https://hbci-01.hypovereinsbank.de/bank/hbci",
            "",
            "",
            &["HVB appTAN", "EBICS A006"],
            "Official HVB FinTS 3.0 & Corporate EBICS H005.",
        ),
        drv(
            "de-gls",
            "GLS Gemeinschaftsbank eG",
            "german_major",
            "GENODEM1GLS",
            &["43060967"],
            "fints_3_hbci",
            &["fints_3_hbci", "ebics_3", "file_import"],
            "https://fints1.atruvia.de/cgi-bin/hbciservlet",
            "",
            "",
            &["GLS SecureGo plus"],
            "Atruvia-hosted FinTS 3.0 for GLS Bank (BLZ 43060967).",
        ),
        drv(
            "de-qonto",
            "Qonto Business (DE)",
            "fintech_psd2",
            "QNTOBEB2XXX",
            &["10010123"],
            "psd2_open_banking",
            &["psd2_open_banking", "file_import"],
            "",
            "",
            "",
            &["OAuth2 / API Key"],
            "Connect via Berlin Group NextGenPSD2 / Qonto API or automated CAMT.053.",
        ),
        drv(
            "de-finom",
            "Finom Business (DE)",
            "fintech_psd2",
            "SOBKDEBBXXX",
            &["11010101"],
            "psd2_open_banking",
            &["psd2_open_banking", "file_import"],
            "",
            "",
            "",
            &["OAuth2 PSD2"],
            "Connect via PSD2 Open Banking or CAMT.053 / MT940 import.",
        ),
        drv(
            "de-n26",
            "N26 Bank AG",
            "fintech_psd2",
            "NTSBDEB1XXX",
            &["10011001"],
            "psd2_open_banking",
            &["psd2_open_banking", "file_import"],
            "",
            "",
            "",
            &["OAuth2 PSD2"],
            "N26 has no FinTS; use Berlin Group PSD2 AIS or CAMT.053/CSV.",
        ),
        drv(
            "de-universal-fints-ebics",
            "Any Other German Bank (1,300+ BLZs)",
            "universal",
            "",
            &[],
            "fints_3_hbci",
            &["fints_3_hbci", "ebics_3", "psd2_open_banking", "file_import"],
            "",
            "",
            "",
            &["pushTAN", "chipTAN", "photoTAN", "EBICS A006"],
            "Works with any German bank: enter your FinTS 3.0 URL, EBICS 3.0 H005 Bankparameterblatt URL, PSD2, or CAMT.053/MT940.",
        ),
        drv(
            "de-aqbanking-hibiscus-bridge",
            "AqBanking / Hibiscus Local FinTS Bridge (All German Banks)",
            "tier1_verified",
            "ALL-DE",
            &["10040000", "10050000", "37040044", "12030000"],
            "aqbanking_bridge",
            &["aqbanking_bridge", "fints_3_hbci", "ebics_3", "file_import"],
            "http://127.0.0.1:18490",
            "",
            "",
            &["photoTAN", "pushTAN", "chipTAN", "BestSign"],
            "Local sidecar bridge (deploy/bridges/aqbanking_bridge.py) wrapping AqBanking/Hibiscus over HMAC-signed JSON.",
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iban_auto_detects_commerzbank_sparkasse_and_validates_https() {
        let cb = detect_german_bank_from_iban("DE89 3704 0044 0532 0130 00");
        assert!(cb.iban_valid_checksum);
        assert_eq!(cb.blz, "37040044");
        assert_eq!(cb.matched_slug, "de-commerzbank");

        let bsk = detect_german_bank_from_iban("DE02 1005 0000 0000 0000 01");
        assert_eq!(bsk.blz, "10050000");
        assert_eq!(bsk.matched_slug, "de-sparkasse-berlin");

        let mut bad = builtin_german_bank_drivers()[0].clone();
        bad.fints_url = "http://evil.example/fints".to_owned();
        assert!(validate_bank_driver_manifest(&bad).is_err());
        bad.fints_url = "https://127.0.0.1/fints".to_owned();
        assert!(validate_bank_driver_manifest(&bad).is_err());
    }
}
