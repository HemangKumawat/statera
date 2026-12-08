//! Lean-4-mirrored Open Banking (`ISO 20022` / `SEPA GiroCode` / `pain.001` dual-control),
//! Cedar-compatible RBAC/ABAC policy engine (`Forbid` overrides `Permit`, default deny),
//! `WebAuthn` Passkey monotonic sign-count anti-replay, and a zero-dependency pure-Rust
//! ISO/IEC 18004 QR Code SVG encoder for scannable 0%-fee German SEPA `GiroCode` invoices.
//!
//! Mirrors `proof/BankingAndSecurity.lean` 1-to-1. `#![forbid(unsafe_code)]`.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::MinorUnits;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BankImportOutcome {
    Imported,
    DuplicateNoop,
    RejectedZero,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SepaBatchOutcome {
    Admitted,
    RejectedZero,
    RejectedLockedPeriod,
    RejectedNeedsDualControl,
    RejectedUnsignedPqc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyDecision {
    Allow,
    Deny,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Owner,
    Manager,
    WaiterPos,
    TaxAdvisor,
    AiAgent,
}

impl Role {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "owner" => Some(Self::Owner),
            "manager" => Some(Self::Manager),
            "waiter_pos" | "waiter" | "pos" => Some(Self::WaiterPos),
            "tax_advisor" | "steuerberater" | "auditor" => Some(Self::TaxAdvisor),
            "ai_agent" | "agent" => Some(Self::AiAgent),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Manager => "manager",
            Self::WaiterPos => "waiter_pos",
            Self::TaxAdvisor => "tax_advisor",
            Self::AiAgent => "ai_agent",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    ReadLedger,
    RingPos,
    BookTable,
    ExportPii,
    MutateLedger,
    ChangeLockDate,
    ApproveSepaBatch,
    RotateKeys,
}

impl Action {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "read_ledger" => Some(Self::ReadLedger),
            "ring_pos" => Some(Self::RingPos),
            "book_table" => Some(Self::BookTable),
            "export_pii" => Some(Self::ExportPii),
            "mutate_ledger" => Some(Self::MutateLedger),
            "change_lock_date" => Some(Self::ChangeLockDate),
            "approve_sepa_batch" => Some(Self::ApproveSepaBatch),
            "rotate_keys" => Some(Self::RotateKeys),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReadLedger => "read_ledger",
            Self::RingPos => "ring_pos",
            Self::BookTable => "book_table",
            Self::ExportPii => "export_pii",
            Self::MutateLedger => "mutate_ledger",
            Self::ChangeLockDate => "change_lock_date",
            Self::ApproveSepaBatch => "approve_sepa_batch",
            Self::RotateKeys => "rotate_keys",
        }
    }
}

/// Mirrors `Statera.BankingAndSecurity.importBankTx`.
pub const fn import_bank_tx(tx_hash_seen: bool, amount_abs_minor: MinorUnits) -> BankImportOutcome {
    if amount_abs_minor == 0 {
        BankImportOutcome::RejectedZero
    } else if tx_hash_seen {
        BankImportOutcome::DuplicateNoop
    } else {
        BankImportOutcome::Imported
    }
}

/// Mirrors `Statera.BankingAndSecurity.evaluateSepaBatch`.
pub const fn evaluate_sepa_batch(
    amount_minor: MinorUnits,
    threshold_minor: MinorUnits,
    period_locked: bool,
    passkey_cosigned: bool,
    pqc_signed: bool,
) -> SepaBatchOutcome {
    if amount_minor == 0 {
        SepaBatchOutcome::RejectedZero
    } else if period_locked {
        SepaBatchOutcome::RejectedLockedPeriod
    } else if amount_minor > threshold_minor && !passkey_cosigned {
        SepaBatchOutcome::RejectedNeedsDualControl
    } else if !pqc_signed {
        SepaBatchOutcome::RejectedUnsignedPqc
    } else {
        SepaBatchOutcome::Admitted
    }
}

