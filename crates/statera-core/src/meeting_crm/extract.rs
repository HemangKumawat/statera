//! Deterministic offline transcript parser, two-way promise extractor, call scorecard & FTS5 chunker.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use super::{clamp_scorecard, detect_private_session};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptTurn {
    pub speaker: String,
    pub text: String,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractedParticipant {
    pub display_name: String,
    pub role: String,
    pub talk_pct: u8,
    pub utterances: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractedPromise {
    pub direction: String,
    pub owner_name: String,
    pub text: String,
    pub due_hint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractedScorecard {
    pub overall: u8,
    pub price_discussed: bool,
    pub next_step_locked: bool,
    pub next_step_date: String,
    pub talk_ratio_self_pct: u8,
    pub hesitations: Vec<String>,
    pub coaching: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractedMeetingIntel {
    pub summary: String,
    pub decisions: Vec<String>,
    pub topics: Vec<String>,
    pub participants: Vec<ExtractedParticipant>,
    pub promises: Vec<ExtractedPromise>,
    pub scorecard: ExtractedScorecard,
    pub auto_private: bool,
    pub chunks: Vec<String>,
}

/// Normalize `WebVTT`, SRT, Wispr Flow notes, or `Speaker: text` transcripts into structured turns.
#[must_use]
pub fn parse_transcript_turns(raw: &str) -> Vec<TranscriptTurn> {
    let mut turns = Vec::new();
    let mut current_ts = String::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("WEBVTT")
            || trimmed.chars().all(|c| c.is_ascii_digit())
        {
            continue;
        }
        if trimmed.contains("-->") {
            trimmed
                .split("-->")
                .next()
                .unwrap_or("")
                .trim()
                .clone_into(&mut current_ts);
            continue;
        }
        let cleaned = strip_bracket_timestamp(trimmed, &mut current_ts);
        if let Some((speaker, body)) = split_vtt_voice_tag(&cleaned).or_else(|| split_speaker_colon(&cleaned)) {
            if !body.is_empty() {
                turns.push(TranscriptTurn {
                    speaker,
                    text: body,
                    timestamp: current_ts.clone(),
                });
            }
        } else if !cleaned.is_empty() {
            turns.push(TranscriptTurn {
                speaker: "Notes".to_owned(),
                text: cleaned,
                timestamp: current_ts.clone(),
            });
        }
    }
    turns
}

fn strip_bracket_timestamp(line: &str, ts_out: &mut String) -> String {
    if let Some(rest) = line.strip_prefix('[')
        && let Some((ts, after)) = rest.split_once(']')
        && ts.len() <= 16
        && ts.chars().all(|c| c.is_ascii_digit() || matches!(c, ':' | '.' | ','))
    {
        ts.clone_into(ts_out);
        return after.trim().to_owned();
    }
    line.to_owned()
}

fn split_vtt_voice_tag(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix("<v ")?;
    let (speaker, after) = rest.split_once('>')?;
    let body = after.replace("</v>", "").trim().to_owned();
    Some((speaker.trim().to_owned(), body))
}

fn split_speaker_colon(line: &str) -> Option<(String, String)> {
    let (left, right) = line.split_once(':')?;
    let sp = left.trim();
    if sp.is_empty() || sp.len() > 42 || sp.contains("http") || sp.split_whitespace().count() > 4 {
        return None;
    }
    if !sp.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '.' | '_' | '\'')) {
        return None;
    }
    Some((sp.to_owned(), right.trim().to_owned()))
}

fn is_self_speaker(speaker: &str, self_name: &str) -> bool {
    let sp = speaker.trim().to_ascii_lowercase();
    if matches!(sp.as_str(), "me" | "you" | "host" | "self" | "ich") {
        return true;
    }
    let sn = self_name.trim().to_ascii_lowercase();
    if sn.is_empty() {
        return false;
    }
    let first = sn.split_whitespace().next().unwrap_or("");
    sp == sn || (!first.is_empty() && sp == first)
}

fn extract_due_hint(low: &str) -> String {
    for token in low.split(|c: char| !c.is_ascii_alphanumeric() && c != '-') {
        if token.len() == 10
            && token.as_bytes()[4] == b'-'
            && token.as_bytes()[7] == b'-'
            && token.chars().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
        {
            return token.to_owned();
        }
    }
    for kw in [
        "tomorrow", "today", "eod", "monday", "tuesday", "wednesday", "thursday", "friday",
        "next week", "morgen", "heute", "freitag", "montag",
    ] {
        if low.contains(kw) {
            return kw.to_owned();
        }
    }
    String::new()
}

