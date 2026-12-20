//! Phase 29 schema: inline `cid:` email media blobs and per-sender remote-image privacy prefs.

pub(super) const PHASE29_EMAIL_UX_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS crm_inbox_inline_media (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL,
    message_id INTEGER NOT NULL,
    content_id TEXT NOT NULL,
    content_type TEXT NOT NULL,
    bytes BLOB NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE(message_id, content_id)
);
CREATE INDEX IF NOT EXISTS idx_crm_inbox_inline_media_msg
    ON crm_inbox_inline_media(company_id, message_id);

CREATE TABLE IF NOT EXISTS calm_mail_image_prefs (
    company_id INTEGER NOT NULL,
    sender_key TEXT NOT NULL,
    allow_remote_images INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL,
    PRIMARY KEY(company_id, sender_key)
);
";
