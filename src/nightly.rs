//! Nightly reconciliation (F10): injection bytes and guard, expiry queue,
//! drift register, ledger, true-read audit freshness, broken memory
//! pointers, stale topics. Only the low-risk whitelist is auto-fixed, and
//! only with `--fix`.

use std::fs;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Instant;

use chrono::NaiveDate;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::inject::{GuardMode, guard};

#[derive(Debug, Clone)]
pub struct NightlyOptions {
    pub today: String,
    pub fix: bool,
    pub active: Vec<String>,
    pub max_seconds: f64,
    pub now: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NightlyReport {
    pub date: String,
    pub rounds: u8,
    pub elapsed_s: f64,
    pub fuse_tripped: bool,
    pub diff_count: usize,
    pub prev_diff_count: Option<usize>,
    pub diff_delta: Option<i64>,
    pub high: Vec<String>,
    pub low: Vec<String>,
    pub fixed: Vec<String>,
    pub checks: serde_json::Value,
    pub exit_code: i32,
}

fn expiry_re() -> &'static Regex {
    static C: OnceLock<Regex> = OnceLock::new();
    C.get_or_init(|| {
        Regex::new(r"([A-Za-z][\w\- ]*?)\s+(\d{2})-(\d{2})\s*到期").expect("static regex")
    })
}

fn pointer_re() -> &'static Regex {
    static C: OnceLock<Regex> = OnceLock::new();
    C.get_or_init(|| Regex::new(r"`(~/[\w\-./]+)`").expect("static regex"))
}

/// Resolve an `MM-DD` expiry relative to `today`; dates more than 180 days
/// in the past are read as next year (year wrap).
fn resolve_expiry(today: NaiveDate, mm: u32, dd: u32) -> Option<NaiveDate> {
    use chrono::Datelike;
    let mut d = NaiveDate::from_ymd_opt(today.year(), mm, dd)?;
    if d < today - chrono::Duration::days(180) {
        d = NaiveDate::from_ymd_opt(today.year() + 1, mm, dd)?;
    }
    Some(d)
}

#[derive(Deserialize)]
struct DriftEntry {
    #[serde(default)]
    item: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    event: Option<String>,
}

#[derive(Deserialize)]
struct HistLine {
    #[serde(default)]
    diff_count: Option<usize>,
}

