//! Unified RBAC + Row-Level Tenant Isolation & `IWinter` PQC Policy mirroring `proof/SecurityPqc.lean`.

use serde::{Deserialize, Serialize};

use crate::CompanyId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Create,
    Read,
    Update,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Principal {
    pub user_id: u64,
    pub active: bool,
    pub roles: Vec<String>,
    pub allowed_companies: Vec<CompanyId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordTarget {
    pub model: String,
    pub company_id: CompanyId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessRule {
    pub model: String,
    pub role: String,
    pub allowed_ops: Vec<Op>,
}

pub fn rule_grants(r: &AccessRule, p: &Principal, t: &RecordTarget, op: Op) -> bool {
    r.model == t.model
        && p.roles.iter().any(|role| role == &r.role)
        && r.allowed_ops.contains(&op)
}

/// Mirrors `Statera.SecurityPqc.authorize` 1-to-1.
pub fn authorize(rules: &[AccessRule], p: &Principal, t: &RecordTarget, op: Op) -> bool {
    p.active
        && p.allowed_companies.contains(&t.company_id)
        && rules.iter().any(|r| rule_grants(r, p, t, op))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TlsKem {
    X25519Only,
    P256Only,
    X25519MlKem768,
    X25519MlKem1024,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SigAlg {
    Ed25519Only,
    Rsa2048,
    MlDsa65,
    HybridEd25519MlDsa65,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupCipher {
    Plaintext,
    AgeX25519Only,
    Age1Pq1MlKem768,
    NativeMlKem1024X25519,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CryptoProfile {
    pub tls_kem: TlsKem,
    pub audit_sig: SigAlg,
    pub backup_cipher: BackupCipher,
    pub zero_cve_gate_pass: bool,
}

pub fn tls_is_post_quantum(k: TlsKem) -> bool {
    matches!(k, TlsKem::X25519MlKem768 | TlsKem::X25519MlKem1024)
}

pub fn sig_is_post_quantum(s: SigAlg) -> bool {
    matches!(s, SigAlg::MlDsa65 | SigAlg::HybridEd25519MlDsa65)
}

pub fn backup_is_post_quantum(b: BackupCipher) -> bool {
    matches!(
        b,
        BackupCipher::Age1Pq1MlKem768 | BackupCipher::NativeMlKem1024X25519
    )
}

/// HGB § 290 / § 311 consolidation classification for multi-entity corporate groups.
///
/// Only controlled subsidiaries (`ownership_bps > 5000` or binding control agreement) enter
/// full consolidation (`Vollkonsolidierung`). Minority/associate stakes (e.g. 29% per § 311 HGB)
/// and standalone personal portfolios are strictly excluded from controlled group rollups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConsolidationMode {
    ControlledFull,
    EquityExcluded,
    StandalonePersonal,
}

impl ConsolidationMode {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "equity_excluded" | "associate" | "minority" => Self::EquityExcluded,
            "standalone_personal" | "personal" | "sole_trader" => Self::StandalonePersonal,
            _ => Self::ControlledFull,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ControlledFull => "controlled_full",
            Self::EquityExcluded => "equity_excluded",
            Self::StandalonePersonal => "standalone_personal",
        }
    }

    /// Returns `true` iff this entity is legally admissible into HGB § 290 `Vollkonsolidierung`.
    pub const fn included_in_full_consolidation(self, ownership_bps: u32) -> bool {
        matches!(self, Self::ControlledFull) && ownership_bps > 5000
    }
}

/// Mirrors `Statera.SecurityPqc.admitCryptoProfile` 1-to-1.
pub fn admit_crypto_profile(c: CryptoProfile) -> bool {
    tls_is_post_quantum(c.tls_kem)
        && sig_is_post_quantum(c.audit_sig)
        && backup_is_post_quantum(c.backup_cipher)
        && c.zero_cve_gate_pass
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tenant_isolation_and_pqc_gate() {
        let rules = vec![AccessRule {
            model: "ledger.move".to_owned(),
            role: "accountant".to_owned(),
            allowed_ops: vec![Op::Read, Op::Create],
        }];
        let p = Principal {
            user_id: 1,
            active: true,
            roles: vec!["accountant".to_owned()],
            allowed_companies: vec![1],
        };
        assert!(authorize(
            &rules,
            &p,
            &RecordTarget {
                model: "ledger.move".to_owned(),
                company_id: 1
            },
            Op::Create
        ));
        assert!(!authorize(
            &rules,
            &p,
            &RecordTarget {
                model: "ledger.move".to_owned(),
                company_id: 2
            },
            Op::Read
        ));

        let good = CryptoProfile {
            tls_kem: TlsKem::X25519MlKem768,
            audit_sig: SigAlg::MlDsa65,
            backup_cipher: BackupCipher::Age1Pq1MlKem768,
            zero_cve_gate_pass: true,
        };
        assert!(admit_crypto_profile(good));
        let bad = CryptoProfile {
            tls_kem: TlsKem::X25519Only,
            ..good
        };
        assert!(!admit_crypto_profile(bad));
    }
}
