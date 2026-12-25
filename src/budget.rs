//! Injection slot budget audit (F1) over the slots configured in
//! `dosimeter.toml`. Any number of slots is supported; the built-in 10-slot
//! layout is only the default reference template.

use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::config::Config;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SlotBudget {
    pub name: String,
    pub path: String,
    pub bytes: Option<u64>,
    pub budget_bytes: usize,
    pub status: &'static str,
    pub ratio: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BudgetReport {
    pub status: &'static str,
    pub total_bytes: u64,
    pub total_budget_bytes: usize,
    pub slots: Vec<SlotBudget>,
    pub problems: Vec<String>,
}

pub fn budget_audit(root: &Path, cfg: &Config) -> std::io::Result<BudgetReport> {
    let mut slots = Vec::new();
    let mut problems = Vec::new();
    let mut total = 0u64;
    for s in &cfg.slots {
        let p = root.join(&s.path);
        if !p.is_file() {
            problems.push(format!("missing:{}", s.name));
            slots.push(SlotBudget {
                name: s.name.clone(),
                path: s.path.clone(),
                bytes: None,
                budget_bytes: s.budget_bytes,
                status: "missing",
                ratio: None,
            });
            continue;
        }
        let size = fs::metadata(&p)?.len();
        total += size;
        let over = size > s.budget_bytes as u64;
        if over {
            problems.push(format!("{}={size}B>{}B", s.name, s.budget_bytes));
        }
        slots.push(SlotBudget {
            name: s.name.clone(),
            path: s.path.clone(),
            bytes: Some(size),
            budget_bytes: s.budget_bytes,
            status: if over { "over" } else { "ok" },
            ratio: Some(crate::util::round_to(
                size as f64 / s.budget_bytes as f64,
                3,
            )),
        });
    }
    if total > cfg.thresholds.total_budget_bytes as u64 {
        problems.push(format!(
            "total={total}B>{}B",
            cfg.thresholds.total_budget_bytes
        ));
    }
    Ok(BudgetReport {
        status: if problems.is_empty() { "PASS" } else { "FAIL" },
        total_bytes: total,
        total_budget_bytes: cfg.thresholds.total_budget_bytes,
        slots,
        problems,
    })
}