/// Deterministic offline transcript intelligence extractor (instant, $0, zero external cloud).
#[must_use]
pub fn extract_meeting_intelligence(
    title: &str,
    transcript: &str,
    self_name: &str,
    explicit_tags: &[String],
) -> ExtractedMeetingIntel {
    let turns = parse_transcript_turns(transcript);
    let mut speaker_words: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut total_words = 0_usize;
    let mut self_words = 0_usize;
    let mut decisions = Vec::new();
    let mut promises = Vec::new();
    let mut hesitations = Vec::new();
    let mut price_discussed = false;
    let mut next_step_locked = false;
    let mut next_step_date = String::new();
    let mut summary_picks = Vec::new();

    for turn in &turns {
        let wc = turn.text.split_whitespace().count().max(1);
        total_words = total_words.saturating_add(wc);
        let self_turn = is_self_speaker(&turn.speaker, self_name);
        if self_turn {
            self_words = self_words.saturating_add(wc);
        }
        if !turn.speaker.eq_ignore_ascii_case("Notes") {
            let entry = speaker_words.entry(turn.speaker.clone()).or_insert((0, 0));
            entry.0 = entry.0.saturating_add(wc);
            entry.1 = entry.1.saturating_add(1);
        }

        let low = turn.text.to_ascii_lowercase();
        let due_hint = extract_due_hint(&low);

        if contains_any(&low, &["€", "$", "eur", "usd", "price", "pricing", "budget", "quote", "cost", "angebot", "preis", "fee"]) {
            price_discussed = true;
        }
        if contains_any(&low, &["next step", "follow up", "follow-up", "calendar", "invite", "scheduled", "nächster schritt", "termin"]) {
            next_step_locked = true;
            if next_step_date.is_empty() && !due_hint.is_empty() {
                next_step_date.clone_from(&due_hint);
            }
        }
        if contains_any(&low, &["decided", "agreed", "confirmed", "approved", "go ahead", "go with", "beschlossen", "vereinbart"])
            && decisions.len() < 8
        {
            decisions.push(truncate_clean(&turn.text, 180));
        }
        if contains_any(&low, &["concern", "worried", "expensive", "too much", "not sure", "need to check", "hesitat", "bedenken", "zu teuer"])
            && hesitations.len() < 6
        {
            hesitations.push(truncate_clean(&turn.text, 160));
        }

        let has_first_person = contains_any(
            &low,
            &["i'll ", "i will ", "we'll ", "we will ", "let me send", "i'm sending", "ich werde ", "ich schicke ", "wir senden "],
        );
        let has_third_person = contains_any(
            &low,
            &[" will send", " will share", " will review", " will confirm", " will prepare"],
        );
        if has_first_person && promises.len() < 16 {
            let dir = if self_turn { "i_owe" } else { "they_owe" };
            promises.push(ExtractedPromise {
                direction: dir.to_owned(),
                owner_name: if self_turn && !self_name.trim().is_empty() {
                    self_name.trim().to_owned()
                } else {
                    turn.speaker.clone()
                },
                text: truncate_clean(&turn.text, 200),
                due_hint,
            });
        } else if has_third_person && promises.len() < 16 {
            promises.push(ExtractedPromise {
                direction: "they_owe".to_owned(),
                owner_name: turn.speaker.clone(),
                text: truncate_clean(&turn.text, 200),
                due_hint,
            });
        }

        if summary_picks.len() < 3
            && (turn.text.len() >= 32
                || contains_any(&low, &["decided", "agreed", "price", "quote", "next step", "proposal", "contract", "angebot"]))
        {
            summary_picks.push(format!("{}: {}", turn.speaker, truncate_clean(&turn.text, 150)));
        }
    }

    if summary_picks.is_empty() {
        for turn in turns.iter().take(2) {
            summary_picks.push(truncate_clean(&turn.text, 150));
        }
    }
    let summary = if summary_picks.is_empty() {
        format!("Meeting notes recorded for {title}.")
    } else {
        summary_picks.join(" ")
    };

    let participants: Vec<ExtractedParticipant> = speaker_words
        .into_iter()
        .map(|(display_name, (wc, utterances))| {
            let pct = wc
                .saturating_mul(100)
                .checked_div(total_words)
                .and_then(|v| u8::try_from(v.min(100)).ok())
                .unwrap_or(0);
            let role = if is_self_speaker(&display_name, self_name) { "self" } else { "attendee" };
            ExtractedParticipant { display_name, role: role.to_owned(), talk_pct: pct, utterances }
        })
        .collect();

    let talk_ratio_self_pct = self_words
        .saturating_mul(100)
        .checked_div(total_words)
        .and_then(|v| u8::try_from(v.min(100)).ok())
        .unwrap_or(0);

    let mut score = 6_i64;
    if next_step_locked { score += 1; }
    if price_discussed { score += 1; }
    if (20..=55).contains(&talk_ratio_self_pct) { score += 1; }
    if !decisions.is_empty() { score += 1; }
    if talk_ratio_self_pct > 70 { score -= 1; }
    if hesitations.len() >= 2 && !next_step_locked { score -= 1; }
    let overall = clamp_scorecard(score);

    let coaching = if !next_step_locked {
        "Lock a dated next step before ending the call so momentum does not stall.".to_owned()
    } else if talk_ratio_self_pct > 65 {
        format!("You spoke {talk_ratio_self_pct}% of the call. Leave more room for open discovery questions.")
    } else if !hesitations.is_empty() {
        "Address the buyer hesitation surfaced on the call directly in your follow-up recap.".to_owned()
    } else if price_discussed {
        "Strong call: pricing surfaced and a concrete next step is locked.".to_owned()
    } else {
        "Clear conversation and commitments captured. Introduce budget range on the next call.".to_owned()
    };

    ExtractedMeetingIntel {
        summary,
        decisions,
        topics: extract_top_topics(title, transcript),
        participants,
        promises,
        scorecard: ExtractedScorecard {
            overall,
            price_discussed,
            next_step_locked,
            next_step_date,
            talk_ratio_self_pct,
            hesitations,
            coaching,
        },
        auto_private: detect_private_session(title, explicit_tags),
        chunks: chunk_transcript(transcript, 800),
    }
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

fn truncate_clean(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_owned();
    }
    let mut out: String = trimmed.chars().take(max_chars.saturating_sub(3)).collect();
    out.push_str("...");
    out
}

