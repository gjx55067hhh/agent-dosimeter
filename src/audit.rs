//! Shift-left aggregate audit (F9): nine read-only checks, one entry point.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::usage::{LedgerRow, fold_ledger};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Check {
    pub check: &'static str,
    pub status: &'static str,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ShiftLeftReport {
    pub status: &'static str,
    pub checks: Vec<Check>,
    pub failed: Vec<&'static str>,
    pub unreviewed: Vec<&'static str>,
}

fn c(check: &'static str, status: &'static str, detail: impl Into<String>) -> Check {
    Check {
        check,
        status,
        detail: detail.into(),
    }
}

pub fn load_ledger(path: &Path) -> Option<(Vec<LedgerRow>, usize)> {
    if !path.is_file() {
        return None;
    }
    crate::util::read_jsonl::<LedgerRow>(path).ok()
}

/// Open items whose last report (or opening) is older than the silence window.
pub fn ledger_silence(rows: &[LedgerRow], now: i64, silence_minutes: f64, off: i32) -> Check {
    let folded = fold_ledger(rows);
    let open: Vec<&LedgerRow> = folded
        .iter()
        .filter(|r| r.status.as_deref() == Some("open"))
        .collect();
    let mut silent = Vec::new();
    let mut unknown = 0;
    for r in &open {
        let ts = r
            .last_report_at
            .as_deref()
            .or(r.opened_at.as_deref())
            .and_then(|s| crate::util::parse_ts(s, off));
        match ts {
            Some(t) => {
                if (now - t) as f64 / 60.0 > silence_minutes {
                    silent.push(r.id.clone().unwrap_or_default());
                }
            }
            None => unknown += 1,
        }
    }
    let status = if !silent.is_empty() {
        "FAIL"
    } else if unknown > 0 {
        "WARN"
    } else {
        "PASS"
    };
    c(
        "ledger_silence",
        status,
        format!(
            "open={} silent={} without_timestamp={unknown} window={silence_minutes}min {:?}",
            open.len(),
            silent.len(),
            silent
        ),
    )
}

#[derive(Deserialize)]
struct GateEntry {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    resolved: Option<bool>,
}

pub fn output_gate(path: &Path) -> Check {
    if !path.is_file() {
        return c(
            "output_gate_unresolved",
            "WARN",
            "output-gate log missing; unreviewed",
        );
    }
    let Ok((rows, bad)) = crate::util::read_jsonl::<GateEntry>(path) else {
        return c(
            "output_gate_unresolved",
            "FAIL",
            "output-gate log unreadable",
        );
    };
    let unresolved = rows
        .iter()
        .filter(|r| r.status.as_deref() == Some("FAIL") && r.resolved != Some(true))
        .count();
    let _ = rows.iter().filter_map(|r| r.id.as_ref()).count();
    c(
        "output_gate_unresolved",
        if unresolved > 0 || bad > 0 {
            "FAIL"
        } else {
            "PASS"
        },
        format!(
            "entries={} unresolved_fail={unresolved} malformed={bad}",
            rows.len()
        ),
    )
}

#[derive(Deserialize)]
struct FailureLedger {
    #[serde(default)]
    classes: std::collections::BTreeMap<String, FailureClass>,
}
#[derive(Deserialize)]
struct FailureClass {
    #[serde(default)]
    count: Option<i64>,
    #[serde(default)]
    instances: Option<Vec<serde_json::Value>>,
}

pub fn failure_ledger(path: &Path) -> Check {
    if !path.is_file() {
        return c(
            "failure_ledger_consistency",
            "WARN",
            "failure ledger missing; unreviewed",
        );
    }
    let parsed = fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<FailureLedger>(&t).ok());
    let Some(l) = parsed else {
        return c(
            "failure_ledger_consistency",
            "FAIL",
            "failure ledger is not valid JSON of the expected shape",
        );
    };
    let mut mism = Vec::new();
    for (k, v) in &l.classes {
        if let (Some(cnt), Some(inst)) = (v.count, v.instances.as_ref()) {
            if cnt != inst.len() as i64 {
                mism.push(format!("{k}: count {cnt} != instances {}", inst.len()));
            }
        }
    }
    c(
        "failure_ledger_consistency",
        if mism.is_empty() { "PASS" } else { "FAIL" },
        if mism.is_empty() {
            format!("classes={} consistent", l.classes.len())
        } else {
            mism.join("; ")
        },
    )
}

