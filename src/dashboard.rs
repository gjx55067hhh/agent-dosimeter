//! Unified read-only dashboard (F11) with slim-down candidates and an
//! optional static HTML report (no scripts, no network).

use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::config::Config;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SlimCandidate {
    pub kind: &'static str,
    pub path: String,
    pub bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub age_days: Option<i64>,
    pub action: &'static str,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DashCheck {
    pub check: String,
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DashboardReport {
    pub checks: Vec<DashCheck>,
    pub counts: std::collections::BTreeMap<&'static str, usize>,
    pub budget: Option<crate::budget::BudgetReport>,
    pub supply_line: serde_json::Value,
    pub slim_candidates: Vec<SlimCandidate>,
    pub slim_by_kind: std::collections::BTreeMap<&'static str, usize>,
    pub exit_code: i32,
}

fn rel(root: &Path, p: &Path) -> String {
    p.strip_prefix(root)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

pub fn slim_candidates(root: &Path, cfg: &Config, now: i64) -> Vec<SlimCandidate> {
    let mut out = Vec::new();
    for s in &cfg.slots {
        let f = root.join(&s.path);
        if let Ok(m) = fs::metadata(&f) {
            if m.is_file() && m.len() > s.budget_bytes as u64 {
                out.push(SlimCandidate { kind: "inject-over-budget", path: s.path.clone(), bytes: m.len(), age_days: None, action: "sink long entries to the archive and keep summary + pointer (inject --fix)" });
            }
        }
    }
    let skills = root.join(&cfg.paths.skills_dir);
    if skills.is_dir() {
        let mut dirs: Vec<_> = fs::read_dir(&skills)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .collect()
            })
            .unwrap_or_default();
        dirs.sort();
        for d in dirs {
            let mut files = Vec::new();
            collect_files(&d, &mut files, 0);
            let total: u64 = files
                .iter()
                .filter_map(|p| fs::metadata(p).ok())
                .map(|m| m.len())
                .sum();
            let newest = files
                .iter()
                .filter_map(|p| crate::util::mtime_unix(p))
                .max()
                .or_else(|| crate::util::mtime_unix(&d))
                .unwrap_or(now);
            let age = (now - newest) / 86400;
            let sk = d.join("SKILL.md");
            if !sk.is_file() {
                out.push(SlimCandidate {
                    kind: "skill-no-entry",
                    path: rel(root, &d),
                    bytes: total,
                    age_days: None,
                    action: "add an entry file or move the asset store out of the skills directory",
                });
            } else if fs::metadata(&sk).map(|m| m.len() > 15360).unwrap_or(false) {
                out.push(SlimCandidate {
                    kind: "skill-entry-large",
                    path: rel(root, &sk),
                    bytes: fs::metadata(&sk).map(|m| m.len()).unwrap_or(0),
                    age_days: None,
                    action: "keep triggers + index in the entry, sink details to sub-files",
                });
            }
            if age > 14 {
                out.push(SlimCandidate { kind: "skill-stale-14d", path: rel(root, &d), bytes: total, age_days: Some(age), action: "weekly review: update if still used, otherwise archive candidate (never deleted automatically)" });
            }
            if total > 5_000_000 {
                out.push(SlimCandidate {
                    kind: "skill-dir-large",
                    path: rel(root, &d),
                    bytes: total,
                    age_days: None,
                    action: "move large assets out; keep recipes and pointers",
                });
            }
        }
    }
    out
}

fn collect_files(dir: &Path, out: &mut Vec<std::path::PathBuf>, depth: usize) {
    if depth > 16 {
        return;
    }
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.filter_map(|e| e.ok()) {
            let p = e.path();
            let Ok(md) = fs::symlink_metadata(&p) else {
                continue;
            };
            if md.is_dir() {
                collect_files(&p, out, depth + 1);
            } else if md.is_file() {
                out.push(p);
            }
        }
    }
}