/// Mirrors `Statera.BankingAndSecurity.validGiroCode`.
pub const fn valid_girocode(iban_len: usize, name_len: usize, amount_minor: MinorUnits) -> bool {
    iban_len >= 15 && name_len > 0 && amount_minor > 0
}

/// Mirrors `Statera.BankingAndSecurity.evalCedar` (default deny, Forbid overrides Permit).
pub const fn eval_cedar(has_permit: bool, has_forbid: bool) -> PolicyDecision {
    if has_forbid {
        PolicyDecision::Deny
    } else if has_permit {
        PolicyDecision::Allow
    } else {
        PolicyDecision::Deny
    }
}

/// Mirrors `Statera.BankingAndSecurity.requiresPasskey`.
pub const fn requires_passkey(act: Action) -> bool {
    matches!(
        act,
        Action::ApproveSepaBatch | Action::RotateKeys | Action::ChangeLockDate
    )
}

/// Mirrors `Statera.BankingAndSecurity.evalRolePolicy`.
pub const fn eval_role_policy(role: Role, act: Action, passkey_verified: bool) -> PolicyDecision {
    let has_forbid = (requires_passkey(act) && !passkey_verified)
        || (matches!(role, Role::WaiterPos)
            && matches!(
                act,
                Action::ExportPii
                    | Action::ChangeLockDate
                    | Action::ApproveSepaBatch
                    | Action::RotateKeys
                    | Action::MutateLedger
            ))
        || (matches!(role, Role::TaxAdvisor) && !matches!(act, Action::ReadLedger))
        || (matches!(role, Role::AiAgent)
            && matches!(
                act,
                Action::RotateKeys | Action::ChangeLockDate | Action::ApproveSepaBatch
            ));

    let has_permit = match (role, act) {
        (Role::Manager, Action::RotateKeys) => false,
        (Role::Owner | Role::Manager, _)
        | (Role::WaiterPos, Action::RingPos | Action::BookTable)
        | (Role::TaxAdvisor, Action::ReadLedger)
        | (Role::AiAgent, Action::ReadLedger | Action::BookTable) => true,
        _ => false,
    };

    eval_cedar(has_permit, has_forbid)
}

/// Mirrors `Statera.BankingAndSecurity.checkPasskeySignCount`.
pub const fn check_passkey_sign_count(stored_count: u64, new_count: u64) -> bool {
    new_count > stored_count
}

/// Render an EPC069-12 SEPA `GiroCode` (`BCD` Version 002) payload string for 0%-fee
/// instant German bank QR payments (Sparkasse, ING, DKB, Volksbank, Deutsche Bank, N26).
pub fn render_epc_girocode_payload(
    bic: &str,
    beneficiary_name: &str,
    iban: &str,
    amount_minor: MinorUnits,
    remittance: &str,
) -> Option<String> {
    let clean_iban: String = iban
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let clean_name: String = beneficiary_name
        .trim()
        .chars()
        .filter(|c| !matches!(c, '\r' | '\n'))
        .take(70)
        .collect();
    let clean_bic: String = bic
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .take(11)
        .collect();
    let clean_remit: String = remittance
        .trim()
        .chars()
        .filter(|c| !matches!(c, '\r' | '\n'))
        .take(140)
        .collect();

    if !valid_girocode(clean_iban.len(), clean_name.len(), amount_minor) {
        return None;
    }

    let eur = format!("EUR{}.{:02}", amount_minor / 100, amount_minor % 100);
    // EPC069-12 v002 UTF-8 (charset 1), SCT:
    // Line 1: BCD, 2: 002, 3: 1, 4: SCT, 5: BIC, 6: Name, 7: IBAN, 8: Amount, 9: Purpose, 10: Ref, 11: Remittance
    Some(format!(
        "BCD\n002\n1\nSCT\n{clean_bic}\n{clean_name}\n{clean_iban}\n{eur}\n\n\n{clean_remit}"
    ))
}

