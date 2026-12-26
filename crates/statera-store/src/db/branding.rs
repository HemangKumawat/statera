//! Organization Branding (`brand_color`, strict `quick-xml` SVG allowlist & magic-byte raster
//! `brand_logo_url`) & Guided Setup State.

use base64::Engine as _;
use chrono::Utc;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;

use crate::db::{StateraDb, StoreError, to_i64};

const MAX_LOGO_DATA_URL_LEN: usize = 360_000;
const MAX_RASTER_BYTES: usize = 256 * 1024;
const MAX_SVG_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompanyBrandingRow {
    pub company_id: CompanyId,
    pub name: String,
    pub brand_color: String,
    pub brand_logo_url: String,
    pub setup_completed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicBrandingView {
    pub name: String,
    pub brand_color: String,
    pub brand_logo_url: String,
}

pub(crate) fn validate_brand_color(raw: &str) -> Result<String, StoreError> {
    let clean = raw.trim();
    if clean.is_empty() {
        return Ok(String::new());
    }
    let hex = clean.strip_prefix('#').unwrap_or("");
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(StoreError::Integrity(
            "brand_color must be empty or exact 6-digit hex '#RRGGBB' (e.g. #2D6A4F)".to_owned(),
        ));
    }
    Ok(format!("#{}", hex.to_ascii_uppercase()))
}

fn xml_local_lower(raw: &[u8]) -> String {
    let s = String::from_utf8_lossy(raw);
    s.rsplit(':').next().unwrap_or(&s).to_ascii_lowercase()
}

fn check_svg_element(e: &BytesStart<'_>) -> Result<String, StoreError> {
    let tag = xml_local_lower(e.name().as_ref());
    if !matches!(
        tag.as_str(),
        "svg" | "g" | "path" | "circle" | "ellipse" | "rect" | "line" | "polyline" | "polygon"
            | "defs" | "lineargradient" | "radialgradient" | "stop" | "title" | "desc"
            | "clippath" | "mask"
    ) {
        return Err(StoreError::Integrity(format!(
            "brand_logo_url SVG rejected disallowed element <{tag}>"
        )));
    }
    for attr in e.attributes() {
        let attr = attr.map_err(|err| StoreError::Integrity(format!("malformed SVG attribute: {err}")))?;
        let key_full = String::from_utf8_lossy(attr.key.as_ref()).to_ascii_lowercase();
        let key_local = xml_local_lower(attr.key.as_ref());
        if key_local.starts_with("on")
            || matches!(key_local.as_str(), "href" | "style" | "src")
            || key_full == "xmlns:xlink"
        {
            return Err(StoreError::Integrity(format!(
                "brand_logo_url SVG rejected unsafe attribute '{key_full}'"
            )));
        }
        let val = attr
            .unescape_value()
            .map_err(|err| StoreError::Integrity(format!("invalid SVG attribute entity: {err}")))?;
        let low = val.to_ascii_lowercase();
        if low.contains("javascript:")
            || low.contains("vbscript:")
            || low.contains("data:")
            || low.contains("url(")
            || low.contains("expression(")
        {
            return Err(StoreError::Integrity(
                "brand_logo_url SVG rejected unsafe URI or CSS reference in attribute".to_owned(),
            ));
        }
    }
    Ok(tag)
}

fn validate_svg_strict(svg_bytes: &[u8]) -> Result<(), StoreError> {
    if svg_bytes.is_empty() || svg_bytes.len() > MAX_SVG_BYTES {
        return Err(StoreError::Integrity("brand_logo_url SVG must be 1 B..64 KiB".to_owned()));
    }
    let txt = std::str::from_utf8(svg_bytes)
        .map_err(|_| StoreError::Integrity("brand_logo_url SVG must be valid UTF-8".to_owned()))?;
    let mut reader = Reader::from_str(txt);
    let mut buf = Vec::new();
    let mut saw_svg_root = false;
    let mut depth = 0_usize;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::DocType(_) | Event::PI(_) | Event::CData(_)) => {
                return Err(StoreError::Integrity("brand_logo_url SVG forbids DOCTYPE, PI, and CDATA".to_owned()));
            }
            Ok(Event::Start(e)) => {
                let tag = check_svg_element(&e)?;
                if depth == 0 {
                    if tag != "svg" || saw_svg_root {
                        return Err(StoreError::Integrity("brand_logo_url SVG root must be a single <svg>".to_owned()));
                    }
                    saw_svg_root = true;
                }
                depth += 1;
                if depth > 32 {
                    return Err(StoreError::Integrity("brand_logo_url SVG exceeds max nesting depth".to_owned()));
                }
            }
            Ok(Event::Empty(e)) => {
                let tag = check_svg_element(&e)?;
                if depth == 0 {
                    if tag != "svg" || saw_svg_root {
                        return Err(StoreError::Integrity("brand_logo_url SVG root must be a single <svg>".to_owned()));
                    }
                    saw_svg_root = true;
                }
            }
            Ok(Event::End(_)) => {
                depth = depth.saturating_sub(1);
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(StoreError::Integrity(format!("malformed SVG XML: {e}"))),
            _ => {}
        }
        buf.clear();
    }
    if !saw_svg_root || depth != 0 {
        return Err(StoreError::Integrity("brand_logo_url SVG must contain a balanced <svg> root".to_owned()));
    }
    Ok(())
}

