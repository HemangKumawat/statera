//! Phase 26 schema: Frontier Edge Ops Remote Desk & Hardware IP-KVM hosts and audited sessions.

pub(super) const PHASE26_REMOTE_KVM_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS remote_desk_hosts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL REFERENCES companies(id),
    venue_name TEXT NOT NULL DEFAULT 'Main Site',
    name TEXT NOT NULL,
    adapter_kind TEXT NOT NULL,
    transport_mode TEXT NOT NULL DEFAULT 'tailscale_p2p',
    endpoint_address TEXT NOT NULL,
    tailscale_dns TEXT NOT NULL DEFAULT '',
    supports_hdr10 INTEGER NOT NULL DEFAULT 0,
    supports_yuv444 INTEGER NOT NULL DEFAULT 0,
    supports_av1 INTEGER NOT NULL DEFAULT 0,
    supports_virtual_display INTEGER NOT NULL DEFAULT 0,
    supports_out_of_band_kvm INTEGER NOT NULL DEFAULT 0,
    max_width INTEGER NOT NULL DEFAULT 3840,
    max_height INTEGER NOT NULL DEFAULT 2160,
    max_refresh_hz INTEGER NOT NULL DEFAULT 120,
    audio_channels TEXT NOT NULL DEFAULT 'stereo',
    enabled INTEGER NOT NULL DEFAULT 1,
    notes TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(company_id, name)
);

CREATE INDEX IF NOT EXISTS idx_remote_hosts_company
    ON remote_desk_hosts(company_id, enabled, id DESC);

CREATE TABLE IF NOT EXISTS remote_desk_sessions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    company_id INTEGER NOT NULL REFERENCES companies(id),
    host_id INTEGER NOT NULL REFERENCES remote_desk_hosts(id),
    actor_email TEXT NOT NULL,
    actor_role TEXT NOT NULL,
    action_kind TEXT NOT NULL,
    passkey_verified INTEGER NOT NULL DEFAULT 0,
    break_glass_grant_id INTEGER,
    requested_profile_json TEXT NOT NULL DEFAULT '{}',
    launch_token_sha3 TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'active',
    reason TEXT NOT NULL DEFAULT '',
    started_at TEXT NOT NULL,
    ended_at TEXT NOT NULL DEFAULT ''
);

CREATE INDEX IF NOT EXISTS idx_remote_sessions_company
    ON remote_desk_sessions(company_id, status, id DESC);
";
