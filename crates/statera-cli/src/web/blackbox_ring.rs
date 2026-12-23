//! RAM-only ±1-hour server diagnostic ring buffer, live multi-device peer tracker,
//! and pure-stdlib LAN IPv4 discovery (zero SSD writes during idle, zero unsafe code).

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::extract::State;
use axum::http::Request;
use axum::middleware::Next;
use axum::response::Response;
use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::web::AppState;

/// 1-hour RAM retention window before AND after a voice blackbox trigger.
pub const RING_WINDOW_SECS: i64 = 3_600;
const MAX_RING_ENTRIES: usize = 5_000;
const MAX_POST_WATCHERS: usize = 32;
const MAX_WATCHER_ENTRIES: usize = 1_500;
const MAX_CONNECTED_PEERS: usize = 512;
static NEXT_PEER_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerRingEntry {
    pub epoch_secs: i64,
    pub ts: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub company_id: Option<u64>,
    #[serde(skip_serializing)]
    pub user_email: Option<String>,
    pub method: String,
    pub path: String,
    pub status: u16,
    pub duration_ms: u64,
}

#[derive(Debug, Clone)]
struct PostWindowWatcher {
    report_id: u64,
    company_id: u64,
    scope_user: Option<String>,
    start_epoch: i64,
    end_epoch: i64,
    captured: Vec<ServerRingEntry>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConnectedPeer {
    pub peer_id: String,
    pub company_id: u64,
    pub user_email: String,
    pub role: String,
    pub device_label: String,
    pub connected_at: String,
}

#[derive(Debug, Default)]
struct RingInner {
    entries: VecDeque<ServerRingEntry>,
    watchers: Vec<PostWindowWatcher>,
    peers: HashMap<String, ConnectedPeer>,
}

/// Thread-safe, strictly RAM-bounded diagnostic ring + live connected peer directory.
#[derive(Clone, Debug, Default)]
pub struct BlackboxRing {
    inner: Arc<Mutex<RingInner>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BlackboxRingStats {
    pub ram_only: bool,
    pub ssd_writes_idle: u64,
    pub window_seconds: i64,
    pub entry_count: usize,
    pub max_entries: usize,
    pub approx_ram_bytes: usize,
    pub oldest_ts: Option<String>,
    pub newest_ts: Option<String>,
    pub active_post_watchers: usize,
}

/// RAII handle removing a connected SSE peer automatically when its browser/app tab disconnects.
#[derive(Debug)]
pub struct PeerRegistrationGuard {
    ring: BlackboxRing,
    peer_id: String,
}

impl Drop for PeerRegistrationGuard {
    fn drop(&mut self) {
        if let Ok(mut g) = self.ring.inner.lock() {
            g.peers.remove(&self.peer_id);
        }
    }
}

#[must_use]
pub fn now_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Strip query strings and token segments from request paths before storing in RAM.
#[must_use]
pub fn sanitize_request_path(raw: &str) -> String {
    let base = raw.split('?').next().unwrap_or("/");
    let mut parts: Vec<&str> = Vec::new();
    let mut redact_next = false;
    for seg in base.split('/') {
        if redact_next {
            parts.push(":redacted");
            redact_next = false;
            continue;
        }
        if matches!(seg, "enroll" | "sign" | "booking" | "r" | "widget" | "confirm" | "manage" | "stream") {
            redact_next = true;
        }
        parts.push(seg);
    }
    let out = parts.join("/");
    if out.chars().count() > 160 {
        out.chars().take(160).collect()
    } else {
        out
    }
}

impl BlackboxRing {
    pub fn record(&self, company_id: Option<u64>, user_email: Option<&str>, method: &str, raw_path: &str, status: u16, duration_ms: u64) {
        let now = now_epoch_secs();
        let entry = ServerRingEntry {
            epoch_secs: now,
            ts: Utc::now().to_rfc3339(),
            company_id,
            user_email: user_email.map(str::to_owned),
            method: method.to_owned(),
            path: sanitize_request_path(raw_path),
            status,
            duration_ms,
        };
        if let Ok(mut g) = self.inner.lock() {
            let cutoff = now.saturating_sub(RING_WINDOW_SECS);
            while g.entries.front().is_some_and(|e| e.epoch_secs < cutoff) {
                g.entries.pop_front();
            }
            if g.entries.len() >= MAX_RING_ENTRIES {
                g.entries.pop_front();
            }
            for w in &mut g.watchers {
                let user_ok = w.scope_user.as_deref().is_none_or(|su| {
                    entry.user_email.as_deref().is_some_and(|eu| eu.eq_ignore_ascii_case(su))
                });
                if company_id == Some(w.company_id)
                    && user_ok
                    && now >= w.start_epoch
                    && now <= w.end_epoch
                    && w.captured.len() < MAX_WATCHER_ENTRIES
                {
                    w.captured.push(entry.clone());
                }
            }
            g.entries.push_back(entry);
            let stale_watcher = now.saturating_sub(RING_WINDOW_SECS * 2);
            g.watchers.retain(|w| w.end_epoch >= stale_watcher);
        }
    }

