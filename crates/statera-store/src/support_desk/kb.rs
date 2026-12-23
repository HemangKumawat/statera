//! SQLite FTS5 BM25 + optional local Ollama embedding hybrid Knowledge Base,
//! 1-click Live Statera Business Sync (Menu/Allergens/Tables/Venues/Products),
//! and Closed-Loop Unanswered Questions Queue (`Promote to FAQ`).

use chrono::Utc;
use rusqlite::{OptionalExtension as _, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::support_desk::{
    KbEvidenceSnippet, build_contextual_queries, build_safe_fts5_query, cosine_similarity_blob,
    encode_embedding_blob,
};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::support_desk::{SupportKbDocRow, SupportUnansweredRow};

struct KbCandidate {
    doc_id: u64,
    title: String,
    source_kind: String,
    body: String,
    bm25_raw: f64,
    blob: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveSyncOutcome {
    pub docs_synced: usize,
    pub menu_items_indexed: usize,
    pub venues_indexed: usize,
    pub products_indexed: usize,
    pub tables_indexed: usize,
}

impl StateraDb {
    /// Upsert a Knowledge Base document into canonical `ai_kb_docs` + `ai_kb_fts` + `support_kb_meta`
    /// (with optional `f32` vector embedding blob stored directly in SQLite — zero Qdrant needed).
    #[expect(clippy::too_many_arguments, reason = "KB document ingestion attributes")]
    pub fn upsert_support_kb_doc(
        &self,
        company_id: CompanyId,
        source_url: &str,
        title: &str,
        body_text: &str,
        category: &str,
        source_kind: &str,
        embedding_model: Option<&str>,
        embedding_vec: Option<&[f32]>,
    ) -> Result<u64, StoreError> {
        let doc_id = self.index_ai_kb_doc(company_id, source_url.trim(), title.trim(), body_text.trim())?;
        let blob = embedding_vec.map(encode_embedding_blob);
        self.conn.execute(
            "INSERT INTO support_kb_meta
             (doc_id, company_id, category, source_kind, model_name, vector_f32_blob, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(doc_id) DO UPDATE SET
               category = excluded.category,
               source_kind = excluded.source_kind,
               model_name = CASE WHEN excluded.model_name = '' THEN support_kb_meta.model_name ELSE excluded.model_name END,
               vector_f32_blob = COALESCE(excluded.vector_f32_blob, support_kb_meta.vector_f32_blob),
               updated_at = excluded.updated_at",
            params![
                to_i64(doc_id)?,
                to_i64(company_id)?,
                category.trim(),
                source_kind.trim(),
                embedding_model.unwrap_or(""),
                blob,
                Utc::now().to_rfc3339(),
            ],
        )?;
        Ok(doc_id)
    }

    pub fn list_support_kb_docs(&self, company_id: CompanyId) -> Result<Vec<SupportKbDocRow>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT d.id, d.source_url, d.title, d.body_text,
                    COALESCE(m.category, 'FAQ'), COALESCE(m.source_kind, 'faq'),
                    CASE WHEN m.vector_f32_blob IS NOT NULL AND length(m.vector_f32_blob) > 0 THEN 1 ELSE 0 END,
                    d.created_at
             FROM ai_kb_docs d
             LEFT JOIN support_kb_meta m ON m.doc_id = d.id
             WHERE d.company_id = ?1
             ORDER BY d.id DESC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok(SupportKbDocRow {
                id: to_u64(r.get::<_, i64>(0)?).unwrap_or(0),
                company_id,
                source_url: r.get(1)?,
                title: r.get(2)?,
                body_text: r.get(3)?,
                category: r.get(4)?,
                source_kind: r.get(5)?,
                has_embedding: r.get::<_, i64>(6)? != 0,
                created_at: r.get(7)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(StoreError::from)
    }

    pub fn delete_support_kb_doc(&self, company_id: CompanyId, doc_id: u64) -> Result<bool, StoreError> {
        let affected = self.conn.execute(
            "DELETE FROM ai_kb_docs WHERE company_id = ?1 AND id = ?2",
            params![to_i64(company_id)?, to_i64(doc_id)?],
        )?;
        if affected > 0 {
            let _ = self.conn.execute(
                "DELETE FROM support_kb_meta WHERE company_id = ?1 AND doc_id = ?2",
                params![to_i64(company_id)?, to_i64(doc_id)?],
            );
            let _ = self.conn.execute("INSERT INTO ai_kb_fts(ai_kb_fts) VALUES('rebuild')", []);
        }
        Ok(affected > 0)
    }

    /// Hybrid contextual FTS5 BM25 (+ optional cosine similarity rerank when `query_vec` is present).
    pub fn search_support_kb_contextual(
        &self,
        company_id: CompanyId,
        current_msg: &str,
        prior_visitor_msg: Option<&str>,
        query_vec: Option<&[f32]>,
        limit: usize,
    ) -> Result<Vec<KbEvidenceSnippet>, StoreError> {
        let mut candidates: Vec<KbCandidate> = Vec::new();
        let mut seen_ids: Vec<u64> = Vec::new();
        let cap = i64::try_from(limit.clamp(1, 20) * 3).unwrap_or(15);
        let cur_clean = current_msg.split("[PAGE_CONTEXT]").next().unwrap_or(current_msg).trim();
        let cur_fts = build_safe_fts5_query(cur_clean);
        let ctx_queries = build_contextual_queries(current_msg, prior_visitor_msg);
        // Query current turn directly first so an unrelated topic never falsely matches a prior turn.
        // Only broaden with prior turn when current turn had hits (to refine ranking) or had zero
        // specific content terms (pure elliptical follow-up like "und wann?" / "how much?").
        let run_fts = |fts_q: &str, out: &mut Vec<KbCandidate>, seen: &mut Vec<u64>| -> Result<(), StoreError> {
            if fts_q.is_empty() {
                return Ok(());
            }
            let mut stmt = self.conn.prepare(
                "SELECT d.id, d.title, COALESCE(m.source_kind, 'faq'), d.body_text,
                        bm25(ai_kb_fts), m.vector_f32_blob
                 FROM ai_kb_fts f
                 JOIN ai_kb_docs d ON d.id = f.rowid
                 LEFT JOIN support_kb_meta m ON m.doc_id = d.id
                 WHERE d.company_id = ?1 AND ai_kb_fts MATCH ?2
                 ORDER BY bm25(ai_kb_fts) ASC
                 LIMIT ?3",
            )?;
            let mapped = stmt.query_map(params![to_i64(company_id)?, fts_q, cap], |r| {
                Ok(KbCandidate {
                    doc_id: to_u64(r.get::<_, i64>(0)?).unwrap_or(0),
                    title: r.get::<_, String>(1)?,
                    source_kind: r.get::<_, String>(2)?,
                    body: r.get::<_, String>(3)?,
                    bm25_raw: r.get::<_, f64>(4).unwrap_or(0.0),
                    blob: r.get::<_, Option<Vec<u8>>>(5)?,
                })
            });
            if let Ok(rows) = mapped {
                for item in rows.flatten() {
                    if !seen.contains(&item.doc_id) {
                        seen.push(item.doc_id);
                        out.push(item);
                    }
                }
            }
            Ok(())
        };

        run_fts(&cur_fts, &mut candidates, &mut seen_ids)?;
        if cur_fts.is_empty() || !candidates.is_empty() {
            for q in &ctx_queries {
                let fq = build_safe_fts5_query(q);
                if fq != cur_fts {
                    run_fts(&fq, &mut candidates, &mut seen_ids)?;
                }
            }
        }

        // If FTS5 returned nothing but a query embedding exists, scan embedded docs for vector recall.
        if candidates.is_empty() && let Some(qv) = query_vec {
            let mut stmt = self.conn.prepare(
                "SELECT d.id, d.title, m.source_kind, d.body_text, m.vector_f32_blob
                 FROM ai_kb_docs d JOIN support_kb_meta m ON m.doc_id = d.id
                 WHERE d.company_id = ?1 AND m.vector_f32_blob IS NOT NULL",
            )?;
            let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
                Ok((to_u64(r.get::<_, i64>(0)?).unwrap_or(0), r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, Vec<u8>>(4)?))
            })?;
            for (doc_id, title, source_kind, body, blob) in rows.flatten() {
                if let Some(sim) = cosine_similarity_blob(qv, &blob) && sim >= 0.45 {
                    candidates.push(KbCandidate { doc_id, title, source_kind, body, bm25_raw: -f64::from(sim) * 10.0, blob: Some(blob) });
                }
            }
        }

        let mut scored: Vec<(u32, KbEvidenceSnippet)> = candidates
            .into_iter()
            .map(|cand| {
                // SQLite bm25() returns negative scores where more-negative = stronger match.
                let lex_norm = (cand.bm25_raw.abs() / (cand.bm25_raw.abs() + 2.5)).clamp(0.15, 0.96);
                let combined = match (query_vec, cand.blob.as_deref()) {
                    (Some(qv), Some(b)) => cosine_similarity_blob(qv, b).map_or(lex_norm, |cos| {
                        let c = f64::from(cos.max(0.0));
                        (0.60 * lex_norm + 0.40 * c).clamp(0.0, 1.0)
                    }),
                    _ => lex_norm,
                };
                #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::as_conversions, reason = "bounded [0, 10000] bps")]
                let score_bps = (combined * 10_000.0).round().clamp(0.0, 10_000.0) as u32;
                let snippet: String = cand.body.chars().take(480).collect();
                (
                    score_bps,
                    KbEvidenceSnippet {
                        doc_id: cand.doc_id,
                        title: cand.title,
                        source_kind: cand.source_kind,
                        snippet,
                        score_bps,
                    },
                )
            })
            .collect();
        scored.sort_by_key(|a| std::cmp::Reverse(a.0));
        Ok(scored.into_iter().take(limit.max(1)).map(|(_, s)| s).collect())
    }

    /// 1-click Live Statera Business Data Sync -> SQLite FTS5 KB:
    /// indexes live Restaurant Menu (prices, allergens, sold-out 86 status), Venue Halls/Capacities,
    /// Dining Tables/Seating, and Products Catalog!
    pub fn sync_live_business_data_to_kb(&self, company_id: CompanyId) -> Result<LiveSyncOutcome, StoreError> {
        let mut docs_synced = 0_usize;
        let has_pos = self.is_module_enabled(company_id, "hospitality-pos")?;
        let has_banquet = self.is_module_enabled(company_id, "banquet-events")?;

        // 1. Live Hospitality Menu + Allergens + Auto-86 status (gated on hospitality-pos)
        let menu = if has_pos { self.list_menu_items(company_id)? } else { Vec::new() };
        let menu_items_indexed = menu.len();
        if !menu.is_empty() {
            let mut lines = vec![
                "Aktuelle Speisekarte & Getränkekarte (Live aus Statera POS):".to_owned(),
            ];
            for item in &menu {
                let eur = item.price_minor / 100;
                let cents = item.price_minor % 100;
                let status = if item.sold_out { " [AUSVERKAUFT / 86]" } else { "" };
                let allg = if item.allergens.trim().is_empty() {
                    String::new()
                } else {
                    format!(" · Allergene: {}", item.allergens.trim())
                };
                lines.push(format!(
                    "- {} ({} · {}): {},{:02} €{}{}",
                    item.name, item.category, item.venue_name, eur, cents, allg, status
                ));
            }
            let _ = self.upsert_support_kb_doc(
                company_id,
                "live://statera/menu",
                "Live Speisekarte, Preise & Allergene",
                &lines.join("\n"),
                "Live POS",
                "live_menu",
                None,
                None,
            )?;
            docs_synced += 1;
        }

        // 2. Live Venue Spaces & Banquet Capacities (gated on banquet-events)
        let venues = if has_banquet { self.list_venue_spaces(company_id)? } else { Vec::new() };
        let venues_indexed = venues.len();
        if !venues.is_empty() {
            let mut lines = vec!["Räume, Säle & Event-Kapazitäten (Live aus Statera Bankett):".to_owned()];
            for v in &venues {
                lines.push(format!(
                    "- {} — {}: bis {} Gäste sitzend, {} stehend. {}",
                    v.venue_name, v.room_name, v.capacity_seated, v.capacity_standing, v.notes
                ));
            }
            let _ = self.upsert_support_kb_doc(
                company_id,
                "live://statera/venues",
                "Veranstaltungsräume & Kapazitäten",
                &lines.join("\n"),
                "Live Bankett",
                "live_venues",
                None,
                None,
            )?;
            docs_synced += 1;
        }

        // 3. Live Floor Plan Tables & Seating Summary (gated on hospitality-pos)
        let tables = if has_pos { self.list_pos_tables(company_id)? } else { Vec::new() };
        let tables_indexed = tables.len();
        if !tables.is_empty() {
            let total_seats: u64 = tables.iter().map(|t| t.seats).fold(0_u64, u64::saturating_add);
            let free_now = tables.iter().filter(|t| t.status == "free").count();
            let summary = format!(
                "Live Tischplan: {} Tische mit insgesamt {} Sitzplätzen ({} Tische aktuell sofort frei). Bereiche: {}. Online-Buchung und Umbuchung nach E-Mail-OTP jederzeit möglich.",
                tables.len(),
                total_seats,
                free_now,
                tables
                    .iter()
                    .map(|t| format!("{} ({} Plätze, {})", t.label, t.seats, t.floor_name))
                    .take(12)
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            let _ = self.upsert_support_kb_doc(
                company_id,
                "live://statera/tables",
                "Live Tischplan & Sitzplätze",
                &summary,
                "Live POS",
                "live_tables",
                None,
                None,
            )?;
            docs_synced += 1;
        }

        // 4. Live Products / Retail Catalog
        let products = self.list_products(company_id).unwrap_or_default();
        let products_indexed = products.len();
        if !products.is_empty() {
            let mut lines = vec!["Produkt- & Artikelkatalog (Live aus Statera Lager):".to_owned()];
            for p in &products {
                let eur = p.unit_price_minor / 100;
                let cents = p.unit_price_minor % 100;
                lines.push(format!("- {} (SKU {}): {},{:02} € netto", p.name, p.sku, eur, cents));
            }
            let _ = self.upsert_support_kb_doc(
                company_id,
                "live://statera/products",
                "Live Produktkatalog & Preise",
                &lines.join("\n"),
                "Live Katalog",
                "live_products",
                None,
                None,
            )?;
            docs_synced += 1;
        }

        Ok(LiveSyncOutcome {
            docs_synced,
            menu_items_indexed,
            venues_indexed,
            products_indexed,
            tables_indexed,
        })
    }

    /// Log an unanswered visitor question (deduplicates & increments `hit_count`).
    pub fn record_unanswered_question(
        &self,
        company_id: CompanyId,
        question: &str,
        session_id: Option<u64>,
    ) -> Result<u64, StoreError> {
        let trimmed = question.trim();
        let norm: String = trimmed
            .to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric() || c.is_whitespace())
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if norm.is_empty() {
            return Ok(0);
        }
        let now = Utc::now().to_rfc3339();
        let existing: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM support_unanswered WHERE company_id = ?1 AND question_norm = ?2",
                params![to_i64(company_id)?, norm],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(eid) = existing {
            self.conn.execute(
                "UPDATE support_unanswered SET hit_count = hit_count + 1, updated_at = ?1 WHERE id = ?2",
                params![now, eid],
            )?;
            return to_u64(eid);
        }
        self.conn.execute(
            "INSERT INTO support_unanswered
             (company_id, question_text, question_norm, session_id, hit_count, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 1, 'open', ?5, ?5)",
            params![
                to_i64(company_id)?,
                trimmed,
                norm,
                session_id.map(to_i64).transpose()?,
                now,
            ],
        )?;
        to_u64(self.conn.last_insert_rowid())
    }

    pub fn list_unanswered_questions(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<SupportUnansweredRow>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, question_text, session_id, hit_count, status, promoted_doc_id, created_at, updated_at
             FROM support_unanswered
             WHERE company_id = ?1
             ORDER BY CASE WHEN status = 'open' THEN 0 ELSE 1 END, hit_count DESC, id DESC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok(SupportUnansweredRow {
                id: to_u64(r.get::<_, i64>(0)?).unwrap_or(0),
                company_id,
                question_text: r.get(1)?,
                session_id: r.get::<_, Option<i64>>(2)?.and_then(|v| to_u64(v).ok()),
                hit_count: to_u64(r.get::<_, i64>(3)?).unwrap_or(1),
                status: r.get(4)?,
                promoted_doc_id: r.get::<_, Option<i64>>(5)?.and_then(|v| to_u64(v).ok()),
                created_at: r.get(6)?,
                updated_at: r.get(7)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(StoreError::from)
    }

    /// 1-click "Promote to FAQ": creates a KB article from an unanswered question and resolves the queue item.
    pub fn promote_unanswered_to_faq(
        &self,
        company_id: CompanyId,
        unanswered_id: u64,
        title: &str,
        answer_body: &str,
        category: &str,
    ) -> Result<u64, StoreError> {
        let q_text: String = self
            .conn
            .query_row(
                "SELECT question_text FROM support_unanswered WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(unanswered_id)?],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("unanswered question #{unanswered_id}")))?;
        let final_title = if title.trim().is_empty() { q_text.as_str() } else { title.trim() };
        let full_body = format!("Frage: {q_text}\nAntwort: {}", answer_body.trim());
        let doc_id = self.upsert_support_kb_doc(
            company_id,
            &format!("faq://promoted-{unanswered_id}"),
            final_title,
            &full_body,
            if category.trim().is_empty() { "FAQ" } else { category.trim() },
            "faq",
            None,
            None,
        )?;
        self.conn.execute(
            "UPDATE support_unanswered
             SET status = 'promoted', promoted_doc_id = ?1, updated_at = ?2
             WHERE company_id = ?3 AND id = ?4",
            params![
                to_i64(doc_id)?,
                Utc::now().to_rfc3339(),
                to_i64(company_id)?,
                to_i64(unanswered_id)?,
            ],
        )?;
        Ok(doc_id)
    }

    pub fn dismiss_unanswered_question(
        &self,
        company_id: CompanyId,
        unanswered_id: u64,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE support_unanswered SET status = 'dismissed', updated_at = ?1
             WHERE company_id = ?2 AND id = ?3",
            params![Utc::now().to_rfc3339(), to_i64(company_id)?, to_i64(unanswered_id)?],
        )?;
        Ok(())
    }
}