// ============================================================================
// Pure-Rust ISO/IEC 18004 QR Code (Byte mode, ECC Level M, Versions 1..=12)
// Zero unsafe code, zero external crate dependencies -> zero CVE attack surface.
// ============================================================================

struct QrVersionSpec {
    version: usize,
    total_cw: usize,
    ec_per_block: usize,
    g1_blocks: usize,
    g1_data: usize,
    g2_blocks: usize,
    g2_data: usize,
    byte_cap: usize,
    align: &'static [usize],
}

const QR_SPECS_M: [QrVersionSpec; 12] = [
    QrVersionSpec { version: 1, total_cw: 26, ec_per_block: 10, g1_blocks: 1, g1_data: 16, g2_blocks: 0, g2_data: 0, byte_cap: 14, align: &[] },
    QrVersionSpec { version: 2, total_cw: 44, ec_per_block: 16, g1_blocks: 1, g1_data: 28, g2_blocks: 0, g2_data: 0, byte_cap: 26, align: &[6, 18] },
    QrVersionSpec { version: 3, total_cw: 70, ec_per_block: 26, g1_blocks: 1, g1_data: 44, g2_blocks: 0, g2_data: 0, byte_cap: 42, align: &[6, 22] },
    QrVersionSpec { version: 4, total_cw: 100, ec_per_block: 18, g1_blocks: 2, g1_data: 32, g2_blocks: 0, g2_data: 0, byte_cap: 62, align: &[6, 26] },
    QrVersionSpec { version: 5, total_cw: 134, ec_per_block: 24, g1_blocks: 2, g1_data: 43, g2_blocks: 0, g2_data: 0, byte_cap: 84, align: &[6, 30] },
    QrVersionSpec { version: 6, total_cw: 172, ec_per_block: 16, g1_blocks: 4, g1_data: 27, g2_blocks: 0, g2_data: 0, byte_cap: 106, align: &[6, 34] },
    QrVersionSpec { version: 7, total_cw: 196, ec_per_block: 18, g1_blocks: 4, g1_data: 31, g2_blocks: 0, g2_data: 0, byte_cap: 122, align: &[6, 22, 38] },
    QrVersionSpec { version: 8, total_cw: 242, ec_per_block: 22, g1_blocks: 2, g1_data: 38, g2_blocks: 2, g2_data: 39, byte_cap: 152, align: &[6, 24, 42] },
    QrVersionSpec { version: 9, total_cw: 292, ec_per_block: 22, g1_blocks: 3, g1_data: 36, g2_blocks: 2, g2_data: 37, byte_cap: 180, align: &[6, 26, 46] },
    QrVersionSpec { version: 10, total_cw: 346, ec_per_block: 26, g1_blocks: 4, g1_data: 43, g2_blocks: 1, g2_data: 44, byte_cap: 213, align: &[6, 28, 50] },
    QrVersionSpec { version: 11, total_cw: 404, ec_per_block: 30, g1_blocks: 1, g1_data: 50, g2_blocks: 4, g2_data: 51, byte_cap: 251, align: &[6, 30, 54] },
    QrVersionSpec { version: 12, total_cw: 466, ec_per_block: 22, g1_blocks: 6, g1_data: 36, g2_blocks: 2, g2_data: 37, byte_cap: 287, align: &[6, 32, 58] },
];

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut acc: u8 = 0;
    for _ in 0..8 {
        if (b & 1) != 0 {
            acc ^= a;
        }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi {
            a ^= 0x1d; // x^8 + x^4 + x^3 + x^2 + 1 (0x11d)
        }
        b >>= 1;
    }
    acc
}

fn rs_generator(degree: usize) -> Vec<u8> {
    let mut poly = vec![0u8; degree];
    if degree == 0 {
        return poly;
    }
    poly[degree - 1] = 1;
    let mut root: u8 = 1;
    for _ in 0..degree {
        for j in 0..degree {
            let scaled = gf_mul(poly[j], root);
            poly[j] = if j + 1 < degree {
                scaled ^ poly[j + 1]
            } else {
                scaled
            };
        }
        root = gf_mul(root, 0x02);
    }
    poly
}