    #[must_use]
    pub fn snapshot_pre_window(&self, company_id: u64, at_epoch: i64, scope_user: Option<&str>) -> Vec<ServerRingEntry> {
        let start = at_epoch.saturating_sub(RING_WINDOW_SECS);
        self.inner.lock().map_or_else(
            |_| Vec::new(),
            |g| {
                g.entries
                    .iter()
                    .filter(|e| {
                        e.company_id == Some(company_id)
                            && e.epoch_secs >= start
                            && e.epoch_secs <= at_epoch
                            && scope_user.is_none_or(|su| {
                                e.user_email.as_deref().is_some_and(|eu| eu.eq_ignore_ascii_case(su))
                            })
                    })
                    .cloned()
                    .collect()
            },
        )
    }

    pub fn register_post_watcher(&self, report_id: u64, company_id: u64, start_epoch: i64, scope_user: Option<&str>) -> i64 {
        let end_epoch = start_epoch.saturating_add(RING_WINDOW_SECS);
        if let Ok(mut g) = self.inner.lock() {
            if g.watchers.len() >= MAX_POST_WATCHERS {
                g.watchers.remove(0);
            }
            g.watchers.push(PostWindowWatcher {
                report_id,
                company_id,
                scope_user: scope_user.map(str::to_owned),
                start_epoch,
                end_epoch,
                captured: Vec::new(),
            });
        }
        end_epoch
    }

    #[must_use]
    pub fn snapshot_post_window(&self, report_id: u64, company_id: u64) -> Option<Vec<ServerRingEntry>> {
        self.inner.lock().ok().and_then(|g| {
            g.watchers
                .iter()
                .find(|w| w.report_id == report_id && w.company_id == company_id)
                .map(|w| w.captured.clone())
        })
    }

    /// Drain all post-1h watchers whose observation window has expired (`now >= end_epoch`),
    /// returning `(company_id, report_id, captured_entries)` for one-shot SQLite persistence
    /// even if the browser tab was closed before the +1h window elapsed.
    #[must_use]
    pub fn drain_expired_watchers(&self) -> Vec<(u64, u64, Vec<ServerRingEntry>)> {
        let now = now_epoch_secs();
        let Ok(mut g) = self.inner.lock() else {
            return Vec::new();
        };
        let mut drained = Vec::new();
        let mut i = 0;
        while i < g.watchers.len() {
            if now >= g.watchers[i].end_epoch {
                let w = g.watchers.remove(i);
                drained.push((w.company_id, w.report_id, w.captured));
            } else {
                i += 1;
            }
        }
        drained
    }

    #[must_use]
    pub fn stats(&self, company_id: u64) -> BlackboxRingStats {
        let now = now_epoch_secs();
        self.inner.lock().map_or_else(
            |_| BlackboxRingStats {
                ram_only: true,
                ssd_writes_idle: 0,
                window_seconds: RING_WINDOW_SECS,
                entry_count: 0,
                max_entries: MAX_RING_ENTRIES,
                approx_ram_bytes: 0,
                oldest_ts: None,
                newest_ts: None,
                active_post_watchers: 0,
            },
            |g| {
                let mut entry_count = 0usize;
                let mut entry_bytes = 0usize;
                let mut oldest_ts: Option<String> = None;
                let mut newest_ts: Option<String> = None;
                for e in g.entries.iter().filter(|e| e.company_id == Some(company_id)) {
                    entry_count += 1;
                    entry_bytes += 64 + e.ts.len() + e.method.len() + e.path.len();
                    if oldest_ts.is_none() {
                        oldest_ts = Some(e.ts.clone());
                    }
                    newest_ts = Some(e.ts.clone());
                }
                let active_post_watchers = g
                    .watchers
                    .iter()
                    .filter(|w| w.company_id == company_id && w.end_epoch >= now)
                    .count();
                let watcher_bytes: usize = g
                    .watchers
                    .iter()
                    .filter(|w| w.company_id == company_id)
                    .map(|w| w.captured.len() * 112)
                    .sum();
                BlackboxRingStats {
                    ram_only: true,
                    ssd_writes_idle: 0,
                    window_seconds: RING_WINDOW_SECS,
                    entry_count,
                    max_entries: MAX_RING_ENTRIES,
                    approx_ram_bytes: entry_bytes + watcher_bytes,
                    oldest_ts,
                    newest_ts,
                    active_post_watchers,
                }
            },
        )
    }

