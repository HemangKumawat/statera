//! Adaptive Aspect-Level Sentiment Tracking (Restaurants/Hospitality, NGO, University & General)
//! and Consolidated External Web Presence / Reach classification.
//!
//! Pure deterministic bilingual (DE + EN) aspect polarity engine (0 ms, $0 API cost, zero
//! floating-point drift) that ALSO accepts agent-enriched aspect scores over MCP.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct AspectDefinition {
    pub key: &'static str,
    pub label: &'static str,
    pub keywords: &'static [&'static str],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AspectHit {
    pub aspect: String,
    pub label: String,
    /// Polarity in `-100..=100` integer scale (`+100` strongly positive, `-100` strongly negative).
    pub score: i32,
    pub excerpt: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentimentAnalysis {
    /// Overall polarity `-100..=100`.
    pub overall_score: i32,
    /// `"positive"` | `"mixed"` | `"negative"`.
    pub sentiment_label: String,
    pub aspects: Vec<AspectHit>,
    pub urgent_flags: Vec<String>,
}

pub const RESTAURANT_ASPECTS: &[AspectDefinition] = &[
    AspectDefinition {
        key: "food_quality",
        label: "Food & Taste",
        keywords: &[
            "food", "dish", "meal", "steak", "pasta", "curry", "soup", "salad", "taste", "fresh",
            "delicious", "bland", "salty", "overcooked", "essen", "gericht", "lecker", "frisch",
            "geschmack", "küche", "kueche", "versalzen", "kalt", "warm", "menu", "speise",
        ],
    },
    AspectDefinition {
        key: "service_speed",
        label: "Service Speed & Wait",
        keywords: &[
            "wait", "waited", "slow", "fast", "quick", "prompt", "minutes", "delay", "warten",
            "wartezeit", "langsam", "schnell", "dauerte", "ewig", "flott", "tempo",
        ],
    },
    AspectDefinition {
        key: "staff_warmth",
        label: "Staff & Hospitality",
        keywords: &[
            "staff", "waiter", "waitress", "server", "host", "friendly", "rude", "attentive",
            "welcoming", "kellner", "bedienung", "personal", "freundlich", "unfreundlich",
            "aufmerksam", "herzlich", "service",
        ],
    },
    AspectDefinition {
        key: "ambiance",
        label: "Ambiance & Cleanliness",
        keywords: &[
            "ambiance", "atmosphere", "view", "lake", "terrace", "clean", "dirty", "loud", "cozy",
            "ambiente", "aussicht", "terrasse", "see", "sauber", "schmutzig", "gemütlich",
            "gemuetlich", "laut", "atmosphäre", "atmosphaere", "location",
        ],
    },
    AspectDefinition {
        key: "value_price",
        label: "Price & Value",
        keywords: &[
            "price", "expensive", "overpriced", "cheap", "value", "worth", "portion", "bill",
            "preis", "teuer", "überteuert", "ueberteuert", "preis-leistung", "portionen", "rechnung",
        ],
    },
    AspectDefinition {
        key: "delivery_pack",
        label: "Delivery & Packaging",
        keywords: &[
            "delivery", "driver", "packaging", "spilled", "lieferung", "lieferando", "wolt",
            "uber", "verpackung", "fahrer", "ausgelaufen", "warm angekommen", "kalt angekommen",
        ],
    },
    AspectDefinition {
        key: "events_banquet",
        label: "Banquet & Events",
        keywords: &[
            "wedding", "banquet", "event", "hall", "party", "conference", "buffet", "hochzeit",
            "feier", "saal", "bankett", "veranstaltung", "tagung", "organisation", "raum",
        ],
    },
    AspectDefinition {
        key: "drinks_bar",
        label: "Drinks & Wine",
        keywords: &[
            "wine", "beer", "cocktail", "drinks", "coffee", "espresso", "bar", "wein", "bier",
            "getränke", "getraenke", "kaffee",
        ],
    },
];

pub const NGO_ASPECTS: &[AspectDefinition] = &[
    AspectDefinition {
        key: "program_clarity",
        label: "Program & Teaching",
        keywords: &["course", "workshop", "session", "teacher", "kurs", "lehrer", "inhalt", "meditation"],
    },
    AspectDefinition {
        key: "organization",
        label: "Organization & Registration",
        keywords: &["registration", "schedule", "organized", "anmeldung", "organisation", "ablauf", "kommunikation"],
    },
    AspectDefinition {
        key: "venue_comfort",
        label: "Venue & Space",
        keywords: &["hall", "room", "space", "clean", "raum", "saal", "sauber", "ruhig", "location"],
    },
    AspectDefinition {
        key: "community_warmth",
        label: "Community & Volunteers",
        keywords: &["volunteer", "warm", "welcome", "team", "community", "herzlich", "freundlich", "helfer"],
    },
];

pub const UNIVERSITY_ASPECTS: &[AspectDefinition] = &[
    AspectDefinition {
        key: "lab_equipment",
        label: "Lab & Instruments",
        keywords: &["microscope", "instrument", "lab", "equipment", "gerät", "geraet", "labor", "calibration"],
    },
    AspectDefinition {
        key: "supervision",
        label: "Supervision & Support",
        keywords: &["advisor", "staff", "help", "support", "betreuung", "hiwi", "professor", "response"],
    },
    AspectDefinition {
        key: "scheduling",
        label: "Booking & Access",
        keywords: &["booking", "slot", "access", "conflict", "buchung", "termin", "zugang", "wait"],
    },
    AspectDefinition {
        key: "documentation",
        label: "Docs & Safety",
        keywords: &["docs", "manual", "safety", "protocol", "anleitung", "sicherheit", "protokoll"],
    },
];

pub const GENERAL_ASPECTS: &[AspectDefinition] = &[
    AspectDefinition {
        key: "product_quality",
        label: "Quality",
        keywords: &["quality", "great", "broken", "defect", "qualität", "qualitaet", "super", "defekt"],
    },
    AspectDefinition {
        key: "support_speed",
        label: "Response & Support",
        keywords: &["support", "reply", "fast", "slow", "antwort", "schnell", "langsam", "hilfe"],
    },
    AspectDefinition {
        key: "reliability",
        label: "Reliability",
        keywords: &["reliable", "on time", "punctual", "zuverlässig", "zuverlaessig", "pünktlich", "delay"],
    },
    AspectDefinition {
        key: "value_price",
        label: "Price & Value",
        keywords: &["price", "value", "fair", "expensive", "preis", "teuer", "fair", "worth"],
    },
];

const POSITIVE_WORDS: &[&str] = &[
    "great", "amazing", "excellent", "fantastic", "wonderful", "delicious", "fresh", "friendly",
    "attentive", "warm", "fast", "quick", "clean", "cozy", "perfect", "best", "loved", "super",
    "recommend", "fair", "smooth", "beautiful", "lecker", "hervorragend", "ausgezeichnet",
    "freundlich", "herzlich", "aufmerksam", "schnell", "flott", "frisch", "sauber", "gemütlich",
    "gemuetlich", "perfekt", "empfehlen", "wunderbar", "klasse", "top", "traumhaft", "toll",
];

const NEGATIVE_WORDS: &[&str] = &[
    "bad", "terrible", "awful", "horrible", "slow", "cold", "rude", "dirty", "overpriced",
    "expensive", "bland", "salty", "overcooked", "wait", "waited", "delay", "spilled", "missing",
    "wrong", "loud", "disappointing", "never again", "schlecht", "langsam", "kalt", "unfreundlich",
    "schmutzig", "teuer", "überteuert", "ueberteuert", "versalzen", "ewig", "enttäuschend",
    "enttaeuschend", "ausgelaufen", "fehlt", "falsch", "laut", "unorganisiert", "nie wieder",
];

const URGENT_MARKERS: &[(&str, &str)] = &[
    ("food poisoning", "food_safety"),
    ("lebensmittelvergiftung", "food_safety"),
    ("raw chicken", "food_safety"),
    ("roh", "food_safety"),
    ("hair in", "hygiene"),
    ("haar im", "hygiene"),
    ("dirty", "hygiene"),
    ("schmutzig", "hygiene"),
    ("double charged", "billing_dispute"),
    ("doppelt abgebucht", "billing_dispute"),
    ("allergy", "allergen_risk"),
    ("allergie", "allergen_risk"),
];

#[must_use]
pub fn aspects_for_preset(preset: &str) -> &'static [AspectDefinition] {
    match preset.trim().to_ascii_lowercase().as_str() {
        "ngo" | "ngo-verein-de" | "verein" => NGO_ASPECTS,
        "university" | "university-lab-de" | "lab" => UNIVERSITY_ASPECTS,
        "general" | "agency" | "agency-crm" | "retail" | "services" => GENERAL_ASPECTS,
        _ => RESTAURANT_ASPECTS,
    }
}

