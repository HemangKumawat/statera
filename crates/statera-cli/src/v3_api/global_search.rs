//! Unified Full-Text & Fuzzy BM25 Search Engine (`GET /api/v3/search?q=...`) powered by
//! pure-Rust `tantivy` (`MIT`, 16.6k★, zero C dependencies, in-memory `RamDirectory`).
//!
//! Strictly enforces company isolation, RBAC least-privilege, enabled modules, and venue scopes
//! before indexing any record into the per-request Tantivy index.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};
use serde_json::json;
use statera_core::banking::Role;
use tantivy::collector::TopDocs;
use tantivy::query::QueryParser;
use tantivy::schema::{STORED, STRING, Schema, TEXT, Value as _};
use tantivy::{Index, TantivyDocument, doc};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, json_err, store_err_response};

#[derive(Debug, Deserialize)]
pub struct GlobalSearchQuery {
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    pub kind: String,
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub snippet: String,
    pub tab: String,
    pub score: f32,
}

struct SearchRecord {
    kind: &'static str,
    id: String,
    title: String,
    subtitle: String,
    body: String,
    tab: &'static str,
}

fn venue_matches(allowed: &[String], venue: &str) -> bool {
    allowed.is_empty()
        || (!venue.trim().is_empty()
            && allowed.iter().any(|v| v.trim().eq_ignore_ascii_case(venue.trim())))
}

fn make_snippet(body: &str, query: &str) -> String {
    let clean: String = body.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.chars().count() <= 140 {
        return clean;
    }
    let lower = clean.to_ascii_lowercase();
    let needle = query.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    if !needle.is_empty()
        && let Some(byte_pos) = lower.find(&needle)
    {
        let char_pos = clean[..byte_pos].chars().count();
        let start = char_pos.saturating_sub(40);
        let slice: String = clean.chars().skip(start).take(140).collect();
        return if start > 0 { format!("…{slice}…") } else { format!("{slice}…") };
    }
    let head: String = clean.chars().take(140).collect();
    format!("{head}…")
}

fn run_tantivy_search(records: &[SearchRecord], raw_query: &str, limit: usize) -> Result<Vec<SearchHit>, String> {
    let mut sb = Schema::builder();
    let f_kind = sb.add_text_field("kind", STRING | STORED);
    let f_id = sb.add_text_field("id", STRING | STORED);
    let f_title = sb.add_text_field("title", TEXT | STORED);
    let f_sub = sb.add_text_field("subtitle", TEXT | STORED);
    let f_body = sb.add_text_field("body", TEXT | STORED);
    let f_tab = sb.add_text_field("tab", STRING | STORED);
    let schema = sb.build();

    let index = Index::create_in_ram(schema);
    let mut writer = index.writer_with_num_threads(1, 15_000_000)
        .map_err(|e| format!("tantivy writer init failed: {e}"))?;
    for r in records {
        writer.add_document(doc!(
            f_kind => r.kind,
            f_id => r.id.as_str(),
            f_title => r.title.as_str(),
            f_sub => r.subtitle.as_str(),
            f_body => r.body.as_str(),
            f_tab => r.tab,
        )).map_err(|e| format!("tantivy add_document failed: {e}"))?;
    }
    writer.commit().map_err(|e| format!("tantivy commit failed: {e}"))?;

    let reader = index.reader().map_err(|e| format!("tantivy reader failed: {e}"))?;
    let searcher = reader.searcher();
    let mut parser = QueryParser::for_index(&index, vec![f_title, f_sub, f_body]);
    parser.set_field_boost(f_title, 2.5);
    parser.set_field_boost(f_sub, 1.5);
    parser.set_field_fuzzy(f_title, true, 1, true);
    parser.set_field_fuzzy(f_sub, true, 1, true);
    parser.set_field_fuzzy(f_body, true, 1, true);

    let (query, _errors) = parser.parse_query_lenient(raw_query);
    let top_docs = searcher.search(&query, &TopDocs::with_limit(limit).order_by_score())
        .map_err(|e| format!("tantivy search failed: {e}"))?;
    let mut hits = Vec::with_capacity(top_docs.len());
    for (score, addr) in top_docs {
        let Ok(retrieved) = searcher.doc::<TantivyDocument>(addr) else { continue };
        let get_str = |field| retrieved.get_first(field).and_then(|v| v.as_str()).unwrap_or("").to_owned();
        let body = get_str(f_body);
        hits.push(SearchHit {
            kind: get_str(f_kind),
            id: get_str(f_id),
            title: get_str(f_title),
            subtitle: get_str(f_sub),
            snippet: make_snippet(&body, raw_query),
            tab: get_str(f_tab),
            score,
        });
    }
    Ok(hits)
}

