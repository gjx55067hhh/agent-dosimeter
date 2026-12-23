//! Weekly optimization metrics (F14).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct WeeklyEvent {
    #[serde(default)]
    pub surface: String,
    #[serde(default)]
    pub opportunities: u64,
    #[serde(default)]
    pub compliant: u64,
    #[serde(default)]
    pub rsi: bool,
    #[serde(default)]
    pub root_cause: Option<String>,
    /// L1 | L2 | L3 | hard_gate | other
    #[serde(default)]
    pub layer: Option<String>,
    /// open | encoded | verified
    #[serde(default)]
    pub fix_status: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SurfaceMetrics {
    pub surface: String,
    pub opportunities: u64,
    pub compliant: u64,
    pub compliance_rate: Option<f64>,
    pub rsi_instances: usize,
    pub rsi_rate: Option<f64>,
    pub distinct_root_causes: usize,
    pub recurrence_rate: Option<f64>,
    pub layers: BTreeMap<String, usize>,
    pub fix_closure_rate: Option<f64>,
    pub sample_sufficient: bool,
    pub prev_compliance_rate: Option<f64>,
    pub compliance_delta: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WeeklyMetrics {
    pub surfaces: Vec<SurfaceMetrics>,
    pub data_completeness: Option<f64>,
    pub unreviewed_surfaces: Vec<String>,
}

pub const MIN_SAMPLE: u64 = 5;

fn ratio(a: f64, b: f64) -> Option<f64> {
    if b == 0.0 {
        None
    } else {
        Some(crate::util::round_to(a / b, 4))
    }
}

pub fn weekly_metrics(
    events: &[WeeklyEvent],
    expected_uploads: u64,
    received_uploads: u64,
    previous: Option<&[WeeklyEvent]>,
) -> WeeklyMetrics {
    let mut names: BTreeSet<String> = events.iter().map(|e| e.surface.clone()).collect();
    if let Some(p) = previous {
        names.extend(p.iter().map(|e| e.surface.clone()));
    }
    let mut surfaces = Vec::new();
    let mut unreviewed = Vec::new();
    for name in names {
        let ev: Vec<&WeeklyEvent> = events.iter().filter(|e| e.surface == name).collect();
        let opp: u64 = ev.iter().map(|e| e.opportunities).sum();
        let comp: u64 = ev.iter().map(|e| e.compliant).sum();
        let rsi: Vec<&&WeeklyEvent> = ev.iter().filter(|e| e.rsi).collect();
        let mut causes: BTreeMap<String, usize> = BTreeMap::new();
        for e in &rsi {
            if let Some(rc) = &e.root_cause {
                *causes.entry(rc.clone()).or_default() += 1;
            }
        }
        // recurrence = instances whose root cause already appeared earlier (repeats beyond the first)
        let mut layers: BTreeMap<String, usize> = BTreeMap::new();
        for e in &rsi {
            if let Some(l) = &e.layer {
                *layers.entry(l.clone()).or_default() += 1;
            }
        }
        let known: usize = causes.values().map(|c| c - 1).sum();
        let encoded = rsi
            .iter()
            .filter(|e| matches!(e.fix_status.as_deref(), Some("encoded") | Some("verified")))
            .count();
        let verified = rsi
            .iter()
            .filter(|e| e.fix_status.as_deref() == Some("verified"))
            .count();
        let prev_rate = previous.and_then(|p| {
            let pe: Vec<&WeeklyEvent> = p.iter().filter(|e| e.surface == name).collect();
            ratio(
                pe.iter().map(|e| e.compliant).sum::<u64>() as f64,
                pe.iter().map(|e| e.opportunities).sum::<u64>() as f64,
            )
        });
        let compliance = ratio(comp as f64, opp as f64);
        let sufficient = opp >= MIN_SAMPLE;
        if !sufficient {
            unreviewed.push(name.clone());
        }
        surfaces.push(SurfaceMetrics {
            surface: name,
            opportunities: opp,
            compliant: comp,
            compliance_rate: compliance,
            rsi_instances: rsi.len(),
            rsi_rate: ratio(rsi.len() as f64, opp as f64),
            distinct_root_causes: causes.len(),
            recurrence_rate: ratio(known as f64, rsi.len() as f64),
            layers,
            fix_closure_rate: ratio(verified as f64, encoded as f64),
            sample_sufficient: sufficient,
            prev_compliance_rate: prev_rate,
            compliance_delta: match (compliance, prev_rate) {
                (Some(a), Some(b)) => Some(crate::util::round_to(a - b, 4)),
                _ => None,
            },
        });
    }
    WeeklyMetrics {
        surfaces,
        data_completeness: ratio(received_uploads as f64, expected_uploads as f64),
        unreviewed_surfaces: unreviewed,
    }
}