fn extract_top_topics(title: &str, transcript: &str) -> Vec<String> {
    const STOP: &[&str] = &[
        "about", "after", "again", "could", "every", "first", "great", "hello", "maybe", "notes",
        "other", "really", "right", "should", "speaker", "thanks", "thank", "their", "there",
        "these", "think", "those", "today", "tomorrow", "where", "which", "while", "would", "going",
        "haben", "heute", "morgen", "nicht", "schon", "sehr", "über", "werden", "wieder",
    ];
    let mut freq: HashMap<String, usize> = HashMap::new();
    for word in title.split(|c: char| !c.is_alphanumeric()).chain(transcript.split(|c: char| !c.is_alphanumeric())) {
        let low = word.to_ascii_lowercase();
        if low.len() >= 5 && !low.chars().all(|c| c.is_ascii_digit()) && !STOP.contains(&low.as_str()) {
            *freq.entry(low).or_insert(0) += 1;
        }
    }
    let mut ranked: Vec<(String, usize)> = freq.into_iter().filter(|(_, c)| *c >= 2).collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ranked.into_iter().take(6).map(|(w, _)| w).collect()
}

/// Split transcript into ~`max_chars` chunks for SQLite FTS5 indexing and grounded citations.
#[must_use]
pub fn chunk_transcript(transcript: &str, max_chars: usize) -> Vec<String> {
    let limit = max_chars.max(200);
    let mut chunks = Vec::new();
    let mut buf = String::new();
    for line in transcript.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if t.chars().count() > limit {
            if !buf.is_empty() {
                chunks.push(std::mem::take(&mut buf));
            }
            let mut cur_slice = String::new();
            let mut cur_len = 0_usize;
            for word in t.split_whitespace() {
                let wl = word.chars().count();
                if cur_len > 0 && cur_len.saturating_add(wl).saturating_add(1) > limit {
                    chunks.push(std::mem::take(&mut cur_slice));
                    cur_len = 0;
                }
                if cur_len > 0 {
                    cur_slice.push(' ');
                    cur_len += 1;
                }
                if wl > limit {
                    let mut chars = word.chars();
                    loop {
                        let part: String = chars.by_ref().take(limit).collect();
                        if part.is_empty() {
                            break;
                        }
                        chunks.push(part);
                    }
                } else {
                    cur_slice.push_str(word);
                    cur_len += wl;
                }
            }
            if !cur_slice.is_empty() {
                chunks.push(cur_slice);
            }
            continue;
        }
        if !buf.is_empty() && buf.chars().count().saturating_add(t.chars().count()).saturating_add(1) > limit {
            chunks.push(std::mem::take(&mut buf));
        }
        if !buf.is_empty() {
            buf.push('\n');
        }
        buf.push_str(t);
    }
    if !buf.is_empty() {
        chunks.push(buf);
    }
    chunks
}
