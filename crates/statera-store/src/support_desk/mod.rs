//! Ring-1 `SupportDesk` SQLite persistence: widget configuration, custom domain DNS TXT
//! verification, deflection & `$0/resolution` analytics, FTS5 + embedding KB, 6-digit OTP
//! gated booking/order actions, AI-to-human Unified Inbox escalation, and Tickets Portal.

pub mod kb;
pub mod otp_actions;
pub mod sessions;
pub mod tickets;
pub mod types;

pub use otp_actions::{OtpChallengeResult, OtpVerifyOutcome, VisitorOrderSummary};
pub use types::{
    SupportDeflectionMetrics, SupportKbDocRow, SupportMessageRow, SupportSessionRow,
    SupportTicketReplyRow, SupportTicketRow, SupportUnansweredRow, SupportWidgetConfig,
    UpdateWidgetConfigInput,
};

use chrono::Utc;
use rusqlite::{OptionalExtension as _, params};
use statera_core::CompanyId;
use statera_core::support_desk::{
    PortalDomainBinding, deflection_rate_bps, estimated_resolution_savings_cents,
    normalize_host_header, resolve_host_locked_tenant,
};
use statera_pqc::random_token_hex;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

fn sanitize_slug(raw: &str, company_id: CompanyId) -> String {
    let mut s: String = raw
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    while s.contains("--") {
        s = s.replace("--", "-");
    }
    let trimmed = s.trim_matches('-');
    if trimmed.is_empty() {
        format!("company-{company_id}")
    } else {
        format!("{}-{company_id}", trimmed.chars().take(28).collect::<String>())
    }
}

fn company_name_for(db: &StateraDb, company_id: CompanyId) -> String {
    db.conn
        .query_row(
            "SELECT name FROM companies WHERE id = ?1",
            params![to_i64(company_id).unwrap_or(1)],
            |r| r.get::<_, String>(0),
        )
        .unwrap_or_else(|_| format!("Workspace #{company_id}"))
}

impl StateraDb {
    /// Ensure a `SupportWidgetConfig` row exists for `company_id` (lazy auto-provision with CSPRNG public key).
    pub fn ensure_support_widget_config(
        &self,
        company_id: CompanyId,
    ) -> Result<SupportWidgetConfig, StoreError> {
        if let Some(cfg) = self.get_support_widget_config(company_id)? {
            return Ok(cfg);
        }
        let cname = company_name_for(self, company_id);
        let pub_key = format!("pk_st_{}", random_token_hex(12)?);
        let challenge = format!("statera-verify={}", random_token_hex(12)?);
        let slug = sanitize_slug(&cname, company_id);
        let title = format!("{cname} Support");
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT OR IGNORE INTO support_widget_configs
             (company_id, public_key, brand_title, support_portal_slug, dns_challenge_token, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![to_i64(company_id)?, pub_key, title, slug, challenge, now],
        )?;
        self.get_support_widget_config(company_id)?
            .ok_or_else(|| StoreError::NotFound(format!("support config for company {company_id}")))
    }