fn rs_remainder(data: &[u8], poly: &[u8]) -> Vec<u8> {
    let mut rem = vec![0u8; poly.len()];
    for &b in data {
        let factor = b ^ rem[0];
        rem.rotate_left(1);
        if let Some(last) = rem.last_mut() {
            *last = 0;
        }
        for (r, &g) in rem.iter_mut().zip(poly.iter()) {
            *r ^= gf_mul(g, factor);
        }
    }
    rem
}

fn push_bits(bits: &mut Vec<bool>, val: u32, width: u32) {
    for shift in (0..width).rev() {
        bits.push(((val >> shift) & 1) != 0);
    }
}

fn encode_qr_codewords(payload: &[u8], spec: &QrVersionSpec) -> Vec<u8> {
    let total_data_cw = spec.g1_blocks * spec.g1_data + spec.g2_blocks * spec.g2_data;
    let mut bits = Vec::with_capacity(total_data_cw * 8);
    // Byte mode indicator = 0100
    push_bits(&mut bits, 0b0100, 4);
    let count_bits = if spec.version <= 9 { 8 } else { 16 };
    let payload_len = u32::try_from(payload.len()).unwrap_or(0);
    push_bits(&mut bits, payload_len, count_bits);
    for &b in payload {
        push_bits(&mut bits, u32::from(b), 8);
    }
    let cap_bits = total_data_cw * 8;
    let term = (cap_bits.saturating_sub(bits.len())).min(4);
    bits.extend(std::iter::repeat_n(false, term));
    while bits.len() % 8 != 0 {
        bits.push(false);
    }
    let mut data_cw = Vec::with_capacity(total_data_cw);
    for chunk in bits.chunks(8) {
        let mut byte = 0u8;
        for &bit in chunk {
            byte = (byte << 1) | u8::from(bit);
        }
        data_cw.push(byte);
    }
    let pad_bytes = [0xec_u8, 0x11_u8];
    let mut pad_idx = 0usize;
    while data_cw.len() < total_data_cw {
        data_cw.push(pad_bytes[pad_idx % 2]);
        pad_idx += 1;
    }

    // Split into RS blocks & interleave
    let poly = rs_generator(spec.ec_per_block);
    let mut data_blocks: Vec<Vec<u8>> = Vec::with_capacity(spec.g1_blocks + spec.g2_blocks);
    let mut ec_blocks: Vec<Vec<u8>> = Vec::with_capacity(spec.g1_blocks + spec.g2_blocks);
    let mut offset = 0usize;
    for _ in 0..spec.g1_blocks {
        let slice = &data_cw[offset..offset + spec.g1_data];
        offset += spec.g1_data;
        ec_blocks.push(rs_remainder(slice, &poly));
        data_blocks.push(slice.to_vec());
    }
    for _ in 0..spec.g2_blocks {
        let slice = &data_cw[offset..offset + spec.g2_data];
        offset += spec.g2_data;
        ec_blocks.push(rs_remainder(slice, &poly));
        data_blocks.push(slice.to_vec());
    }

    let mut out = Vec::with_capacity(spec.total_cw);
    let max_data_len = spec.g1_data.max(spec.g2_data);
    for i in 0..max_data_len {
        for blk in &data_blocks {
            if let Some(&b) = blk.get(i) {
                out.push(b);
            }
        }
    }
    for i in 0..spec.ec_per_block {
        for blk in &ec_blocks {
            if let Some(&b) = blk.get(i) {
                out.push(b);
            }
        }
    }
    out
}

fn bch_format_bits(ec_level_bits: u32, mask: u32) -> u32 {
    let data = (ec_level_bits << 3) | (mask & 0b111);
    let mut rem = data;
    for _ in 0..10 {
        rem = (rem << 1) ^ ((rem >> 9) * 0x537);
    }
    ((data << 10) | rem) ^ 0x5412
}