/// Match `needle` inside `haystack_lower` strictly on Unicode word boundaries so `"roh"`
/// never false-matches inside `"froh"` or `"strom"`.
fn contains_word_boundary(haystack_lower: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    haystack_lower.match_indices(needle).any(|(pos, matched)| {
        let before_ok = haystack_lower[..pos]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let after_ok = haystack_lower[pos + matched.len()..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric());
        before_ok && after_ok
    })
}

fn score_clause(clause_lower: &str, base_from_rating: i32) -> i32 {
    let mut pos: i32 = 0;
    let mut neg: i32 = 0;
    for w in POSITIVE_WORDS {
        if contains_word_boundary(clause_lower, w) {
            pos += 1;
        }
    }
    for w in NEGATIVE_WORDS {
        if contains_word_boundary(clause_lower, w) {
            neg += 1;
        }
    }
    if pos == 0 && neg == 0 {
        return base_from_rating;
    }
    let raw = (pos - neg) * 45 + (base_from_rating / 3);
    raw.clamp(-100, 100)
}

/// Analyze a review into overall polarity (`-100..=100`), label, matched domain aspects, and
/// urgent safety/billing flags using zero-cost deterministic DE+EN lexical cues + star rating.
#[must_use]
pub fn analyze_review_sentiment(
    text: &str,
    rating_tenths: u16,
    preset: &str,
) -> SentimentAnalysis {
    // rating_tenths == 0 indicates an unrated social comment -> text-only polarity (base 0).
    let rating_base = if rating_tenths == 0 {
        0
    } else {
        let clamped_rating = i32::from(rating_tenths.clamp(10, 50));
        // 5.0★ (50) -> +100, 3.0★ (30) -> 0, 1.0★ (10) -> -100
        (clamped_rating - 30) * 5
    };
    let lower = text.to_lowercase();
    let clauses: Vec<&str> = text
        .split(['.', '!', '?', ';', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let clauses_ref = if clauses.is_empty() { vec![text.trim()] } else { clauses };

    let mut aspects = Vec::new();
    for def in aspects_for_preset(preset) {
        let mut matched_scores: Vec<i32> = Vec::new();
        let mut best_excerpt = String::new();
        for cl in &clauses_ref {
            let cl_low = cl.to_lowercase();
            if def.keywords.iter().any(|kw| contains_word_boundary(&cl_low, kw)) {
                matched_scores.push(score_clause(&cl_low, rating_base));
                if best_excerpt.is_empty() {
                    best_excerpt = cl.chars().take(120).collect();
                }
            }
        }
        if !matched_scores.is_empty() {
            let sum: i32 = matched_scores.iter().sum();
            let count = i32::try_from(matched_scores.len()).unwrap_or(1);
            aspects.push(AspectHit {
                aspect: def.key.to_owned(),
                label: def.label.to_owned(),
                score: (sum / count).clamp(-100, 100),
                excerpt: best_excerpt,
            });
        }
    }

    let text_score = score_clause(&lower, rating_base);
    let overall_score = if aspects.is_empty() {
        ((rating_base * 2 + text_score) / 3).clamp(-100, 100)
    } else {
        let aspect_avg: i32 = aspects.iter().map(|a| a.score).sum::<i32>()
            / i32::try_from(aspects.len()).unwrap_or(1);
        ((rating_base + aspect_avg * 2) / 3).clamp(-100, 100)
    };

    let sentiment_label = if overall_score >= 25 {
        "positive"
    } else if overall_score <= -20 {
        "negative"
    } else {
        "mixed"
    }
    .to_owned();

    let mut urgent_flags = Vec::new();
    for (needle, flag) in URGENT_MARKERS {
        if contains_word_boundary(&lower, needle) && !urgent_flags.iter().any(|f| f == flag) {
            urgent_flags.push((*flag).to_owned());
        }
    }

    SentimentAnalysis {
        overall_score,
        sentiment_label,
        aspects,
        urgent_flags,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restaurant_bilingual_aspect_sentiment_separates_praise_and_complaint() {
        let res = analyze_review_sentiment(
            "Das Essen war super lecker und frisch, tolle Aussicht am See! Leider war die Wartezeit ewig langsam.",
            40,
            "hospitality",
        );
        let food = res.aspects.iter().find(|a| a.aspect == "food_quality").expect("food");
        let speed = res.aspects.iter().find(|a| a.aspect == "service_speed").expect("speed");
        assert!(food.score > 40, "expected positive food score, got {}", food.score);
        assert!(speed.score < 0, "expected negative wait-time score, got {}", speed.score);
    }

    #[test]
    fn urgent_markers_detect_hygiene_and_billing() {
        let res = analyze_review_sentiment(
            "Found a hair in my soup and was double charged on the bill.",
            10,
            "hospitality",
        );
        assert_eq!(res.sentiment_label, "negative");
        assert!(res.urgent_flags.iter().any(|f| f == "hygiene"));
        assert!(res.urgent_flags.iter().any(|f| f == "billing_dispute"));
    }

    #[test]
    fn word_boundaries_prevent_froh_matching_roh() {
        let ok = analyze_review_sentiment("Wir sind sehr froh ueber den wunderbaren Service!", 50, "hospitality");
        assert!(ok.urgent_flags.is_empty(), "froh must NOT trigger food_safety via 'roh': {:?}", ok.urgent_flags);
        let bad = analyze_review_sentiment("Das Haehnchen war innen noch roh!", 10, "hospitality");
        assert!(bad.urgent_flags.iter().any(|f| f == "food_safety"));
    }
}