pub(crate) fn validate_brand_logo_url(raw: &str) -> Result<String, StoreError> {
    let clean = raw.trim();
    if clean.is_empty() {
        return Ok(String::new());
    }
    if clean.len() > MAX_LOGO_DATA_URL_LEN {
        return Err(StoreError::Integrity("brand_logo_url exceeds maximum size limit (256 KiB)".to_owned()));
    }
    if let Some(b64) = clean.strip_prefix("data:image/png;base64,") {
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .map_err(|_| StoreError::Integrity("brand_logo_url PNG has invalid base64".to_owned()))?;
        if decoded.len() > MAX_RASTER_BYTES || !decoded.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(StoreError::Integrity("brand_logo_url PNG failed magic-byte or 256 KiB size check".to_owned()));
        }
        return Ok(format!("data:image/png;base64,{}", b64.trim()));
    }
    if let Some(b64) = clean.strip_prefix("data:image/jpeg;base64,") {
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .map_err(|_| StoreError::Integrity("brand_logo_url JPEG has invalid base64".to_owned()))?;
        if decoded.len() > MAX_RASTER_BYTES || !decoded.starts_with(b"\xFF\xD8\xFF") {
            return Err(StoreError::Integrity("brand_logo_url JPEG failed magic-byte or 256 KiB size check".to_owned()));
        }
        return Ok(format!("data:image/jpeg;base64,{}", b64.trim()));
    }
    if let Some(b64) = clean.strip_prefix("data:image/webp;base64,") {
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .map_err(|_| StoreError::Integrity("brand_logo_url WebP has invalid base64".to_owned()))?;
        if decoded.len() > MAX_RASTER_BYTES || decoded.len() < 12 || &decoded[0..4] != b"RIFF" || &decoded[8..12] != b"WEBP" {
            return Err(StoreError::Integrity("brand_logo_url WebP failed magic-byte or 256 KiB size check".to_owned()));
        }
        return Ok(format!("data:image/webp;base64,{}", b64.trim()));
    }
    if let Some(b64) = clean.strip_prefix("data:image/svg+xml;base64,") {
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .map_err(|_| StoreError::Integrity("brand_logo_url SVG has invalid base64 payload".to_owned()))?;
        validate_svg_strict(&decoded)?;
        return Ok(format!("data:image/svg+xml;base64,{}", b64.trim()));
    }
    Err(StoreError::Integrity(
        "brand_logo_url must be a base64 data:image/(png|jpeg|webp|svg+xml) data URL (external URLs blocked by strict CSP)".to_owned(),
    ))
}

impl StateraDb {
    pub fn get_company_branding(&self, company_id: CompanyId) -> Result<CompanyBrandingRow, StoreError> {
        self.conn
            .query_row(
                "SELECT name, COALESCE(brand_color, ''), COALESCE(brand_logo_url, ''), COALESCE(setup_completed_at, '')
                 FROM companies WHERE id = ?1",
                params![to_i64(company_id)?],
                |r| {
                    Ok(CompanyBrandingRow {
                        company_id,
                        name: r.get(0)?,
                        brand_color: r.get(1)?,
                        brand_logo_url: r.get(2)?,
                        setup_completed_at: r.get(3)?,
                    })
                },
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("company #{company_id}")))
    }

    pub fn update_company_branding(
        &mut self,
        company_id: CompanyId,
        brand_color: Option<&str>,
        brand_logo_url: Option<&str>,
        mark_setup_completed: bool,
        actor_email: &str,
    ) -> Result<CompanyBrandingRow, StoreError> {
        let cur = self.get_company_branding(company_id)?;
        let next_color = match brand_color {
            Some(c) => validate_brand_color(c)?,
            None => cur.brand_color,
        };
        let next_logo = match brand_logo_url {
            Some(l) => validate_brand_logo_url(l)?,
            None => cur.brand_logo_url,
        };
        let next_setup = if mark_setup_completed && cur.setup_completed_at.trim().is_empty() {
            Utc::now().to_rfc3339()
        } else {
            cur.setup_completed_at
        };
        let actor_clean = actor_email.trim().to_owned();
        self.run_atomic_tx("update_company_branding", |db| {
            db.conn_ref().execute(
                "UPDATE companies SET brand_color = ?1, brand_logo_url = ?2, setup_completed_at = ?3 WHERE id = ?4",
                params![next_color, next_logo, next_setup, to_i64(company_id)?],
            )?;
            let audit = format!(
                "company.branding|cid={company_id}|color={next_color}|has_logo={}|setup_done={}|actor={actor_clean}",
                !next_logo.is_empty(),
                !next_setup.is_empty()
            );
            let _ = db.record_audit_event("company.branding_updated", &audit)?;
            Ok(())
        })?;
        self.get_company_branding(company_id)
    }

    /// Safe zero-PII public branding for guest portals (`/book`, `/gutschein`, `/forms/*`, `/manifest.webmanifest`).
    pub fn get_primary_public_branding(&self) -> Result<PublicBrandingView, StoreError> {
        let row: Option<PublicBrandingView> = self
            .conn
            .query_row(
                "SELECT name, COALESCE(brand_color, ''), COALESCE(brand_logo_url, '')
                 FROM companies ORDER BY id ASC LIMIT 1",
                [],
                |r| {
                    Ok(PublicBrandingView {
                        name: r.get(0)?,
                        brand_color: r.get(1)?,
                        brand_logo_url: r.get(2)?,
                    })
                },
            )
            .optional()?;
        Ok(row.unwrap_or_else(|| PublicBrandingView {
            name: "Statera".to_owned(),
            brand_color: String::new(),
            brand_logo_url: String::new(),
        }))
    }
}