fn bch_version_bits(version: usize) -> u32 {
    let v = u32::try_from(version).unwrap_or(0);
    let mut rem = v;
    for _ in 0..12 {
        rem = (rem << 1) ^ ((rem >> 11) * 0x1f25);
    }
    (v << 12) | rem
}

fn mask_condition(mask: usize, r: usize, c: usize) -> bool {
    match mask {
        0 => (r + c).is_multiple_of(2),
        1 => r.is_multiple_of(2),
        2 => c.is_multiple_of(3),
        3 => (r + c).is_multiple_of(3),
        4 => ((r / 2) + (c / 3)).is_multiple_of(2),
        5 => ((r * c) % 2) + ((r * c) % 3) == 0,
        6 => (((r * c) % 2) + ((r * c) % 3)).is_multiple_of(2),
        _ => (((r + c) % 2) + ((r * c) % 3)).is_multiple_of(2),
    }
}

fn place_finder(modules: &mut [Vec<bool>], is_fn: &mut [Vec<bool>], top: isize, left: isize) {
    let n = isize::try_from(modules.len()).unwrap_or(0);
    for dr in -1isize..=7 {
        for dc in -1isize..=7 {
            let r = top + dr;
            let c = left + dc;
            if r < 0 || c < 0 || r >= n || c >= n {
                continue;
            }
            let ru = usize::try_from(r).unwrap_or(0);
            let cu = usize::try_from(c).unwrap_or(0);
            let dark = (0..=6).contains(&dr)
                && (0..=6).contains(&dc)
                && (dr == 0 || dr == 6 || dc == 0 || dc == 6 || ((2..=4).contains(&dr) && (2..=4).contains(&dc)));
            modules[ru][cu] = dark;
            is_fn[ru][cu] = true;
        }
    }
}

fn place_alignment(modules: &mut [Vec<bool>], is_fn: &mut [Vec<bool>], cr: usize, cc: usize) {
    for dr in 0..5usize {
        for dc in 0..5usize {
            let r = cr + dr - 2;
            let c = cc + dc - 2;
            let dark = dr == 0 || dr == 4 || dc == 0 || dc == 4 || (dr == 2 && dc == 2);
            modules[r][c] = dark;
            is_fn[r][c] = true;
        }
    }
}

fn write_format_bits(modules: &mut [Vec<bool>], is_fn: &mut [Vec<bool>], mask: usize) {
    let n = modules.len();
    // Level M format indicator bits = 00
    let bits = bch_format_bits(0b00, u32::try_from(mask).unwrap_or(0));
    let bit_at = |i: u32| ((bits >> i) & 1) != 0;

    // Top-left around finder
    for i in 0..=5usize {
        let b = bit_at(u32::try_from(i).unwrap_or(0));
        modules[i][8] = b;
        is_fn[i][8] = true;
    }
    modules[7][8] = bit_at(6);
    is_fn[7][8] = true;
    modules[8][8] = bit_at(7);
    is_fn[8][8] = true;
    modules[8][7] = bit_at(8);
    is_fn[8][7] = true;
    for i in 9..15usize {
        let b = bit_at(u32::try_from(i).unwrap_or(0));
        modules[8][14 - i] = b;
        is_fn[8][14 - i] = true;
    }

    // Top-right & bottom-left copies
    for i in 0..8usize {
        let b = bit_at(u32::try_from(i).unwrap_or(0));
        modules[8][n - 1 - i] = b;
        is_fn[8][n - 1 - i] = true;
    }
    for i in 8..15usize {
        let b = bit_at(u32::try_from(i).unwrap_or(0));
        modules[n - 15 + i][8] = b;
        is_fn[n - 15 + i][8] = true;
    }
    // Dark module always at (4*v + 9, 8) == (n - 8, 8)
    modules[n - 8][8] = true;
    is_fn[n - 8][8] = true;
}