pub fn rsi_inbox(dir: &Path, now: i64, days: f64) -> Check {
    if !dir.is_dir() {
        return c("rsi_inbox_recent", "WARN", "rsi inbox missing; unreviewed");
    }
    let recent: Vec<String> = fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.extension().map(|x| x == "md").unwrap_or(false))
                .filter(|p| {
                    crate::util::mtime_unix(p)
                        .map(|m| (now - m) as f64 / 86400.0 < days)
                        .unwrap_or(false)
                })
                .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
                .collect()
        })
        .unwrap_or_default();
    c(
        "rsi_inbox_recent",
        if recent.is_empty() { "WARN" } else { "PASS" },
        format!(
            "recent={} {:?}",
            recent.len(),
            recent.iter().take(5).collect::<Vec<_>>()
        ),
    )
}

pub fn naked_open(rows: &[LedgerRow]) -> Check {
    let folded = fold_ledger(rows);
    let open: Vec<&LedgerRow> = folded
        .iter()
        .filter(|r| r.status.as_deref() == Some("open"))
        .collect();
    let bad = open
        .iter()
        .filter(|r| {
            r.pool.as_deref().unwrap_or("").is_empty()
                || r.model.as_deref().unwrap_or("").is_empty()
        })
        .count();
    c(
        "ledger_open_pool_model",
        if bad == 0 { "PASS" } else { "FAIL" },
        format!("open={} missing_pool_model={bad}", open.len()),
    )
}

#[derive(Deserialize)]
struct SpawnExport {
    #[serde(default)]
    spawns: Vec<Spawn>,
}
#[derive(Deserialize)]
struct Spawn {
    #[serde(default)]
    dispatch_id: Option<String>,
}

pub fn spawn_audit(export: &Path, ledger: &[LedgerRow], now: i64, stale_days: f64) -> Check {
    if !export.is_file() {
        return c(
            "spawn_reconciliation",
            "WARN",
            "spawn export missing; naked-dispatch surface unreviewed",
        );
    }
    if crate::util::mtime_unix(export)
        .map(|m| (now - m) as f64 / 86400.0 > stale_days)
        .unwrap_or(false)
    {
        return c(
            "spawn_reconciliation",
            "WARN",
            format!("spawn export older than {stale_days} days; unreviewed"),
        );
    }
    let parsed = fs::read_to_string(export)
        .ok()
        .and_then(|t| serde_json::from_str::<SpawnExport>(&t).ok());
    let Some(s) = parsed else {
        return c(
            "spawn_reconciliation",
            "FAIL",
            "spawn export is not valid JSON",
        );
    };
    let ids: std::collections::BTreeSet<String> =
        ledger.iter().filter_map(|r| r.id.clone()).collect();
    let naked = s
        .spawns
        .iter()
        .filter(|x| {
            x.dispatch_id
                .as_deref()
                .map(|d| d.is_empty() || !ids.contains(d))
                .unwrap_or(true)
        })
        .count();
    c(
        "spawn_reconciliation",
        if naked == 0 { "PASS" } else { "FAIL" },
        format!("spawns={} naked_or_unknown={naked}", s.spawns.len()),
    )
}

#[derive(Deserialize)]
struct Manifest {
    #[serde(default)]
    updated_at: Option<String>,
    #[serde(default)]
    pools: Vec<PoolEntry>,
}
#[derive(Deserialize)]
struct PoolEntry {
    #[serde(default)]
    name: String,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    assigned: Option<bool>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    struck: Option<bool>,
}