    #[must_use]
    pub fn register_peer(
        &self,
        company_id: u64,
        user_email: String,
        role: String,
        device_label: String,
    ) -> PeerRegistrationGuard {
        let seq = NEXT_PEER_SEQ.fetch_add(1, Ordering::Relaxed);
        let peer_id = format!(
            "peer-{}-{}-{seq}",
            now_epoch_secs(),
            Utc::now().timestamp_subsec_nanos()
        );
        let peer = ConnectedPeer {
            peer_id: peer_id.clone(),
            company_id,
            user_email,
            role,
            device_label,
            connected_at: Utc::now().to_rfc3339(),
        };
        if let Ok(mut g) = self.inner.lock() {
            if g.peers.len() >= MAX_CONNECTED_PEERS
                && let Some(oldest_k) = g
                    .peers
                    .iter()
                    .min_by(|a, b| a.1.connected_at.cmp(&b.1.connected_at))
                    .map(|(k, _)| k.clone())
            {
                g.peers.remove(&oldest_k);
            }
            g.peers.insert(peer_id.clone(), peer);
        }
        PeerRegistrationGuard { ring: self.clone(), peer_id }
    }

    #[must_use]
    pub fn peers_for_company(&self, company_id: u64) -> Vec<ConnectedPeer> {
        self.inner.lock().map_or_else(
            |_| Vec::new(),
            |g| {
                let mut list: Vec<ConnectedPeer> = g
                    .peers
                    .values()
                    .filter(|p| p.company_id == company_id)
                    .cloned()
                    .collect();
                list.sort_by(|a, b| a.connected_at.cmp(&b.connected_at));
                list
            },
        )
    }
}

/// Lightweight Axum middleware recording sanitized HTTP request timing purely in RAM (0 SSD writes).
pub async fn blackbox_ring_layer(
    State(st): State<AppState>,
    req: Request<Body>,
    next: Next,
) -> Response {
    let method = req.method().as_str().to_owned();
    let path = req.uri().path().to_owned();
    let skip = path == "/up"
        || path == "/health"
        || path.starts_with("/assets/")
        || path == "/favicon.ico"
        || path == "/icon.svg"
        || path == "/api/v3/stream";
    let (company_id, user_email) = if !skip && (path.starts_with("/api/") || path.starts_with("/json/")) {
        crate::web::auth::resolve_session_from_headers(&st, req.headers())
            .map_or((None, None), |s| (Some(s.active_company_id), Some(s.user_email)))
    } else {
        (None, None)
    };
    let start = Instant::now();
    let resp = next.run(req).await;
    if !skip && company_id.is_some() {
        let ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
        let safe_method: String = method.chars().take(16).collect();
        st.blackbox_ring.record(company_id, user_email.as_deref(), &safe_method, &path, resp.status().as_u16(), ms);
    }
    resp
}

fn is_lan_or_tailscale(ip: Ipv4Addr) -> bool {
    let [a, b, c, d] = ip.octets();
    // Exclude Docker / container virtual bridge gateways (172.17-31.*.1) unless no other route exists
    let is_docker_bridge = a == 172 && (17..=31).contains(&b) && (d == 1 || c == 0);
    !ip.is_loopback()
        && !ip.is_unspecified()
        && !ip.is_broadcast()
        && !ip.is_multicast()
        && !is_docker_bridge
        && (a == 10
            || (a == 172 && b == 16)
            || (a == 192 && b == 168)
            || (a == 100 && (64..=127).contains(&b)))
}

/// Pure-stdlib LAN / Tailscale IPv4 discovery so users can join Statera from any computer on
/// the same local network with a 1-click URL or QR scan (zero extra crates, zero unsafe).
#[must_use]
pub fn discover_lan_ipv4s() -> Vec<String> {
    let mut found = BTreeSet::new();
    for probe in ["192.0.2.1:80", "10.255.255.1:80", "100.100.100.100:80"] {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0")
            && sock.connect(probe).is_ok()
            && let Ok(local) = sock.local_addr()
            && let IpAddr::V4(v4) = local.ip()
            && is_lan_or_tailscale(v4)
        {
            found.insert(v4.to_string());
        }
    }
    if let Ok(raw) = std::fs::read_to_string("/proc/net/fib_trie") {
        let lines: Vec<&str> = raw.lines().collect();
        for (idx, line) in lines.iter().enumerate() {
            if line.contains("/32 host LOCAL") && idx > 0 {
                let candidate = lines[idx - 1].trim().trim_start_matches("|-- ").trim_start_matches("+-- ");
                if let Ok(v4) = candidate.parse::<Ipv4Addr>()
                    && is_lan_or_tailscale(v4)
                {
                    found.insert(v4.to_string());
                }
            }
        }
    }
    found.into_iter().collect()
}