fn qr_penalty(modules: &[Vec<bool>]) -> usize {
    let n = modules.len();
    let mut pen = 0usize;
    for row in modules {
        let mut run = 1usize;
        for c in 1..n {
            if row[c] == row[c - 1] {
                run += 1;
                if run == 5 {
                    pen += 3;
                } else if run > 5 {
                    pen += 1;
                }
            } else {
                run = 1;
            }
        }
    }
    for c in 0..n {
        let mut run = 1usize;
        for pair in modules.windows(2) {
            if pair[1][c] == pair[0][c] {
                run += 1;
                if run == 5 {
                    pen += 3;
                } else if run > 5 {
                    pen += 1;
                }
            } else {
                run = 1;
            }
        }
    }
    for r in 0..n - 1 {
        for c in 0..n - 1 {
            let v = modules[r][c];
            if modules[r][c + 1] == v && modules[r + 1][c] == v && modules[r + 1][c + 1] == v {
                pen += 3;
            }
        }
    }
    pen
}

/// Encode UTF-8 text (up to 287 bytes) into an ISO/IEC 18004 Level-M QR boolean matrix.
pub fn encode_qr_matrix(text: &str) -> Option<Vec<Vec<bool>>> {
    let payload = text.as_bytes();
    let spec = QR_SPECS_M.iter().find(|s| payload.len() <= s.byte_cap)?;
    let n = spec.version * 4 + 17;
    let mut base = vec![vec![false; n]; n];
    let mut is_fn = vec![vec![false; n]; n];

    // Timing patterns
    for i in 0..n {
        let dark = i % 2 == 0;
        base[6][i] = dark;
        is_fn[6][i] = true;
        base[i][6] = dark;
        is_fn[i][6] = true;
    }

    // Finders + separators
    let far = isize::try_from(n - 7).unwrap_or(0);
    place_finder(&mut base, &mut is_fn, 0, 0);
    place_finder(&mut base, &mut is_fn, 0, far);
    place_finder(&mut base, &mut is_fn, far, 0);

    // Alignment patterns
    for &r in spec.align {
        for &c in spec.align {
            if !is_fn[r][c] {
                place_alignment(&mut base, &mut is_fn, r, c);
            }
        }
    }

    // Reserve format area (written with final mask below)
    write_format_bits(&mut base, &mut is_fn, 0);

    // Version info for v >= 7
    if spec.version >= 7 {
        let vbits = bch_version_bits(spec.version);
        for i in 0..18usize {
            let b = ((vbits >> u32::try_from(i).unwrap_or(0)) & 1) != 0;
            let a = n - 11 + (i % 3);
            let k = i / 3;
            base[k][a] = b;
            is_fn[k][a] = true;
            base[a][k] = b;
            is_fn[a][k] = true;
        }
    }

    // Data placement in standard 2-column upward/downward zigzag
    let codewords = encode_qr_codewords(payload, spec);
    let mut bit_idx = 0usize;
    let total_bits = codewords.len() * 8;
    let mut upward = true;
    let mut col = n;
    while col >= 2 {
        let right = if col - 1 == 6 {
            col -= 1;
            col - 1
        } else {
            col - 1
        };
        for step in 0..n {
            let r = if upward { n - 1 - step } else { step };
            for offset in 0..2usize {
                let c = right - offset;
                if !is_fn[r][c] {
                    let dark = if bit_idx < total_bits {
                        let byte = codewords[bit_idx / 8];
                        let shift = 7 - (bit_idx % 8);
                        ((byte >> shift) & 1) != 0
                    } else {
                        false
                    };
                    base[r][c] = dark;
                    bit_idx += 1;
                }
            }
        }
        upward = !upward;
        col = col.saturating_sub(2);
    }

    // Pick lowest-penalty mask out of 0..8
    let mut best_mask = 0usize;
    let mut best_pen = usize::MAX;
    let mut best_mat = base.clone();
    for mask in 0..8usize {
        let mut candidate = base.clone();
        for r in 0..n {
            for c in 0..n {
                if !is_fn[r][c] && mask_condition(mask, r, c) {
                    candidate[r][c] = !candidate[r][c];
                }
            }
        }
        let mut dummy_fn = is_fn.clone();
        write_format_bits(&mut candidate, &mut dummy_fn, mask);
        let pen = qr_penalty(&candidate);
        if pen < best_pen {
            best_pen = pen;
            best_mask = mask;
            best_mat = candidate;
        }
    }
    let _ = best_mask;
    Some(best_mat)
}