pub fn pool_manifest(path: &Path, now: i64, stale_hours: f64, off: i32) -> Check {
    if !path.is_file() {
        return c("pool_manifest", "WARN", "pool manifest missing; unreviewed");
    }
    let parsed = fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<Manifest>(&t).ok());
    let Some(m) = parsed else {
        return c("pool_manifest", "FAIL", "pool manifest is not valid JSON");
    };
    let mut bad = Vec::new();
    match m
        .updated_at
        .as_deref()
        .and_then(|s| crate::util::parse_ts(s, off))
    {
        Some(t) => {
            let age_h = (now - t) as f64 / 3600.0;
            if age_h > stale_hours {
                bad.push(format!("manifest stale {age_h:.1}h > {stale_hours}h"));
            }
        }
        None => bad.push("manifest has no parsable updated_at".into()),
    }
    for p in &m.pools {
        let st = p.status.clone().unwrap_or_default();
        if p.struck == Some(true) || p.name.starts_with("~~") || st == "struck" {
            if p.assigned == Some(true) {
                bad.push(format!("{}: struck pool still assigned", p.name));
            }
            continue;
        }
        if p.assigned == Some(true) && st == "idle" {
            bad.push(format!("{}: work assigned to idle pool", p.name));
        }
        let model = p.model.clone().unwrap_or_default();
        if p.assigned == Some(true)
            && (model.trim().is_empty()
                || matches!(model.as_str(), "TBD" | "tbd" | "?" | "-" | "placeholder"))
        {
            bad.push(format!("{}: model placeholder", p.name));
        }
    }
    c(
        "pool_manifest",
        if bad.is_empty() { "PASS" } else { "FAIL" },
        if bad.is_empty() {
            format!("pools={} consistent", m.pools.len())
        } else {
            bad.join("; ")
        },
    )
}

pub fn shift_left(root: &Path, cfg: &Config, now: i64) -> ShiftLeftReport {
    let th = &cfg.thresholds;
    let off = th.naive_utc_offset_minutes;
    let ledger_path = root.join(&cfg.paths.ledger);
    let ledger = load_ledger(&ledger_path);
    let mut checks = Vec::new();
    match &ledger {
        Some((rows, _)) => checks.push(ledger_silence(rows, now, th.silence_minutes, off)),
        None => checks.push(c(
            "ledger_silence",
            "WARN",
            "dispatch ledger missing; unreviewed",
        )),
    }
    checks.push(output_gate(&root.join(&cfg.paths.output_gate_log)));
    checks.push(failure_ledger(&root.join(&cfg.paths.failure_ledger)));
    let b = crate::budget::budget_audit(root, cfg).ok();
    match b {
        Some(b) => checks.push(c(
            "injection_budget_slots",
            b.status,
            format!(
                "total={}B {}",
                b.total_bytes,
                if b.problems.is_empty() {
                    "all slots in budget".to_string()
                } else {
                    b.problems.join("; ")
                }
            ),
        )),
        None => checks.push(c("injection_budget_slots", "FAIL", "cannot read slots")),
    }
    checks.push(rsi_inbox(
        &root.join(&cfg.paths.rsi_inbox),
        now,
        th.rsi_recent_days,
    ));
    match &ledger {
        Some((rows, _)) => checks.push(naked_open(rows)),
        None => checks.push(c(
            "ledger_open_pool_model",
            "WARN",
            "dispatch ledger missing; unreviewed",
        )),
    }
    let rows = ledger.as_ref().map(|l| l.0.clone()).unwrap_or_default();
    checks.push(spawn_audit(
        &root.join(&cfg.paths.spawn_export),
        &rows,
        now,
        th.export_stale_days,
    ));
    let so = crate::skills::SkillReadOptions {
        key_skills: cfg.key_skills.clone(),
        max_age_days: th.export_stale_days,
        now: Some(now),
    };
    match crate::skills::skill_true_read(
        &root.join(&cfg.paths.skill_reads_export),
        &root.join(&cfg.paths.skills_dir),
        &so,
    ) {
        Ok(r) => checks.push(c(
            "skill_true_read",
            r.status,
            r.reason.clone().unwrap_or_else(|| {
                format!(
                    "total={} zero={} key_zero={:?}",
                    r.total_skills, r.zero_count, r.key_zero
                )
            }),
        )),
        Err(e) => checks.push(c("skill_true_read", "FAIL", format!("read error: {e}"))),
    }
    checks.push(pool_manifest(
        &root.join(&cfg.paths.pool_manifest),
        now,
        th.manifest_stale_hours,
        off,
    ));
    let failed: Vec<&'static str> = checks
        .iter()
        .filter(|c| c.status == "FAIL")
        .map(|c| c.check)
        .collect();
    let unreviewed: Vec<&'static str> = checks
        .iter()
        .filter(|c| c.status == "WARN")
        .map(|c| c.check)
        .collect();
    ShiftLeftReport {
        status: if failed.is_empty() { "OK" } else { "FAIL" },
        checks,
        failed,
        unreviewed,
    }
}
