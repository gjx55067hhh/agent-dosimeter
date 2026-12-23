//! Context composition score (F4), 0–100 over seven dimensions.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContextItem {
    pub kind: String,
    #[serde(default)]
    pub text: String,
    /// Optional explicit character count when the text itself is not exported.
    #[serde(default)]
    pub chars: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContextSnapshot {
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub summary_chars: usize,
    #[serde(default)]
    pub compactions: u64,
    #[serde(default)]
    pub items: Vec<ContextItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Band {
    Clean,
    Usable,
    Dirty,
    DefensiveRisk,
    Dumb,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Dimension {
    pub name: &'static str,
    pub value: f64,
    pub max_points: f64,
    pub points: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ScoreReport {
    pub session: Option<String>,
    pub window_chars: usize,
    pub live_chars: usize,
    pub score: f64,
    pub band: Band,
    pub dimensions: Vec<Dimension>,
    pub shares: std::collections::BTreeMap<&'static str, f64>,
    pub note: &'static str,
    /// Entry kinds that were not recognised; empty when every kind is known.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unknown_kinds: Vec<String>,
}

/// Points for a metric where lower is better.
pub fn interp_lower_better(v: f64, full: f64, zero: f64, pts: f64) -> f64 {
    if v <= full {
        pts
    } else if v >= zero {
        0.0
    } else {
        pts * (zero - v) / (zero - full)
    }
}

/// Points for a metric where higher is better.
pub fn interp_higher_better(v: f64, full: f64, zero: f64, pts: f64) -> f64 {
    if v >= full {
        pts
    } else if v <= zero {
        0.0
    } else {
        pts * (v - zero) / (full - zero)
    }
}

pub fn band(score: f64) -> Band {
    if score >= 80.0 {
        Band::Clean
    } else if score >= 65.0 {
        Band::Usable
    } else if score >= 50.0 {
        Band::Dirty
    } else if score >= 35.0 {
        Band::DefensiveRisk
    } else {
        Band::Dumb
    }
}

fn norm_kind(k: &str) -> Option<&'static str> {
    match k.trim().to_ascii_lowercase().as_str() {
        "user" | "human" => Some("user"),
        "assistant" | "model" | "ai" => Some("assistant"),
        "tool" | "tool_result" | "tool_receipt" | "function" => Some("tool"),
        "handoff" | "worker" | "subagent" => Some("handoff"),
        "injection" | "injection_change" | "context_update" => Some("injection"),
        "developer" | "system" | "developer_misc" => Some("developer"),
        "other" => Some("other"),
        _ => None,
    }
}

const SHORT_ACK_CHARS: usize = 150;

pub fn composition_score(s: &ContextSnapshot) -> Result<ScoreReport, String> {
    if s.items.is_empty() {
        return Err("snapshot has no items".into());
    }
    let mut window = 0usize;
    let mut by_kind: std::collections::BTreeMap<&'static str, usize> = Default::default();
    let mut signal = 0usize;
    let mut assistant_n = 0usize;
    let mut assistant_short = 0usize;
    let mut seen: std::collections::HashMap<&str, usize> = Default::default();
    let mut dup = 0usize;
    let mut unknown_kinds: Vec<String> = Vec::new();
    for it in &s.items {
        let n = it.chars.unwrap_or_else(|| it.text.chars().count());
        window += n;
        let k = match norm_kind(&it.kind) {
            Some(k) => k,
            None => {
                let raw = it.kind.trim().to_string();
                if !raw.is_empty() && !unknown_kinds.iter().any(|u| u == &raw) {
                    unknown_kinds.push(raw);
                }
                "other"
            }
        };
        *by_kind.entry(k).or_default() += n;
        match k {
            "user" => signal += n,
            "assistant" => {
                assistant_n += 1;
                if n < SHORT_ACK_CHARS {
                    assistant_short += 1;
                } else {
                    signal += n;
                }
            }
            _ => {}
        }
        if !it.text.is_empty() {
            let c = seen.entry(it.text.as_str()).or_default();
            if *c > 0 {
                dup += n;
            }
            *c += 1;
        }
    }
    if !unknown_kinds.is_empty() {
        return Err(format!(
            "unknown score entry kind(s): {} (expected user|assistant|tool|handoff|injection|developer|other)",
            unknown_kinds.join(", ")
        ));
    }
    if window == 0 {
        return Err("snapshot items are empty".into());
    }
    let live = window + s.summary_chars;
    let share = |n: usize| n as f64 / window as f64;
    let signal_share = share(signal);
    let process = ["handoff", "injection", "developer"]
        .iter()
        .map(|k| by_kind.get(k).copied().unwrap_or(0))
        .sum::<usize>();
    let process_share = share(process);
    let tool_share = share(by_kind.get("tool").copied().unwrap_or(0));
    let short_rate = if assistant_n == 0 {
        0.0
    } else {
        assistant_short as f64 / assistant_n as f64
    };
    let dup_share = share(dup);

    let dims = vec![
        Dimension {
            name: "occupancy",
            value: live as f64,
            max_points: 20.0,
            points: interp_lower_better(live as f64, 60_000.0, 300_000.0, 20.0),
        },
        Dimension {
            name: "signal_share",
            value: signal_share,
            max_points: 25.0,
            points: interp_higher_better(signal_share, 0.45, 0.0, 25.0),
        },
        Dimension {
            name: "process_noise",
            value: process_share,
            max_points: 20.0,
            points: interp_lower_better(process_share, 0.10, 0.60, 20.0),
        },
        Dimension {
            name: "tool_share",
            value: tool_share,
            max_points: 15.0,
            points: interp_lower_better(tool_share, 0.20, 0.70, 15.0),
        },
        Dimension {
            name: "short_ack_rate",
            value: short_rate,
            max_points: 10.0,
            points: interp_lower_better(short_rate, 0.20, 0.85, 10.0),
        },
        Dimension {
            name: "exact_duplicate_share",
            value: dup_share,
            max_points: 5.0,
            points: interp_lower_better(dup_share, 0.0, 0.30, 5.0),
        },
        Dimension {
            name: "compactions",
            value: s.compactions as f64,
            max_points: 5.0,
            points: interp_lower_better(s.compactions as f64, 2.0, 200.0, 5.0),
        },
    ];
    let total: f64 = dims.iter().map(|d| d.points).sum();
    let total = crate::util::round_to(total, 1);
    let mut shares = std::collections::BTreeMap::new();
    shares.insert("signal", crate::util::round_to(signal_share, 4));
    shares.insert("process_noise", crate::util::round_to(process_share, 4));
    shares.insert("tool", crate::util::round_to(tool_share, 4));
    shares.insert("short_ack", crate::util::round_to(short_rate, 4));
    shares.insert("exact_duplicate", crate::util::round_to(dup_share, 4));
    Ok(ScoreReport {
        session: s.session.clone(),
        window_chars: window,
        live_chars: live,
        score: total,
        band: band(total),
        dimensions: dims,
        shares,
        note: "composition health, not measured intelligence; read together with item count",
        unknown_kinds: Vec::new(),
    })
}