/// Render a crisp, high-contrast SVG QR code (`4`-module quiet zone, Stark Varg sharp pixels).
pub fn render_qr_svg(text: &str, size_px: u32) -> Option<String> {
    let mat = encode_qr_matrix(text)?;
    let n = mat.len();
    let quiet = 4usize;
    let vb = n + quiet * 2;
    let mut path = String::with_capacity(n * n * 4);
    for (r, row) in mat.iter().enumerate() {
        for (c, &dark) in row.iter().enumerate() {
            if dark {
                let _ = write!(path, "M{},{}h1v1h-1z", c + quiet, r + quiet);
            }
        }
    }
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {vb} {vb}\" width=\"{size_px}\" height=\"{size_px}\" shape-rendering=\"crispEdges\" role=\"img\" aria-label=\"SEPA GiroCode QR\"><rect width=\"100%\" height=\"100%\" fill=\"#FFFFFF\"/><path d=\"{path}\" fill=\"#09090B\"/></svg>"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cedar_policy_and_passkey_invariants() {
        assert_eq!(eval_cedar(false, false), PolicyDecision::Deny);
        assert_eq!(eval_cedar(true, true), PolicyDecision::Deny);
        assert_eq!(
            eval_role_policy(Role::WaiterPos, Action::ExportPii, true),
            PolicyDecision::Deny
        );
        assert_eq!(
            eval_role_policy(Role::WaiterPos, Action::RingPos, false),
            PolicyDecision::Allow
        );
        assert_eq!(
            eval_role_policy(Role::TaxAdvisor, Action::ReadLedger, false),
            PolicyDecision::Allow
        );
        assert_eq!(
            eval_role_policy(Role::TaxAdvisor, Action::MutateLedger, true),
            PolicyDecision::Deny
        );
        assert_eq!(
            eval_role_policy(Role::Owner, Action::ApproveSepaBatch, false),
            PolicyDecision::Deny
        );
        assert_eq!(
            eval_role_policy(Role::Owner, Action::ApproveSepaBatch, true),
            PolicyDecision::Allow
        );
        assert!(check_passkey_sign_count(5, 6));
        assert!(!check_passkey_sign_count(5, 5));
        assert!(!check_passkey_sign_count(5, 4));
    }

    #[test]
    fn sepa_batch_and_girocode_svg_work() {
        assert_eq!(
            evaluate_sepa_batch(500_000, 100_000, false, false, true),
            SepaBatchOutcome::RejectedNeedsDualControl
        );
        assert_eq!(
            evaluate_sepa_batch(500_000, 100_000, false, true, true),
            SepaBatchOutcome::Admitted
        );
        let payload = render_epc_girocode_payload(
            "BELADEBEXXX",
            "Alpine Gastro Group GmbH",
            "DE89 3704 0044 0532 0130 00",
            148_500,
            "RE-2026-0099 Bankett Seeblick Pavillon",
        )
        .expect("valid girocode");
        assert!(payload.starts_with("BCD\n002\n1\nSCT\nBELADEBEXXX\n"));
        assert!(payload.contains("EUR1485.00"));
        let svg = render_qr_svg(&payload, 220).expect("qr svg");
        assert!(svg.starts_with("<svg "));
        assert!(svg.contains("SEPA GiroCode QR"));
    }
}