pub fn dashboard(
    root: &Path,
    cfg: &Config,
    now: i64,
    today: &str,
) -> Result<DashboardReport, String> {
    let mut checks = Vec::new();
    let budget = crate::budget::budget_audit(root, cfg).ok();
    if let Some(b) = &budget {
        checks.push(DashCheck {
            check: "budget".into(),
            status: b.status.into(),
            detail: format!("total={}B problems={:?}", b.total_bytes, b.problems),
        });
    }
    let g = crate::inject::guard(
        root,
        cfg,
        crate::inject::GuardMode::Check,
        today,
        cfg.thresholds.inject_margin_bytes,
    )?;
    let gs = match g.exit_code() {
        0 => "PASS",
        3 => "FAIL",
        _ => "FAIL",
    };
    checks.push(DashCheck {
        check: "inject_guard".into(),
        status: gs.into(),
        detail: g
            .slots
            .iter()
            .map(|s| format!("{}={}", s.slot, s.status))
            .collect::<Vec<_>>()
            .join(" "),
    });
    let sl = crate::audit::shift_left(root, cfg, now);
    for c in &sl.checks {
        checks.push(DashCheck {
            check: format!("shift_left/{}", c.check),
            status: c.status.into(),
            detail: c.detail.clone(),
        });
    }
    let ledger_rows = crate::audit::load_ledger(&root.join(&cfg.paths.ledger)).map(|l| l.0);
    let supply = match &ledger_rows {
        Some(rows) => {
            let u = crate::usage::usage_metrics_tz(
                rows,
                50,
                &cfg.wip,
                Some(now),
                cfg.thresholds.naive_utc_offset_minutes,
                cfg.thresholds.non_subagent_pass_pct,
            );
            checks.push(DashCheck {
                check: "usage".into(),
                status: u.status.into(),
                detail: format!(
                    "items={} non_subagent={} inflight={}",
                    u.ledger_items,
                    u.recent
                        .non_subagent_pct
                        .map(|p| format!("{p}%"))
                        .unwrap_or_else(|| "n/a".into()),
                    u.inflight.len()
                ),
            });
            serde_json::json!({"inflight": u.inflight, "wip": u.wip, "cycle": u.cycle})
        }
        None => {
            checks.push(DashCheck {
                check: "usage".into(),
                status: "SKIPPED".into(),
                detail: "dispatch ledger missing".into(),
            });
            serde_json::json!({"inflight": [], "wip": {}, "cycle": null})
        }
    };
    let slim = slim_candidates(root, cfg, now);
    let mut counts = std::collections::BTreeMap::new();
    for s in ["PASS", "WARN", "FAIL", "SKIPPED"] {
        counts.insert(s, checks.iter().filter(|c| c.status == s).count());
    }
    let mut slim_by_kind = std::collections::BTreeMap::new();
    for s in &slim {
        *slim_by_kind.entry(s.kind).or_insert(0) += 1;
    }
    let exit_code = if counts.get("FAIL").copied().unwrap_or(0) > 0 {
        2
    } else {
        0
    };
    Ok(DashboardReport {
        checks,
        counts,
        budget,
        supply_line: supply,
        slim_candidates: slim,
        slim_by_kind,
        exit_code,
    })
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Static HTML report. All dynamic text is HTML-escaped.
pub fn render_html(r: &DashboardReport, title: &str) -> String {
    let mut rows = String::new();
    for c in &r.checks {
        let cls = c.status.to_lowercase();
        rows.push_str(&format!(
            "<tr><td><span class=\"pill {cls}\">{}</span></td><td>{}</td><td>{}</td></tr>\n",
            esc(&c.status),
            esc(&c.check),
            esc(&c.detail)
        ));
    }
    let mut slots = String::new();
    if let Some(b) = &r.budget {
        for s in &b.slots {
            let pct = s.ratio.map(|x| (x * 100.0).min(150.0)).unwrap_or(0.0);
            let w = (pct / 150.0 * 100.0).min(100.0);
            slots.push_str(&format!(
                "<div class=\"slot\"><div class=\"slotname\">{}</div><div class=\"bar\"><div class=\"fill {}\" style=\"width:{w:.1}%\"></div><div class=\"limit\" style=\"left:{:.1}%\"></div></div><div class=\"slotval\">{} / {} B</div></div>\n",
                esc(&s.name),
                s.status,
                100.0 / 150.0 * 100.0,
                s.bytes.map(|b| b.to_string()).unwrap_or_else(|| "missing".into()),
                s.budget_bytes
            ));
        }
    }
    let mut slim = String::new();
    for s in &r.slim_candidates {
        slim.push_str(&format!(
            "<li><b>{}</b> <code>{}</code> {} B — {}</li>\n",
            esc(s.kind),
            esc(&s.path),
            s.bytes,
            esc(s.action)
        ));
    }
    let counts = ["PASS", "WARN", "FAIL", "SKIPPED"]
        .iter()
        .map(|k| {
            format!(
                "<div class=\"kpi\"><div class=\"n {}\">{}</div><div class=\"l\">{k}</div></div>",
                k.to_lowercase(),
                r.counts.get(k).copied().unwrap_or(0)
            )
        })
        .fold(String::new(), |mut acc, x| {
            acc.push_str(&x);
            acc
        });
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{t}</title><style>{css}</style></head><body><header><h1>{t}</h1><p class=\"sub\">Context-health control plane · local report · no network</p></header><section class=\"kpis\">{counts}</section><section><h2>Injection slots</h2>{slots}</section><section><h2>Checks</h2><table><thead><tr><th>Status</th><th>Check</th><th>Detail</th></tr></thead><tbody>{rows}</tbody></table></section><section><h2>Slim-down candidates (listed, never deleted)</h2><ul>{slim}</ul></section><footer>Generated by agent-dosimeter</footer></body></html>\n",
        t = esc(title),
        css = CSS,
    )
}

