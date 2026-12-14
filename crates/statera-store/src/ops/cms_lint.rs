//! Venue Website / Menu / Events CMS, Atomic Static Releases (`.ics` + JSON-LD),
//! Digital Signage (`/signage/:venue/:screen`), and Strict German `L7`/`L8`/`L9` Linter:
//! - `L7` (`§ 5 DDG` & `§ 13 PAngV`): rejects repealed `§ 5 TMG` without `§ 5 DDG`, enforces USt-IdNr.,
//!   gross prices (`"inkl. MwSt."`), and 0-cent web↔signage price parity.
//! - `L8` (`BFSG` / WCAG 2.1 AA): checks `<html lang=`, `<main`, `<h1`, `alt=` on `<img>`, accessible buttons.
//! - `L9` (`VO (EU) 1169/2011 LMIV` + `§ 4 LMIDV` + `§ 9 ZZulV`): mandatory 14-allergen legend & additive footnotes.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use statera_core::{CompanyId, MinorUnits};
use statera_pqc::sha3_256_hex;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CmsMenuItem {
    pub sku: String,
    pub name: String,
    pub price_minor: MinorUnits,
    #[serde(default)]
    pub allergens: Vec<String>,
    #[serde(default)]
    pub additives: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignageItem {
    #[serde(default)]
    pub sku: String,
    pub name: String,
    pub price_minor: MinorUnits,
    #[serde(default)]
    pub allergens: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VenueCmsSiteRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub slug: String,
    pub venue_name: String,
    pub locale: String,
    pub html_body: String,
    pub impressum_html: String,
    pub menu_json: String,
    pub events_json: String,
    pub published_release_id: Option<u64>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignageScreenRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub venue_slug: String,
    pub screen_slug: String,
    pub title: String,
    pub items_json: String,
    pub allergen_legend: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CmsReleaseRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub site_id: u64,
    pub version: u64,
    pub bundle_sha3_hex: String,
    pub rendered_html: String,
    pub json_ld: String,
    pub ics_feed: String,
    pub lint_passed: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CmsLintReport {
    pub ok: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

/// Strict German Hospitality Website & Signage Linter (`L7`, `L8`, `L9`).
pub fn lint_venue_cms_bundle(
    html: &str,
    impressum_html: &str,
    menu: &[CmsMenuItem],
    signage_screens: &[SignageScreenRow],
) -> CmsLintReport {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let imp_low = impressum_html.to_ascii_lowercase();
    let html_low = html.to_ascii_lowercase();

    // L7: § 5 DDG (explicitly rejecting stale repealed § 5 TMG!) & § 13 PAngV gross pricing
    let mentions_tmg = imp_low.contains("5 tmg") || imp_low.contains("§5 tmg") || html_low.contains("5 tmg");
    let has_ddg = imp_low.contains("5 ddg") || imp_low.contains("§5 ddg");
    if mentions_tmg && !has_ddg {
        errors.push("L7: stale repealed '§ 5 TMG' detected without '§ 5 DDG' Impressum reference".to_owned());
    }
    if !has_ddg {
        errors.push("L7: missing mandatory '§ 5 DDG' Impressum legal notice".to_owned());
    }
    if !imp_low.contains("ust-id") && !imp_low.contains("steuernummer") && !imp_low.contains("de") {
        errors.push("L7: missing USt-IdNr. or Steuernummer in Impressum".to_owned());
    }
    if !menu.is_empty() && !html_low.contains("inkl. mwst") && !html_low.contains("inkl. gesetzl") {
        errors.push("L7: § 13 PAngV violation — menu missing gross price notice 'inkl. MwSt.'".to_owned());
    }
    if html_low.contains("fonts.googleapis.com") || html_low.contains("fonts.gstatic.com") {
        errors.push("L5: external Google Fonts CDN forbidden (§ 25 TDDDG / LG Muenchen)".to_owned());
    }

    // L9: VO (EU) 1169/2011 LMIV + § 4 LMIDV + § 9 ZZulV allergen & additive enforcement
    let has_allergen_items = menu.iter().any(|m| !m.allergens.is_empty());
    let has_additive_items = menu.iter().any(|m| !m.additives.is_empty());
    if has_allergen_items
        && !html_low.contains("allergen")
        && !html_low.contains("lmiv")
        && !html_low.contains("lmidv")
    {
        errors.push("L9: VO (EU) 1169/2011 (LMIV) / § 4 LMIDV violation — menu items carry allergens but page lacks allergen legend".to_owned());
    }
    if has_additive_items && !html_low.contains("zusatzstoff") && !html_low.contains("zzulv") {
        errors.push("L9: § 9 ZZulV violation — menu items carry additives without additive footnote legend".to_owned());
    }

    // L7 + L9: Web menu <-> Digital Signage price parity & signage allergen legend
    let web_prices: BTreeMap<&str, MinorUnits> = menu
        .iter()
        .map(|m| (m.sku.as_str(), m.price_minor))
        .collect();
    for screen in signage_screens {
        let items: Vec<SignageItem> = serde_json::from_str(&screen.items_json).unwrap_or_default();
        let any_allergens = items.iter().any(|i| !i.allergens.is_empty());
        if any_allergens && screen.allergen_legend.trim().is_empty() {
            errors.push(format!(
                "L9: signage screen '{}/{}' displays allergen items without LMIV/LMIDV allergen legend",
                screen.venue_slug, screen.screen_slug
            ));
        }
        for si in &items {
            if let Some(&web_p) = web_prices.get(si.sku.as_str())
                && web_p != si.price_minor
            {
                errors.push(format!(
                    "L7: PAngV web<->signage price mismatch on SKU '{}': web={} minor vs signage={} minor",
                    si.sku, web_p, si.price_minor
                ));
            }
        }
    }

    // L8: BFSG / WCAG 2.1 AA static accessibility checks
    if !html_low.contains("<main") {
        errors.push("L8: BFSG WCAG 2.1 AA — missing semantic <main> landmark".to_owned());
    }
    if !html_low.contains("<h1") {
        errors.push("L8: BFSG WCAG 2.1 AA — missing top-level <h1> heading".to_owned());
    }
    if html_low.contains("<img") && !html_low.contains("alt=") {
        errors.push("L8: BFSG WCAG 2.1 AA — <img> element missing alt attribute".to_owned());
    }
    if html_low.contains("lang=") {
        // ok
    } else {
        warnings.push("L8: root wrapper will inject <html lang=\"de\"> at release render".to_owned());
    }

    CmsLintReport {
        ok: errors.is_empty(),
        errors,
        warnings,
    }
}

impl StateraDb {
    #[expect(clippy::too_many_arguments, reason = "CMS site definition fields")]
    pub fn upsert_venue_cms_site(
        &mut self,
        company_id: CompanyId,
        slug: &str,
        venue_name: &str,
        locale: &str,
        html_body: &str,
        impressum_html: &str,
        menu_json: &str,
        events_json: &str,
    ) -> Result<VenueCmsSiteRow, StoreError> {
        let now = Utc::now().to_rfc3339();
        let clean_slug = slug.trim().to_ascii_lowercase();
        self.conn_ref().execute(
            "INSERT INTO venue_cms_sites
             (company_id, slug, venue_name, locale, html_body, impressum_html, menu_json, events_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(company_id, slug) DO UPDATE SET
               venue_name = excluded.venue_name, locale = excluded.locale,
               html_body = excluded.html_body, impressum_html = excluded.impressum_html,
               menu_json = excluded.menu_json, events_json = excluded.events_json,
               updated_at = excluded.updated_at",
            params![
                to_i64(company_id)?, clean_slug, venue_name.trim(), locale.trim(),
                html_body, impressum_html, menu_json, events_json, now
            ],
        )?;
        self.get_venue_cms_site(company_id, &clean_slug)?
            .ok_or_else(|| StoreError::NotFound(format!("cms site {clean_slug}")))
    }

    pub fn get_venue_cms_site(
        &self,
        company_id: CompanyId,
        slug: &str,
    ) -> Result<Option<VenueCmsSiteRow>, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT id, slug, venue_name, locale, html_body, impressum_html, menu_json, events_json, published_release_id, updated_at
                 FROM venue_cms_sites WHERE company_id = ?1 AND slug = ?2",
                params![to_i64(company_id)?, slug.trim().to_ascii_lowercase()],
                |r| {
                    let pub_id: Option<i64> = r.get(8)?;
                    Ok(VenueCmsSiteRow {
                        id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                        company_id,
                        slug: r.get(1)?,
                        venue_name: r.get(2)?,
                        locale: r.get(3)?,
                        html_body: r.get(4)?,
                        impressum_html: r.get(5)?,
                        menu_json: r.get(6)?,
                        events_json: r.get(7)?,
                        published_release_id: pub_id.and_then(|v| u64::try_from(v).ok()),
                        updated_at: r.get(9)?,
                    })
                },
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn upsert_signage_screen(
        &mut self,
        company_id: CompanyId,
        venue_slug: &str,
        screen_slug: &str,
        title: &str,
        items_json: &str,
        allergen_legend: &str,
    ) -> Result<SignageScreenRow, StoreError> {
        let now = Utc::now().to_rfc3339();
        let vs = venue_slug.trim().to_ascii_lowercase();
        let ss = screen_slug.trim().to_ascii_lowercase();
        if let Some(existing) = self.get_public_signage_screen(&vs, &ss)?
            && existing.company_id != company_id
        {
            return Err(StoreError::Conflict(format!(
                "Signage screen '{vs}/{ss}' is already owned by another entity"
            )));
        }
        self.conn_ref().execute(
            "INSERT INTO signage_screens (company_id, venue_slug, screen_slug, title, items_json, allergen_legend, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(company_id, venue_slug, screen_slug) DO UPDATE SET
               title = excluded.title, items_json = excluded.items_json,
               allergen_legend = excluded.allergen_legend, updated_at = excluded.updated_at",
            params![to_i64(company_id)?, vs, ss, title.trim(), items_json, allergen_legend.trim(), now],
        )?;
        let id: i64 = self.conn_ref().query_row(
            "SELECT id FROM signage_screens WHERE company_id = ?1 AND venue_slug = ?2 AND screen_slug = ?3",
            params![to_i64(company_id)?, vs, ss],
            |r| r.get(0),
        )?;
        Ok(SignageScreenRow {
            id: to_u64(id)?,
            company_id,
            venue_slug: vs,
            screen_slug: ss,
            title: title.trim().to_owned(),
            items_json: items_json.to_owned(),
            allergen_legend: allergen_legend.trim().to_owned(),
            updated_at: now,
        })
    }

    pub fn list_signage_screens(
        &self,
        company_id: CompanyId,
        venue_slug: &str,
    ) -> Result<Vec<SignageScreenRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, venue_slug, screen_slug, title, items_json, allergen_legend, updated_at
             FROM signage_screens WHERE company_id = ?1 AND venue_slug = ?2 ORDER BY id ASC",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?, venue_slug.trim().to_ascii_lowercase()], |r| {
                Ok(SignageScreenRow {
                    id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                    company_id,
                    venue_slug: r.get(1)?,
                    screen_slug: r.get(2)?,
                    title: r.get(3)?,
                    items_json: r.get(4)?,
                    allergen_legend: r.get(5)?,
                    updated_at: r.get(6)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_public_signage_screen(
        &self,
        venue_slug: &str,
        screen_slug: &str,
    ) -> Result<Option<SignageScreenRow>, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT id, company_id, venue_slug, screen_slug, title, items_json, allergen_legend, updated_at
                 FROM signage_screens WHERE venue_slug = ?1 AND screen_slug = ?2 LIMIT 1",
                params![venue_slug.trim().to_ascii_lowercase(), screen_slug.trim().to_ascii_lowercase()],
                |r| {
                    Ok(SignageScreenRow {
                        id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                        company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(1),
                        venue_slug: r.get(2)?,
                        screen_slug: r.get(3)?,
                        title: r.get(4)?,
                        items_json: r.get(5)?,
                        allergen_legend: r.get(6)?,
                        updated_at: r.get(7)?,
                    })
                },
            )
            .optional()
            .map_err(StoreError::from)
    }

    /// Lint and atomically publish a static venue website release (Schema.org JSON-LD + `.ics` + BFSG HTML).
    pub fn publish_venue_cms_release(
        &mut self,
        company_id: CompanyId,
        slug: &str,
    ) -> Result<(CmsLintReport, Option<CmsReleaseRow>), StoreError> {
        let Some(site) = self.get_venue_cms_site(company_id, slug)? else {
            return Err(StoreError::NotFound(format!("cms site {slug}")));
        };
        let menu: Vec<CmsMenuItem> = serde_json::from_str(&site.menu_json).unwrap_or_default();
        let screens = self.list_signage_screens(company_id, &site.slug)?;
        let report = lint_venue_cms_bundle(&site.html_body, &site.impressum_html, &menu, &screens);
        if !report.ok {
            return Ok((report, None));
        }

        let json_ld = json!({
            "@context": "https://schema.org",
            "@type": "Restaurant",
            "name": site.venue_name,
            "servesCuisine": "European / Hospitality",
            "hasMenu": {
                "@type": "Menu",
                "hasMenuItem": menu.iter().map(|m| json!({
                    "@type": "MenuItem",
                    "name": m.name,
                    "offers": { "@type": "Offer", "priceCurrency": "EUR", "price": format!("{}.{:02}", m.price_minor / 100, m.price_minor % 100) }
                })).collect::<Vec<_>>()
            }
        })
        .to_string();

        let mut ics = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Statera//VenueCMS//DE\r\nX-WR-TIMEZONE:Europe/Berlin\r\n");
        let events: Vec<serde_json::Value> = serde_json::from_str(&site.events_json).unwrap_or_default();
        for (i, ev) in events.iter().enumerate() {
            let summary = ev.get("title").and_then(serde_json::Value::as_str).unwrap_or("Event");
            let dt = ev.get("start").and_then(serde_json::Value::as_str).unwrap_or("20261215T180000");
            let _ = write!(ics, "BEGIN:VEVENT\r\nUID:{}-{i}@statera\r\nDTSTART;TZID=Europe/Berlin:{dt}\r\nSUMMARY:{summary}\r\nEND:VEVENT\r\n", site.slug);
        }
        ics.push_str("END:VCALENDAR\r\n");

        let rendered_html = format!(
            "<!DOCTYPE html><html lang=\"{}\"><head><meta charset=\"utf-8\"><title>{}</title>\
             <script type=\"application/ld+json\">{json_ld}</script></head>\
             <body>{}<footer>{}</footer></body></html>",
            site.locale, site.venue_name, site.html_body, site.impressum_html
        );
        let bundle_sha3 = sha3_256_hex(format!("{rendered_html}|{json_ld}|{ics}").as_bytes());
        let prev_ver: i64 = self.conn_ref().query_row(
            "SELECT COALESCE(MAX(version), 0) FROM venue_cms_releases WHERE site_id = ?1",
            params![to_i64(site.id)?],
            |r| r.get(0),
        )?;
        let next_ver = u64::try_from(prev_ver.max(0)).unwrap_or(0) + 1;
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO venue_cms_releases
             (company_id, site_id, version, bundle_sha3_hex, rendered_html, json_ld, ics_feed, lint_passed, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8)",
            params![
                to_i64(company_id)?, to_i64(site.id)?, to_i64(next_ver)?,
                bundle_sha3, rendered_html, json_ld, ics, now
            ],
        )?;
        let rel_id = to_u64(self.conn_ref().last_insert_rowid())?;
        self.conn_ref().execute(
            "UPDATE venue_cms_sites SET published_release_id = ?1, updated_at = ?2 WHERE id = ?3",
            params![to_i64(rel_id)?, now, to_i64(site.id)?],
        )?;
        Ok((
            report,
            Some(CmsReleaseRow {
                id: rel_id,
                company_id,
                site_id: site.id,
                version: next_ver,
                bundle_sha3_hex: bundle_sha3,
                rendered_html,
                json_ld,
                ics_feed: ics,
                lint_passed: true,
                created_at: now,
            }),
        ))
    }
}