    pub fn get_support_widget_config(
        &self,
        company_id: CompanyId,
    ) -> Result<Option<SupportWidgetConfig>, StoreError> {
        let cname = company_name_for(self, company_id);
        self.conn
            .query_row(
                "SELECT company_id, public_key, brand_title, welcome_message, accent_color, theme_mode,
                        position, logo_url, include_paths_json, exclude_paths_json, ai_auto_reply,
                        booking_actions_enabled, support_portal_slug, custom_domain, dns_challenge_token,
                        dns_verified, portal_enabled, updated_at
                 FROM support_widget_configs WHERE company_id = ?1",
                params![to_i64(company_id)?],
                |r| map_widget_config(r, cname),
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn find_support_widget_by_public_key(
        &self,
        public_key: &str,
    ) -> Result<Option<SupportWidgetConfig>, StoreError> {
        let cid_opt: Option<i64> = self
            .conn
            .query_row(
                "SELECT company_id FROM support_widget_configs WHERE public_key = ?1",
                params![public_key.trim()],
                |r| r.get(0),
            )
            .optional()?;
        match cid_opt {
            Some(cid) => self.get_support_widget_config(to_u64(cid)?),
            None => Ok(None),
        }
    }

    pub fn find_support_widget_by_slug(
        &self,
        slug: &str,
    ) -> Result<Option<SupportWidgetConfig>, StoreError> {
        let cid_opt: Option<i64> = self
            .conn
            .query_row(
                "SELECT company_id FROM support_widget_configs WHERE support_portal_slug = ?1",
                params![slug.trim().to_ascii_lowercase()],
                |r| r.get(0),
            )
            .optional()?;
        match cid_opt {
            Some(cid) => self.get_support_widget_config(to_u64(cid)?),
            None => Ok(None),
        }
    }

    /// Resolve tenant strictly from HTTP `Host` header against verified custom domains.
    pub fn resolve_support_portal_by_host(
        &self,
        host_header: &str,
    ) -> Result<Option<SupportWidgetConfig>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT company_id, custom_domain, dns_verified, portal_enabled
             FROM support_widget_configs WHERE custom_domain != ''",
        )?;
        let bindings: Vec<PortalDomainBinding> = stmt
            .query_map([], |r| {
                Ok(PortalDomainBinding {
                    company_id: to_u64(r.get::<_, i64>(0)?).unwrap_or(0),
                    domain: r.get(1)?,
                    dns_verified: r.get::<_, i64>(2)? != 0,
                    active: r.get::<_, i64>(3)? != 0,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        match resolve_host_locked_tenant(&bindings, host_header) {
            Some(cid) => self.get_support_widget_config(cid),
            None => Ok(None),
        }
    }

    /// True if `host_header` matches a DNS-verified custom domain (even when portal is disabled),
    /// preventing verified tenant custom domains from falling back to Company 1 while preventing
    /// unverified squatters from DoS-ing another tenant's domain.
    pub fn has_custom_support_domain(&self, host_header: &str) -> Result<bool, StoreError> {
        let norm = normalize_host_header(host_header);
        if norm.is_empty() {
            return Ok(false);
        }
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM support_widget_configs WHERE LOWER(TRIM(custom_domain)) = ?1 AND dns_verified = 1",
            params![norm],
            |r| r.get(0),
        )?;
        Ok(count > 0)
    }

    pub fn update_support_widget_config(
        &self,
        company_id: CompanyId,
        inp: &UpdateWidgetConfigInput,
    ) -> Result<SupportWidgetConfig, StoreError> {
        let existing = self.ensure_support_widget_config(company_id)?;
        let domain_norm = normalize_host_header(&inp.custom_domain);
        if !domain_norm.is_empty() {
            if !statera_core::support_desk::is_valid_custom_support_domain(&domain_norm) {
                return Err(StoreError::Integrity(format!(
                    "invalid custom_domain '{domain_norm}' (must be a valid public DNS hostname)"
                )));
            }
            if let Ok(pub_url) = std::env::var("STATERA_PUBLIC_URL") {
                let pub_host = pub_url
                    .trim()
                    .trim_start_matches("https://")
                    .trim_start_matches("http://")
                    .split('/')
                    .next()
                    .map(normalize_host_header)
                    .unwrap_or_default();
                if !pub_host.is_empty() && domain_norm.eq_ignore_ascii_case(&pub_host) {
                    return Err(StoreError::Conflict(
                        "custom_domain cannot collide with the primary instance hostname".to_owned(),
                    ));
                }
            }
            let taken_by_other: i64 = self.conn.query_row(
                "SELECT COUNT(*) FROM support_widget_configs WHERE company_id != ?1 AND LOWER(TRIM(custom_domain)) = ?2 AND dns_verified = 1",
                params![to_i64(company_id)?, domain_norm],
                |r| r.get(0),
            )?;
            if taken_by_other > 0 {
                return Err(StoreError::Conflict(format!(
                    "custom_domain '{domain_norm}' is already verified by another tenant"
                )));
            }
        }
        let domain_changed = !domain_norm.eq_ignore_ascii_case(&existing.custom_domain);
        let next_verified = if domain_changed || domain_norm.is_empty() {
            0_i64
        } else {
            i64::from(existing.dns_verified)
        };
        let next_token = if domain_changed && !domain_norm.is_empty() {
            format!("statera-verify={}", random_token_hex(12)?)
        } else {
            existing.dns_challenge_token
        };
        let accent = if inp.accent_color.trim().starts_with('#') && inp.accent_color.trim().len() <= 9 {
            inp.accent_color.trim()
        } else {
            "#0f766e"
        };
        let theme = match inp.theme_mode.trim() {
            "obsidian" | "dark" => "obsidian",
            "auto" => "auto",
            _ => "chalk",
        };
        let pos = if inp.position.trim() == "bottom-left" {
            "bottom-left"
        } else {
            "bottom-right"
        };
        let inc_json = serde_json::to_string(&inp.include_paths)?;
        let exc_json = serde_json::to_string(&inp.exclude_paths)?;
        self.conn.execute(
            "UPDATE support_widget_configs
             SET brand_title = ?1, welcome_message = ?2, accent_color = ?3, theme_mode = ?4,
                 position = ?5, logo_url = ?6, include_paths_json = ?7, exclude_paths_json = ?8,
                 ai_auto_reply = ?9, booking_actions_enabled = ?10, custom_domain = ?11,
                 dns_challenge_token = ?12, dns_verified = ?13, portal_enabled = ?14, updated_at = ?15
             WHERE company_id = ?16",
            params![
                inp.brand_title.trim(),
                inp.welcome_message.trim(),
                accent,
                theme,
                pos,
                inp.logo_url.trim(),
                inc_json,
                exc_json,
                i64::from(inp.ai_auto_reply),
                i64::from(inp.booking_actions_enabled),
                domain_norm,
                next_token,
                next_verified,
                i64::from(inp.portal_enabled),
                Utc::now().to_rfc3339(),
                to_i64(company_id)?,
            ],
        )?;
        self.ensure_support_widget_config(company_id)
    }

    pub fn set_support_domain_verified(
        &mut self,
        company_id: CompanyId,
        expected_domain: &str,
        expected_token: &str,
        verified: bool,
    ) -> Result<SupportWidgetConfig, StoreError> {
        let exp_dom = normalize_host_header(expected_domain);
        let exp_tok = expected_token.trim().to_owned();
        self.run_atomic_tx("set_support_domain_verified", |db| {
            let cfg = db.ensure_support_widget_config(company_id)?;
            if normalize_host_header(&cfg.custom_domain) != exp_dom || cfg.dns_challenge_token.trim() != exp_tok {
                return Err(StoreError::Conflict(
                    "custom_domain or dns_challenge_token changed during verification; re-run DNS verification".to_owned(),
                ));
            }
            if verified && !exp_dom.is_empty() {
                let taken: i64 = db.conn.query_row(
                    "SELECT COUNT(*) FROM support_widget_configs WHERE company_id != ?1 AND LOWER(TRIM(custom_domain)) = ?2 AND dns_verified = 1",
                    params![to_i64(company_id)?, exp_dom],
                    |r| r.get(0),
                )?;
                if taken > 0 {
                    return Err(StoreError::Conflict(format!(
                        "custom_domain '{exp_dom}' is already verified by another tenant"
                    )));
                }
                // Clear any other tenant's unverified claim on this domain once DNS TXT ownership is proven.
                db.conn.execute(
                    "UPDATE support_widget_configs SET custom_domain = '' WHERE company_id != ?1 AND LOWER(TRIM(custom_domain)) = ?2 AND dns_verified = 0",
                    params![to_i64(company_id)?, exp_dom],
                )?;
            }
            let changed = db.conn.execute(
                "UPDATE support_widget_configs SET dns_verified = ?1, updated_at = ?2
                 WHERE company_id = ?3 AND LOWER(TRIM(custom_domain)) = ?4 AND dns_challenge_token = ?5",
                params![i64::from(verified), Utc::now().to_rfc3339(), to_i64(company_id)?, exp_dom, exp_tok],
            )?;
            if changed == 0 {
                return Err(StoreError::Conflict(
                    "custom_domain or dns_challenge_token changed concurrently during verification".to_owned(),
                ));
            }
            db.ensure_support_widget_config(company_id)
        })
    }

    /// Compute live deflection rate (`bps`) and `€0/resolution` self-hosted savings.
    pub fn support_deflection_metrics(
        &self,
        company_id: CompanyId,
    ) -> Result<SupportDeflectionMetrics, StoreError> {
        let cid = to_i64(company_id)?;
        let count_q = |sql: &str| -> Result<u64, StoreError> {
            let n: i64 = self.conn.query_row(sql, params![cid], |r| r.get(0))?;
            to_u64(n)
        };
        let total_sessions = count_q("SELECT COUNT(*) FROM support_sessions WHERE company_id = ?1")?;
        let ai_resolved_sessions =
            count_q("SELECT COUNT(*) FROM support_sessions WHERE company_id = ?1 AND ai_resolved = 1")?;
        let escalated_sessions = count_q(
            "SELECT COUNT(*) FROM support_sessions WHERE company_id = ?1 AND escalated_to_human = 1",
        )?;
        let active_sessions = count_q(
            "SELECT COUNT(*) FROM support_sessions WHERE company_id = ?1 AND status IN ('ai_active','escalated')",
        )?;
        let open_tickets = count_q(
            "SELECT COUNT(*) FROM support_tickets WHERE company_id = ?1 AND status NOT IN ('resolved','closed')",
        )?;
        let resolved_tickets = count_q(
            "SELECT COUNT(*) FROM support_tickets WHERE company_id = ?1 AND status IN ('resolved','closed')",
        )?;
        let open_unanswered_questions = count_q(
            "SELECT COUNT(*) FROM support_unanswered WHERE company_id = ?1 AND status = 'open'",
        )?;
        let kb_docs_count = count_q("SELECT COUNT(*) FROM ai_kb_docs WHERE company_id = ?1")?;
        let (per_resolution_saved_cents, per_seat_saved_cents) =
            estimated_resolution_savings_cents(ai_resolved_sessions);
        Ok(SupportDeflectionMetrics {
            total_sessions,
            ai_resolved_sessions,
            escalated_sessions,
            active_sessions,
            deflection_rate_bps: deflection_rate_bps(ai_resolved_sessions, total_sessions),
            open_tickets,
            resolved_tickets,
            open_unanswered_questions,
            kb_docs_count,
            per_resolution_saved_cents,
            per_seat_saved_cents,
        })
    }

    /// Seed realistic hospitality `SupportDesk` demo data (FAQs, live menu sync, unanswered gap, tickets).
    pub fn seed_support_desk_demo(&mut self, company_id: CompanyId) -> Result<(), StoreError> {
        let _ = self.ensure_support_widget_config(company_id)?;
        let _ = self.update_support_widget_config(
            company_id,
            &UpdateWidgetConfigInput {
                brand_title: "Lindenhof Concierge & Support".to_owned(),
                welcome_message: "Willkommen! Fragen zu Tischen, Allergenen, Hochzeitsmenüs oder Ihrer Buchung? Ich helfe sofort — oder verbinde Sie direkt mit unserem Team.".to_owned(),
                accent_color: "#0f766e".to_owned(),
                theme_mode: "chalk".to_owned(),
                position: "bottom-right".to_owned(),
                logo_url: String::new(),
                include_paths: vec![],
                exclude_paths: vec!["/admin*".to_owned(), "/checkout*".to_owned()],
                ai_auto_reply: true,
                booking_actions_enabled: true,
                custom_domain: "support.example.org".to_owned(),
                portal_enabled: true,
            },
        )?;
        for (url, cat, title, body) in [
            (
                "faq://opening-hours-parking",
                "Öffnungszeiten & Anfahrt",
                "Öffnungszeiten, Terrasse & Parkplätze",
                "Unsere Terrasse und das Restaurant sind Dienstag bis Sonntag von 11:30 bis 23:00 Uhr geöffnet (Küche bis 22:00 Uhr). 45 kostenfreie Gäste-Parkplätze sowie 4 E-Ladestationen befinden sich direkt am Haupteingang Lindenstraße 1. Hunde sind auf der gesamten Terrasse herzlich willkommen.",
            ),
            (
                "faq://allergens-vegan-halal",
                "Speisekarte & Allergene",
                "Vegane, glutenfreie & Halal-Optionen",
                "Alle unsere Gerichte tragen vollständige Allergen-Kennzeichnungen (EU-LMIV). Wir bieten täglich frische vegane Vorspeisen und Hauptgänge (z. B. Trüffel-Risotto vegan, gegrilltes Gemüse) sowie Halal-zertifiziertes Geflügel und Lamm auf Vorbestellung (24h vorab).",
            ),
            (
                "faq://weddings-banquets",
                "Hochzeiten & Events",
                "Hochzeiten, Firmenfeiern & Lindenhof Gartensaal",
                "Der Lindenhof Gartensaal fasst bis zu 140 Gäste sitzend (220 stehend) mit direktem Gartenblick und eigener Bar. Hochzeits-Pauschalen starten ab 120 € pro Person inkl. 3-Gang-Menü oder Deluxe-Buffet und 6h Getränkepauschale. Besichtigungen sind jederzeit buchbar.",
            ),
            (
                "faq://booking-changes-cancellation",
                "Reservierungen",
                "Tischreservierung umbuchen oder stornieren",
                "Reservierungen können direkt hier im Chat nach kurzer 6-stelliger E-Mail-OTP-Verifizierung umgebucht werden (Uhrzeit oder Personenzahl). Bis 4 Stunden vor Termin kostenfrei. Für Gruppen ab 12 Personen bitten wir um kurze Nachricht an die Bankettleitung.",
            ),
        ] {
            let _ = self.upsert_support_kb_doc(company_id, url, title, body, cat, "faq", None, None);
        }
        let _ = self.sync_live_business_data_to_kb(company_id);
        let _ = self.record_unanswered_question(
            company_id,
            "Gibt es eine Bootsanlegestelle direkt vor dem Gartenhaus für Gäste mit eigenem Boot?",
            None,
        );
        let _ = self.create_support_ticket(
            company_id,
            None,
            None,
            "Anna Becker",
            "becker.demo@example.de",
            "Vegetarisches Menü-Upgrade für 12 Gäste (Hochzeit Becker)",
            "Können wir für unseren Sektempfang zusätzlich vegane Canapés einplanen?",
            "private",
            "high",
            false,
        );
        let _ = self.create_support_ticket(
            company_id,
            None,
            None,
            "Public FAQ Thread",
            "info@example.de",
            "Barrierefreier Zugang zur Sonnenterrasse & Rollstuhl-WC",
            "Ja, der gesamte Gartenbereich, die Sonnenterrasse sowie das barrierefreie WC im Erdgeschoss sind stufenlos erreichbar.",
            "public",
            "normal",
            true,
        );
        Ok(())
    }
}

fn map_widget_config(r: &rusqlite::Row<'_>, company_name: String) -> rusqlite::Result<SupportWidgetConfig> {
    let inc_s: String = r.get(8)?;
    let exc_s: String = r.get(9)?;
    let domain: String = r.get(13)?;
    let challenge_tok: String = r.get(14)?;
    let dns_challenge_record = if domain.is_empty() {
        String::new()
    } else {
        format!("_statera-support-challenge.{domain}")
    };
    Ok(SupportWidgetConfig {
        company_id: to_u64(r.get::<_, i64>(0)?).unwrap_or(1),
        company_name,
        public_key: r.get(1)?,
        brand_title: r.get(2)?,
        welcome_message: r.get(3)?,
        accent_color: r.get(4)?,
        theme_mode: r.get(5)?,
        position: r.get(6)?,
        logo_url: r.get(7)?,
        include_paths: serde_json::from_str(&inc_s).unwrap_or_default(),
        exclude_paths: serde_json::from_str(&exc_s).unwrap_or_default(),
        ai_auto_reply: r.get::<_, i64>(10)? != 0,
        booking_actions_enabled: r.get::<_, i64>(11)? != 0,
        support_portal_slug: r.get(12)?,
        custom_domain: domain,
        dns_challenge_record,
        dns_challenge_token: challenge_tok,
        dns_verified: r.get::<_, i64>(15)? != 0,
        portal_enabled: r.get::<_, i64>(16)? != 0,
        updated_at: r.get(17)?,
    })
}