pub fn nightly(root: &Path, cfg: &Config, o: &NightlyOptions) -> Result<NightlyReport, String> {
    let today = crate::util::parse_date(&o.today)?;
    let t0 = Instant::now();
    let now = o.now.unwrap_or_else(crate::util::now_unix);
    let th = &cfg.thresholds;
    let mut high: Vec<String> = Vec::new();
    let mut low: Vec<String> = Vec::new();
    let mut fixed: Vec<String> = Vec::new();
    let mut checks = serde_json::Map::new();

    // 1. injection guard + total injection bytes
    let g = guard(
        root,
        cfg,
        if o.fix {
            GuardMode::Fix
        } else {
            GuardMode::Check
        },
        &o.today,
        th.inject_margin_bytes,
    )?;
    for s in &g.slots {
        match s.status.as_str() {
            "fixed" => fixed.push(format!(
                "inject_guard sank {}: {} -> {} B ({} entries, archive {})",
                s.slot,
                s.bytes,
                s.bytes_after.unwrap_or(0),
                s.sink_count.unwrap_or(0),
                s.archive.clone().unwrap_or_default()
            )),
            "over" | "over_unfixable" | "missing" => high.push(format!(
                "inject_guard {} {}B vs budget {}B ({})",
                s.slot, s.bytes, s.budget, s.status
            )),
            "rolled_back" => high.push(format!(
                "inject_guard {} verification failed, rolled back",
                s.slot
            )),
            "error" => high.push(format!(
                "inject_guard {} failed: {}",
                s.slot,
                s.error.clone().unwrap_or_default()
            )),
            _ => {}
        }
    }
    checks.insert(
        "inject_guard".into(),
        serde_json::to_value(&g).unwrap_or_default(),
    );
    let mut sizes = serde_json::Map::new();
    let mut total = 0u64;
    for p in &cfg.nightly_injection {
        let f = root.join(p);
        if f.is_file() {
            let n = fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
            total += n;
            sizes.insert(p.clone(), n.into());
        }
    }
    if total > th.nightly_injection_budget_bytes as u64 {
        high.push(format!(
            "injection {total}B over budget {}B",
            th.nightly_injection_budget_bytes
        ));
    }
    checks.insert("injection".into(), serde_json::json!({"total_bytes": total, "budget": th.nightly_injection_budget_bytes, "files": sizes}));

    // 2. expiry queue
    let q = root.join(&cfg.paths.expiry_queue);
    let mut expired = Vec::new();
    let mut soon = Vec::new();
    if q.is_file() {
        let text = fs::read_to_string(&q).unwrap_or_default();
        for cap in expiry_re().captures_iter(&text) {
            let (Ok(mm), Ok(dd)) = (cap[2].parse::<u32>(), cap[3].parse::<u32>()) else {
                continue;
            };
            let Some(exp) = resolve_expiry(today, mm, dd) else {
                continue;
            };
            let item = format!("{} {}-{}", cap[1].trim(), &cap[2], &cap[3]);
            if exp < today {
                expired.push(item);
            } else if exp <= today + chrono::Duration::days(th.expiry_soon_days) {
                soon.push(item);
            }
        }
    }
    for x in &expired {
        low.push(format!(
            "expired quota still queued: {x} (low risk, --fix removes)"
        ));
    }
    for x in &soon {
        high.push(format!("quota expiring soon, consume first: {x}"));
    }
    if o.fix && !expired.is_empty() && q.is_file() {
        let orig = fs::read_to_string(&q).unwrap_or_default();
        let mut t = orig.clone();
        for x in &expired {
            let name = x.rsplit_once(' ').map(|p| p.0).unwrap_or(x);
            let pat = format!(
                r"{}\s+\d{{2}}-\d{{2}}\s*到期\s*(?:→\s*)?",
                regex::escape(name)
            );
            if let Ok(r) = Regex::new(&pat) {
                t = r.replace_all(&t, "").to_string();
            }
        }
        t = t.replace("→ 。", "。").replace("→。", "。");
        if t != orig {
            crate::util::atomic_write(&q, t.as_bytes())
                .map_err(|e| format!("cannot update expiry queue: {e}"))?;
            fixed.push(format!("removed expired queue entries {expired:?}"));
            low.retain(|x| !x.starts_with("expired quota still queued"));
        }
    }
    checks.insert(
        "expiry".into(),
        serde_json::json!({"expired": expired, "soon": soon, "queue_present": q.is_file()}),
    );

    // 3. drift register
    let reg = root.join(&cfg.paths.drift_register);
    let mut open_items = Vec::new();
    if reg.is_file() {
        let (entries, _) = crate::util::read_jsonl::<DriftEntry>(&reg).unwrap_or_default();
        let mut state: std::collections::BTreeMap<String, String> = Default::default();
        for e in entries {
            if let Some(item) = e.item {
                let st = e.status.unwrap_or_else(|| {
                    if e.event.as_deref() == Some("add") {
                        "open".into()
                    } else {
                        e.event.unwrap_or_default()
                    }
                });
                state.insert(item, st);
            }
        }
        open_items = state
            .into_iter()
            .filter(|(_, v)| v == "open")
            .map(|(k, _)| k)
            .collect();
    }
    for x in &open_items {
        high.push(format!("drift not closed: {x} (report only)"));
    }
    checks.insert(
        "drift".into(),
        serde_json::json!({"open": open_items.len(), "items": open_items}),
    );

    // 4. ledger: silence always; naked dispatch only with an activity list
    let ledger_path = root.join(&cfg.paths.ledger);
    let note: String;
    if let Some((rows, _)) = crate::audit::load_ledger(&ledger_path) {
        let s = crate::audit::ledger_silence(
            &rows,
            now,
            th.silence_minutes,
            th.naive_utc_offset_minutes,
        );
        if s.status == "FAIL" {
            high.push(format!("ledger silence: {}", s.detail));
        }
        if o.active.is_empty() {
            note = "no --active list given; naked-dispatch diff not run".into();
        } else {
            let known: std::collections::BTreeSet<String> =
                rows.iter().filter_map(|r| r.worker_id.clone()).collect();
            let naked: Vec<&String> = o.active.iter().filter(|a| !known.contains(*a)).collect();
            note = format!("active={} naked={}", o.active.len(), naked.len());
            if !naked.is_empty() {
                high.push(format!(
                    "naked dispatch (active workers without ledger entry): {naked:?}"
                ));
            }
        }
        checks.insert(
            "ledger".into(),
            serde_json::json!({"silence": s, "note": note}),
        );
    } else {
        checks.insert(
            "ledger".into(),
            serde_json::json!({"note": "dispatch ledger missing; unreviewed"}),
        );
        low.push("dispatch ledger missing; ledger surface unreviewed".into());
    }

    // 5. skill true-read export freshness
    let so = crate::skills::SkillReadOptions {
        key_skills: cfg.key_skills.clone(),
        max_age_days: th.export_stale_days,
        now: Some(now),
    };
    if let Ok(r) = crate::skills::skill_true_read(
        &root.join(&cfg.paths.skill_reads_export),
        &root.join(&cfg.paths.skills_dir),
        &so,
    ) {
        match r.status {
            "WARN" => high.push(format!(
                "skill true-read audit: {}",
                r.reason.clone().unwrap_or_default()
            )),
            "FAIL" => {
                if !r.key_zero.is_empty() {
                    low.push(format!(
                        "key skills with zero true reads: {}",
                        r.key_zero.join(", ")
                    ));
                } else {
                    high.push(format!(
                        "skill true-read export invalid: {}",
                        r.reason.clone().unwrap_or_default()
                    ));
                }
            }
            _ => {
                if !r.zero.is_empty() {
                    low.push(format!("skills with zero true reads: {}", r.zero.len()));
                }
            }
        }
        checks.insert(
            "skills".into(),
            serde_json::to_value(&r).unwrap_or_default(),
        );
    }

    // 6. broken memory pointers + stale topics
    let mem = root.join(&cfg.paths.memory_file);
    let mut broken = Vec::new();
    if mem.is_file() {
        let text = fs::read_to_string(&mem).unwrap_or_default();
        let mut ptrs: Vec<String> = pointer_re()
            .captures_iter(&text)
            .map(|c| c[1].to_string())
            .collect();
        ptrs.sort();
        ptrs.dedup();
        for p in ptrs {
            let target = root.join(&p[2..]);
            if !target.exists() {
                broken.push(p);
            }
        }
    }
    for x in &broken {
        high.push(format!("memory pointer broken: {x} (report only)"));
    }
    checks.insert("pointers".into(), serde_json::json!({"broken": broken}));
    let topics = root.join(&cfg.paths.topics_dir);
    let mut stale = Vec::new();
    if topics.is_dir() {
        let mut files: Vec<_> = fs::read_dir(&topics)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| p.extension().map(|x| x == "md").unwrap_or(false))
                    .collect()
            })
            .unwrap_or_default();
        files.sort();
        for p in files {
            if let Some(m) = crate::util::mtime_unix(&p) {
                let age = (now - m) / 86400;
                if age > th.stale_topic_days {
                    stale.push(format!(
                        "{}({age}d)",
                        p.file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default()
                    ));
                }
            }
        }
    }
    if !stale.is_empty() {
        low.push(format!(
            "topic notes not updated for > {} days: {}",
            th.stale_topic_days,
            stale.join(", ")
        ));
    }
    checks.insert("stale_topics".into(), serde_json::json!(stale));

    // history and fuse
    let elapsed = crate::util::round_to(t0.elapsed().as_secs_f64(), 3);
    let fuse = elapsed > o.max_seconds;
    if fuse {
        high.push(format!(
            "fuse: reconciliation took {elapsed}s > {}s, result incomplete",
            o.max_seconds
        ));
    }
    let diff_count = high.len() + low.len();
    let hist = root.join(&cfg.paths.history);
    let prev = fs::read_to_string(&hist).ok().and_then(|t| {
        t.lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .and_then(|l| serde_json::from_str::<HistLine>(l).ok())
            .and_then(|h| h.diff_count)
    });
    let line = serde_json::json!({"date": o.today, "diff_count": diff_count, "prev_diff_count": prev, "elapsed_s": elapsed});
    // History is a write: only append when `--fix` is set (read-only by default).
    if o.fix {
        if let Some(parent) = hist.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&hist) {
            use std::io::Write;
            let _ = writeln!(f, "{line}");
        }
    }
    let exit_code = if high.is_empty() { 0 } else { 2 };
    Ok(NightlyReport {
        date: o.today.clone(),
        rounds: 1,
        elapsed_s: elapsed,
        fuse_tripped: fuse,
        diff_count,
        prev_diff_count: prev,
        diff_delta: prev.map(|p| diff_count as i64 - p as i64),
        high,
        low,
        fixed,
        checks: serde_json::Value::Object(checks),
        exit_code,
    })
}
