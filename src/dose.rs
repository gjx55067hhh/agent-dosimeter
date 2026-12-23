//! Session dose check (F3): open-items volume, commit generations and
//! orchestration rounds -> normal / warning / propose renewal.

use std::sync::OnceLock;

use regex::Regex;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DoseVerdict {
    Normal,
    Warning,
    ProposeRenewal,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DoseReport {
    pub bytes: usize,
    pub lines: usize,
    pub hash_generations: usize,
    pub orchestration_entries: usize,
    pub dose_score: u64,
    /// Alias kept for callers that used `score`.
    pub score: u64,
    pub verdict: DoseVerdict,
    pub note: &'static str,
}

fn hash_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b[0-9a-f]{7}\b").expect("static regex"))
}

pub fn dose_check(text: &str, marker: &str) -> DoseReport {
    dose_check_with(text, marker, 5, 8)
}

pub fn dose_check_with(text: &str, marker: &str, warn: u64, renew: u64) -> DoseReport {
    let bytes = text.len();
    let hashes: std::collections::BTreeSet<&str> =
        hash_re().find_iter(text).map(|m| m.as_str()).collect();
    let rounds = if marker.is_empty() {
        0
    } else {
        text.matches(marker).count()
    };
    let score = (bytes / 10240) as u64 + (hashes.len() / 5) as u64 + (rounds / 3) as u64;
    let verdict = if score >= renew {
        DoseVerdict::ProposeRenewal
    } else if score >= warn {
        DoseVerdict::Warning
    } else {
        DoseVerdict::Normal
    };
    DoseReport {
        bytes,
        lines: text.matches('\n').count(),
        hash_generations: hashes.len(),
        orchestration_entries: rounds,
        dose_score: score,
        score,
        verdict,
        note: "proposal only: renewal is never performed automatically",
    }
}
