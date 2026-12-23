//! Four-gate ledger check (F12): audit / intent / knowledge / output.

use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuleDecl {
    pub id: String,
    #[serde(default)]
    pub gate: String,
    /// architecture | types | lint | script | test | prose
    #[serde(default)]
    pub enforcement: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Evidence {
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(rename = "ref", default)]
    pub reference: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Claim {
    #[serde(default)]
    pub text: String,
    /// fact | capacity | absence | attribution
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub evidence: Option<Evidence>,
    #[serde(default)]
    pub channels: Vec<String>,
    #[serde(default)]
    pub native_channel_checked: Option<bool>,
    #[serde(default)]
    pub has_control: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Turn {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub claims: Vec<Claim>,
    #[serde(default)]
    pub acceptance_report: Option<String>,
    #[serde(default)]
    pub files_created_for_user: Vec<String>,
    #[serde(default)]
    pub user_requested_file: Option<bool>,
    #[serde(default)]
    pub announced_actions: Vec<String>,
    #[serde(default)]
    pub started_actions: Vec<String>,
    /// Restated a decision that is already settled.
    #[serde(default)]
    pub reconfirmed_settled: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct GateLedger {
    #[serde(default)]
    pub rules: Vec<RuleDecl>,
    #[serde(default)]
    pub turns: Vec<Turn>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Violation {
    pub turn: String,
    pub gate: &'static str,
    pub rule: &'static str,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GateReport {
    pub status: &'static str,
    pub turns: usize,
    pub violations: Vec<Violation>,
    pub unenforced_rules: Vec<String>,
    pub by_gate: std::collections::BTreeMap<&'static str, usize>,
    /// Present when the ledger has no turn evidence to review.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unreviewed: Option<&'static str>,
}

fn verdict_re() -> &'static Regex {
    static C: OnceLock<Regex> = OnceLock::new();
    C.get_or_init(|| {
        Regex::new(r"^裁决[：:]\s*(合格|不合格)[，,]\s*差异\s*(\d+)\s*条\s*$")
            .expect("static regex")
    })
}

fn evidence_ok(e: &Option<Evidence>) -> bool {
    match e {
        Some(e) => {
            matches!(e.kind.as_str(), "file" | "reading" | "link") && !e.reference.trim().is_empty()
        }
        None => false,
    }
}

pub fn check_gates(l: &GateLedger) -> GateReport {
    let mut v = Vec::new();
    for t in &l.turns {
        for c in &t.claims {
            if !evidence_ok(&c.evidence) {
                v.push(Violation {
                    turn: t.id.clone(),
                    gate: "audit",
                    rule: "evidence_pointer",
                    detail: format!(
                        "claim without file/reading/link evidence -> unaudited: {}",
                        c.text.chars().take(60).collect::<String>()
                    ),
                });
            }
            if c.kind == "absence"
                && (c.channels.is_empty() || c.native_channel_checked != Some(true))
            {
                v.push(Violation {
                    turn: t.id.clone(),
                    gate: "audit",
                    rule: "absence_channels",
                    detail: "absence claim without channel list including the native channel"
                        .into(),
                });
            }
            if c.kind == "attribution" && c.has_control != Some(true) {
                v.push(Violation { turn: t.id.clone(), gate: "audit", rule: "attribution_control", detail: "attribution without a controlled comparison may only be reported as a guess".into() });
            }
        }
        if let Some(rep) = &t.acceptance_report {
            let last = rep
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("")
                .trim();
            if !verdict_re().is_match(last) {
                v.push(Violation {
                    turn: t.id.clone(),
                    gate: "knowledge",
                    rule: "verdict_line",
                    detail: format!("last line is not a canonical verdict: {last:?}"),
                });
            }
        }
        if !t.files_created_for_user.is_empty() && t.user_requested_file != Some(true) {
            v.push(Violation {
                turn: t.id.clone(),
                gate: "output",
                rule: "persist_only_when_asked",
                detail: format!(
                    "created {:?} without an explicit request",
                    t.files_created_for_user
                ),
            });
        }
        let missing: Vec<&String> = t
            .announced_actions
            .iter()
            .filter(|a| !t.started_actions.contains(a))
            .collect();
        if !missing.is_empty() {
            v.push(Violation {
                turn: t.id.clone(),
                gate: "intent",
                rule: "announce_equals_start",
                detail: format!("announced but not started in the same turn: {missing:?}"),
            });
        }
        if t.reconfirmed_settled == Some(true) {
            v.push(Violation {
                turn: t.id.clone(),
                gate: "output",
                rule: "settled_not_reconfirmed",
                detail: "asked to reconfirm an already settled decision".into(),
            });
        }
    }
    let unenforced: Vec<String> = l
        .rules
        .iter()
        .filter(|r| r.enforcement.trim().is_empty() || r.enforcement == "prose")
        .map(|r| r.id.clone())
        .collect();
    let mut by_gate: std::collections::BTreeMap<&'static str, usize> = Default::default();
    for g in ["audit", "intent", "knowledge", "output"] {
        by_gate.insert(g, v.iter().filter(|x| x.gate == g).count());
    }
    // Missing turn evidence is WARN "unreviewed", never PASS (REQUIREMENTS.md).
    // An empty `turns` list — including `{}`, `[]` (serde positional defaults),
    // `{"foo":1}`, and `{"turns":[]}` — has nothing to audit.
    if l.turns.is_empty() {
        return GateReport {
            status: "WARN",
            turns: 0,
            violations: v,
            unenforced_rules: unenforced,
            by_gate,
            unreviewed: Some("no turn evidence to review"),
        };
    }
    GateReport {
        status: if v.is_empty() { "PASS" } else { "FAIL" },
        turns: l.turns.len(),
        violations: v,
        unenforced_rules: unenforced,
        by_gate,
        unreviewed: None,
    }
}
