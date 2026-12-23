//! RSI ledger metrics (F13).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const STATIONS: [&str; 5] = [
    "output",
    "verdict",
    "attribution",
    "encoding",
    "verification",
];
/// Escalation ladder, strongest first.
pub const LADDER: [&str; 5] = ["architecture", "types", "lint", "tests", "text"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct RsiEvent {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub class: Option<String>,
    #[serde(default)]
    pub root_cause: Option<String>,
    #[serde(default)]
    pub stations: Vec<String>,
    /// Fix layer used: architecture | types | lint | tests | text.
    #[serde(default)]
    pub layer: Option<String>,
    #[serde(default)]
    pub persisted: Option<bool>,
    #[serde(default)]
    pub attribution_correct: Option<bool>,
    #[serde(default)]
    pub status: Option<String>,
    /// Same instruction stated a second time: mechanism failure.
    #[serde(default)]
    pub repeated_instruction: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Recurrence {
    pub root_cause: String,
    pub previous_id: String,
    pub id: String,
    pub previous_layer: Option<String>,
    pub recommended_layer: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Counter {
    pub class: String,
    pub instances: usize,
    pub last_seen: String,
    pub days_quiet: i64,
    pub closable: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RsiMetrics {
    pub events: usize,
    pub complete_loops: usize,
    pub incomplete: Vec<String>,
    pub persisted_rate: f64,
    pub correct_layer_rate: f64,
    pub growth: f64,
    pub recurrences: Vec<Recurrence>,
    pub repeated_instructions: usize,
    pub counters: Vec<Counter>,
    pub layer_distribution: BTreeMap<String, usize>,
}

fn days_between(a: &str, b: &str) -> Option<i64> {
    let a = crate::util::parse_date(a).ok()?;
    let b = crate::util::parse_date(b).ok()?;
    Some((b - a).num_days())
}

fn escalate(prev: Option<&str>) -> String {
    let idx = prev
        .and_then(|p| LADDER.iter().position(|l| *l == p))
        .unwrap_or(LADDER.len() - 1);
    LADDER[idx.saturating_sub(1)].to_string()
}

pub fn rsi_metrics(events: &[RsiEvent], today: &str) -> RsiMetrics {
    let n = events.len();
    let mut complete = 0;
    let mut incomplete = Vec::new();
    let mut persisted = 0;
    let mut correct = 0;
    let mut layers: BTreeMap<String, usize> = BTreeMap::new();
    let mut repeated = 0;
    for e in events {
        if STATIONS.iter().all(|s| e.stations.iter().any(|x| x == s)) {
            complete += 1;
        } else {
            incomplete.push(e.id.clone());
        }
        let is_persisted = e
            .persisted
            .unwrap_or_else(|| e.stations.iter().any(|s| s == "encoding"));
        if is_persisted {
            persisted += 1;
        }
        if e.attribution_correct.unwrap_or(false) {
            correct += 1;
        }
        if let Some(l) = &e.layer {
            *layers.entry(l.clone()).or_default() += 1;
        }
        if e.repeated_instruction == Some(true) {
            repeated += 1;
        }
    }
    // recurrence: same root cause appears again after an earlier instance was encoded
    let mut recurrences = Vec::new();
    let mut encoded: BTreeMap<String, (String, Option<String>)> = BTreeMap::new();
    for e in events {
        let Some(rc) = e.root_cause.clone().or_else(|| e.class.clone()) else {
            continue;
        };
        if let Some((pid, player)) = encoded.get(&rc) {
            recurrences.push(Recurrence {
                root_cause: rc.clone(),
                previous_id: pid.clone(),
                id: e.id.clone(),
                previous_layer: player.clone(),
                recommended_layer: escalate(player.as_deref()),
            });
        }
        let was_encoded = e.stations.iter().any(|s| s == "encoding")
            || matches!(e.status.as_deref(), Some("encoded") | Some("verified"));
        if was_encoded {
            encoded.insert(rc, (e.id.clone(), e.layer.clone()));
        }
    }
    let mut by_class: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for e in events {
        if let Some(c) = &e.class {
            let entry = by_class.entry(c.clone()).or_insert((0, e.date.clone()));
            entry.0 += 1;
            if e.date > entry.1 {
                entry.1 = e.date.clone();
            }
        }
    }
    let counters = by_class
        .into_iter()
        .map(|(class, (instances, last_seen))| {
            let dq = days_between(&last_seen, today).unwrap_or(0);
            Counter {
                class,
                instances,
                last_seen,
                days_quiet: dq,
                closable: dq >= 30,
            }
        })
        .collect();
    let rate = |x: usize| {
        if n == 0 {
            0.0
        } else {
            crate::util::round_to(x as f64 / n as f64, 4)
        }
    };
    let pr = rate(persisted);
    let cr = rate(correct);
    RsiMetrics {
        events: n,
        complete_loops: complete,
        incomplete,
        persisted_rate: pr,
        correct_layer_rate: cr,
        growth: crate::util::round_to(pr * cr, 4),
        recurrences,
        repeated_instructions: repeated,
        counters,
        layer_distribution: layers,
    }
}
