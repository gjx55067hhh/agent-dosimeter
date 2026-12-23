//! Defensive-health verdict (F5).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HealthInput {
    #[serde(default)]
    pub session: String,
    pub mean_reply_len: f64,
    /// Fraction (0–1) or percentage (1–100). Values > 1 are read as percentages.
    pub short_reply_share: f64,
    pub handoff_user_ratio: f64,
    pub tools_per_turn: f64,
    #[serde(default)]
    pub mean_latency_s: Option<f64>,
    #[serde(default)]
    pub fast_reply_share: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthVerdict {
    Healthy,
    Watch,
    DefensiveRisk,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HealthReport {
    pub session: String,
    pub verdict: HealthVerdict,
    pub signals: Vec<String>,
}

fn pct(v: f64) -> f64 {
    if v > 1.0 { v } else { v * 100.0 }
}

pub fn defensive_health(h: &HealthInput) -> HealthReport {
    let short = pct(h.short_reply_share);
    let mut signals = Vec::new();
    let mut risk = false;
    if h.mean_reply_len < 250.0 {
        risk = true;
        signals.push(format!("mean reply length {} < 250", h.mean_reply_len));
    }
    if h.mean_reply_len < 400.0 && short > 35.0 && h.handoff_user_ratio > 10.0 {
        risk = true;
        signals.push(format!(
            "mean {} < 400 and short share {short}% > 35% and handoff/user ratio {} > 10",
            h.mean_reply_len, h.handoff_user_ratio
        ));
    }
    if h.tools_per_turn < 0.3 {
        risk = true;
        signals.push(format!(
            "tool calls per turn {} < 0.3 (hard signal)",
            h.tools_per_turn
        ));
    }
    let mut watch = false;
    if h.tools_per_turn < 1.0 && h.tools_per_turn >= 0.3 {
        watch = true;
        signals.push(format!(
            "tool calls per turn {} < 1.0 (observe)",
            h.tools_per_turn
        ));
    }
    if h.handoff_user_ratio > 10.0 {
        watch = true;
        signals.push(format!(
            "handoff/user ratio {} > 10 (handoff pressure)",
            h.handoff_user_ratio
        ));
    }
    let verdict = if risk {
        HealthVerdict::DefensiveRisk
    } else if watch {
        HealthVerdict::Watch
    } else {
        HealthVerdict::Healthy
    };
    HealthReport {
        session: h.session.clone(),
        verdict,
        signals,
    }
}