pub async fn api_v3_global_search(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<GlobalSearchQuery>,
) -> impl IntoResponse {
    if matches!(session.role, Role::Cleaner | Role::TempWorker) {
        return json_err(StatusCode::FORBIDDEN, "Global workspace search is not available for this role");
    }
    let query_str = q.q.trim().to_owned();
    if query_str.is_empty() {
        return (StatusCode::OK, Json(json!({ "ok": true, "engine": "tantivy", "query": "", "hits": [] }))).into_response();
    }
    if query_str.len() > 256 {
        return json_err(StatusCode::BAD_REQUEST, "Search query exceeds 256-character limit");
    }
    let limit = q.limit.unwrap_or(20).clamp(1, 50);
    let cid = session.active_company_id;
    let role = session.role;
    let allowed_venues = session.allowed_venues;

    let records = match st.pool.read(|db| {
        let enabled = db.list_company_modules(cid)?.enabled_ids;
        let has_mod = |m: &str| enabled.iter().any(|e| e == m);
        let unscoped_exec = matches!(role, Role::Owner | Role::Manager) && allowed_venues.is_empty();
        let tax_only = matches!(role, Role::TaxAdvisor | Role::Betriebspruefer);
        let mut recs = Vec::new();

        if (unscoped_exec || tax_only) && has_mod("core-ledger") {
            for d in db.list_doc_vault(cid)?.into_iter().take(400) {
                if tax_only && statera_core::docvault::is_non_fiscal_restricted_doc_category(d.category.as_str()) {
                    continue;
                }
                recs.push(SearchRecord {
                    kind: "document",
                    id: d.id.to_string(),
                    title: if d.original_name.is_empty() { d.canonical_filename } else { d.original_name },
                    subtitle: format!("{} · {} · {}", d.folder, d.counterparty, d.doc_date),
                    body: format!("{} {} {} {}", d.doc_ref, d.venue, d.counterparty, d.summary),
                    tab: "documents",
                });
            }
        }
        if unscoped_exec && has_mod("inbox-crm") {
            for m in db.list_inbox_messages(cid, 300)? {
                recs.push(SearchRecord {
                    kind: "inbox",
                    id: m.id.to_string(),
                    title: if m.subject.trim().is_empty() { format!("Message #{}", m.id) } else { m.subject },
                    subtitle: format!("{} · {}", m.direction, m.created_at),
                    body: m.body,
                    tab: "inbox",
                });
            }
            for c in db.list_crm_contacts(cid)?.into_iter().take(400) {
                recs.push(SearchRecord {
                    kind: "contact",
                    id: c.id.to_string(),
                    title: if c.name.is_empty() { c.email_lower.clone() } else { c.name },
                    subtitle: format!("{} · {}", c.email_lower, c.phone_e164),
                    body: format!("{} {} {}", c.email_lower, c.source_utm, c.tags.join(" ")),
                    tab: "contacts",
                });
            }
        }
        if matches!(role, Role::Owner | Role::Manager | Role::HostDesk | Role::KitchenKds) && has_mod("banquet-events") {
            for b in db.list_banquet_bookings(cid)?.into_iter().take(300) {
                if !venue_matches(&allowed_venues, &b.venue_name) { continue; }
                recs.push(SearchRecord {
                    kind: "booking",
                    id: b.id.to_string(),
                    title: b.title,
                    subtitle: format!("{} · {} · {} guests ({})", b.venue_name, b.room_name, b.guests, b.event_start),
                    body: format!("{} {} {}", b.contact_name, b.event_type, b.notes),
                    tab: "banquet",
                });
            }
        }
        if matches!(role, Role::Owner | Role::Manager | Role::Technician) && has_mod("support-desk") {
            for k in db.list_support_kb_docs(cid)?.into_iter().take(200) {
                recs.push(SearchRecord {
                    kind: "kb",
                    id: k.id.to_string(),
                    title: k.title,
                    subtitle: format!("KB · {}", k.category),
                    body: k.body_text,
                    tab: "support",
                });
            }
        }
        Ok(recs)
    }) {
        Ok(r) => r,
        Err(e) => return store_err_response(&e),
    };

    if records.is_empty() {
        return (StatusCode::OK, Json(json!({ "ok": true, "engine": "tantivy", "query": query_str, "hits": [] }))).into_response();
    }
    let query_clone = query_str.clone();
    match tokio::task::spawn_blocking(move || run_tantivy_search(&records, &query_clone, limit)).await {
        Ok(Ok(hits)) => (StatusCode::OK, Json(json!({ "ok": true, "engine": "tantivy", "query": query_str, "count": hits.len(), "hits": hits }))).into_response(),
        Ok(Err(e)) => json_err(StatusCode::INTERNAL_SERVER_ERROR, e),
        Err(e) => json_err(StatusCode::INTERNAL_SERVER_ERROR, format!("search task failed: {e}")),
    }
}
