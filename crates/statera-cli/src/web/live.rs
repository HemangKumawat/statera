//! Tenant-scoped live event ring buffer (`LiveEvent`, `LiveEventLog`) backing `/api/v3/stream` (SSE)
//! and `/api/v3/events`.

use std::collections::VecDeque;

#[derive(Debug, Clone, serde::Serialize)]
pub struct LiveEvent {
    pub seq: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub company_id: Option<u64>,
    pub topic: String,
    pub summary: String,
    pub ts: String,
}

#[derive(Debug, Default)]
pub struct LiveEventLog {
    pub seq: u64,
    pub recent: VecDeque<LiveEvent>,
}

impl LiveEventLog {
    pub fn push(&mut self, company_id: Option<u64>, topic: &str, summary: &str) -> LiveEvent {
        self.seq = self.seq.saturating_add(1);
        let ts_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let ev = LiveEvent {
            seq: self.seq,
            company_id,
            topic: topic.to_owned(),
            summary: summary.to_owned(),
            ts: ts_secs.to_string(),
        };
        self.recent.push_back(ev.clone());
        while self.recent.len() > 80 {
            let _ = self.recent.pop_front();
        }
        ev
    }

    pub fn since(&self, since: u64) -> (u64, Vec<LiveEvent>) {
        let items = self
            .recent
            .iter()
            .filter(|e| e.seq > since)
            .cloned()
            .collect();
        (self.seq, items)
    }

    pub fn since_for(
        &self,
        since: u64,
        company_id: u64,
        allow_global: bool,
    ) -> (u64, Vec<LiveEvent>) {
        let items = self
            .recent
            .iter()
            .filter(|e| {
                e.seq > since
                    && match e.company_id {
                        Some(c) => c == company_id,
                        None => allow_global,
                    }
            })
            .cloned()
            .collect();
        (self.seq, items)
    }
}