const CSS: &str = "body{margin:0;background:#0b0b10;color:#e8e3d5;font:15px/1.5 ui-sans-serif,system-ui,'Noto Sans CJK SC',sans-serif}header{padding:36px 40px 12px;border-bottom:1px solid #2a2620}h1{margin:0;font-weight:600;letter-spacing:.04em;background:linear-gradient(90deg,#f3d58a,#b8893a);-webkit-background-clip:text;color:transparent}h2{color:#d8b46a;font-weight:500;font-size:18px}.sub{color:#8d877a;margin:6px 0 0}section{padding:18px 40px}.kpis{display:flex;gap:16px}.kpi{background:#14131a;border:1px solid #2a2620;border-radius:12px;padding:14px 22px;min-width:90px}.kpi .n{font-size:30px;font-weight:600}.l{color:#8d877a;font-size:12px;letter-spacing:.1em}table{width:100%;border-collapse:collapse}td,th{padding:8px 10px;border-bottom:1px solid #221f1a;text-align:left;vertical-align:top}th{color:#8d877a;font-weight:500}.pill{padding:2px 9px;border-radius:99px;font-size:12px;font-weight:600}.pass{color:#7fd1a6}.warn{color:#e6c16a}.fail{color:#ef7b6d}.skipped{color:#8d877a}.slot{display:flex;align-items:center;gap:12px;margin:6px 0}.slotname{width:110px;color:#cfc8b8}.bar{position:relative;flex:1;height:12px;background:#1a1922;border-radius:6px;overflow:hidden}.fill{height:100%;background:linear-gradient(90deg,#8a6a2f,#e2bf73)}.fill.over,.fill.missing{background:linear-gradient(90deg,#8d2f2f,#ef7b6d)}.limit{position:absolute;top:0;bottom:0;width:2px;background:#fff6}code{color:#d8b46a}footer{padding:24px 40px;color:#5f5a50}";
