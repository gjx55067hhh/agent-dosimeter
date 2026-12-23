//! Dispatch usage metrics (F8): pool distribution, horizontal capability
//! lower bounds, in-flight list, cycle times. Ledger events are folded by id.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct LedgerRow {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub pool: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub needs: Option<String>,
    #[serde(default)]
    pub opened_at: Option<String>,
    #[serde(default)]
    pub closed_at: Option<String>,
    #[serde(default)]
    pub last_report_at: Option<String>,
    #[serde(default)]
    pub worker_id: Option<String>,
    #[serde(default)]
    pub via_gateway: Option<bool>,
}

fn pick<T: Clone>(new: &Option<T>, old: &Option<T>) -> Option<T> {
    new.clone().or_else(|| old.clone())
}

/// Fold event rows by id, later events override earlier fields. Rows without
/// an id are kept as separate items, in append order.
pub fn fold_ledger(rows: &[LedgerRow]) -> Vec<LedgerRow> {
    let mut order: Vec<String> = Vec::new();
    let mut by_id: HashMap<String, LedgerRow> = HashMap::new();
    let mut anon = 0usize;
    for r in rows {
        let key = match &r.id {
            Some(id) if !id.is_empty() => id.clone(),
            _ => {
                anon += 1;
                format!("\u{0}anon{anon}")
            }
        };
        match by_id.get_mut(&key) {
            Some(prev) => {
                let merged = LedgerRow {
                    id: pick(&r.id, &prev.id),
                    status: pick(&r.status, &prev.status),
                    pool: pick(&r.pool, &prev.pool),
                    model: pick(&r.model, &prev.model),
                    title: pick(&r.title, &prev.title),
                    kind: pick(&r.kind, &prev.kind),
                    needs: pick(&r.needs, &prev.needs),
                    opened_at: pick(&r.opened_at, &prev.opened_at),
                    closed_at: pick(&r.closed_at, &prev.closed_at),
                    last_report_at: pick(&r.last_report_at, &prev.last_report_at),
                    worker_id: pick(&r.worker_id, &prev.worker_id),
                    via_gateway: pick(&r.via_gateway, &prev.via_gateway),
                };
                *prev = merged;
            }
            None => {
                order.push(key.clone());
                by_id.insert(key, r.clone());
            }
        }
    }
    order.into_iter().filter_map(|k| by_id.remove(&k)).collect()
}

pub const MISSING: &str = "(missing)";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Distribution {
    pub n: usize,
    pub pools: BTreeMap<String, usize>,
    pub non_subagent: usize,
    pub non_subagent_pct: Option<f64>,
}

pub fn distribution(rows: &[LedgerRow]) -> Distribution {
    let mut pools: BTreeMap<String, usize> = BTreeMap::new();
    for r in rows {
        let k = r
            .pool
            .clone()
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| MISSING.into());
        *pools.entry(k).or_default() += 1;
    }
    let n = rows.len();
    let non = pools
        .iter()
        .filter(|(k, _)| k.as_str() != "subagent" && k.as_str() != MISSING)
        .map(|(_, v)| *v)
        .sum();
    Distribution {
        n,
        pools,
        non_subagent: non,
        non_subagent_pct: if n == 0 {
            None
        } else {
            Some(crate::util::round_to(100.0 * non as f64 / n as f64, 1))
        },
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Inflight {
    pub id: Option<String>,
    pub pool: Option<String>,
    pub model: Option<String>,
    pub title: Option<String>,
    pub opened_at: Option<String>,
    pub age_min: Option<f64>,
    pub worker_id: Option<String>,
}

pub fn inflight(rows: &[LedgerRow], now: i64, naive_offset: i32) -> Vec<Inflight> {
    let mut out: Vec<Inflight> = rows
        .iter()
        .filter(|r| r.status.as_deref() == Some("open"))
        .map(|r| {
            let age = r
                .opened_at
                .as_deref()
                .and_then(|s| crate::util::parse_ts(s, naive_offset))
                .map(|o| crate::util::round_to((now - o) as f64 / 60.0, 1))
                .filter(|a| *a >= 0.0);
            Inflight {
                id: r.id.clone(),
                pool: r.pool.clone(),
                model: r.model.clone(),
                title: r.title.clone(),
                opened_at: r.opened_at.clone(),
                age_min: age,
                worker_id: r.worker_id.clone(),
            }
        })
        .collect();
    out.sort_by(|a, b| match (a.age_min, b.age_min) {
        (Some(x), Some(y)) => y.partial_cmp(&x).unwrap_or(std::cmp::Ordering::Equal),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
    out
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CycleTime {
    pub median_min: Option<f64>,
    pub n: usize,
    pub negative_excluded: usize,
    pub unparsable: usize,
    pub by_pool_median_min: BTreeMap<String, Option<f64>>,
    pub by_pool_n: BTreeMap<String, usize>,
}

pub fn cycle_time(rows: &[LedgerRow], naive_offset: i32) -> CycleTime {
    let mut all = Vec::new();
    let mut by_pool: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut negative = 0;
    let mut unparsable = 0;
    for r in rows
        .iter()
        .filter(|r| r.status.as_deref() == Some("closed"))
    {
        let (Some(o), Some(c)) = (r.opened_at.as_deref(), r.closed_at.as_deref()) else {
            continue;
        };
        let (Some(o), Some(c)) = (
            crate::util::parse_ts(o, naive_offset),
            crate::util::parse_ts(c, naive_offset),
        ) else {
            unparsable += 1;
            continue;
        };
        let d = (c - o) as f64 / 60.0;
        if d < 0.0 {
            negative += 1;
            continue;
        }
        all.push(d);
        by_pool
            .entry(
                r.pool
                    .clone()
                    .filter(|p| !p.is_empty())
                    .unwrap_or_else(|| MISSING.into()),
            )
            .or_default()
            .push(d);
    }
    let r1 = |v: Option<f64>| v.map(|x| crate::util::round_to(x, 1));
    CycleTime {
        median_min: r1(crate::util::median(&all)),
        n: all.len(),
        negative_excluded: negative,
        unparsable,
        by_pool_median_min: by_pool
            .iter()
            .map(|(k, v)| (k.clone(), r1(crate::util::median(v))))
            .collect(),
        by_pool_n: by_pool.iter().map(|(k, v)| (k.clone(), v.len())).collect(),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WipStatus {
    pub open: usize,
    pub limit: usize,
    pub full: bool,
}

pub const HORIZONTAL: [(&str, &[&str]); 3] = [
    (
        "frontend",
        &["frontend", "impeccable", "hallmark", "design-taste", "前端"],
    ),
    (
        "computer-use",
        &["computer-use", "browser", "电脑操控", "浏览器"],
    ),
    (
        "data-acquisition",
        &["data-acquisition", "crawler", "数据获取", "抓网页", "爬虫"],
    ),
];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UsageReport {
    pub status: &'static str,
    pub ledger_items: usize,
    pub recent_window: usize,
    pub recent: Distribution,
    pub all: Distribution,
    pub via_gateway_recent: usize,
    pub horizontal_recent: BTreeMap<&'static str, usize>,
    pub wip: BTreeMap<String, WipStatus>,
    pub inflight: Vec<Inflight>,
    pub cycle: CycleTime,
    pub note: &'static str,
}

pub fn wip_status(
    rows: &[LedgerRow],
    limits: &BTreeMap<String, usize>,
) -> BTreeMap<String, WipStatus> {
    let mut out = BTreeMap::new();
    for (pool, limit) in limits {
        let open = rows
            .iter()
            .filter(|r| {
                r.status.as_deref() == Some("open") && r.pool.as_deref() == Some(pool.as_str())
            })
            .count();
        out.insert(
            pool.clone(),
            WipStatus {
                open,
                limit: *limit,
                full: open >= *limit,
            },
        );
    }
    out
}

pub fn usage_metrics(
    rows: &[LedgerRow],
    last: usize,
    limits: &BTreeMap<String, usize>,
    now: Option<i64>,
) -> UsageReport {
    usage_metrics_tz(rows, last, limits, now, 0, 50.0)
}

pub fn usage_metrics_tz(
    rows: &[LedgerRow],
    last: usize,
    limits: &BTreeMap<String, usize>,
    now: Option<i64>,
    naive_offset: i32,
    pass_pct: f64,
) -> UsageReport {
    let folded = fold_ledger(rows);
    let start = folded.len().saturating_sub(last);
    let recent = &folded[start..];
    let mut horizontal = BTreeMap::new();
    for (name, kws) in HORIZONTAL {
        let n = recent
            .iter()
            .filter(|r| {
                let hay = format!(
                    "{} {} {}",
                    r.kind.clone().unwrap_or_default(),
                    r.needs.clone().unwrap_or_default(),
                    r.title.clone().unwrap_or_default()
                )
                .to_lowercase();
                kws.iter().any(|k| hay.contains(k))
            })
            .count();
        horizontal.insert(name, n);
    }
    let via = recent
        .iter()
        .filter(|r| r.via_gateway == Some(true))
        .count();
    let d_recent = distribution(recent);
    let d_all = distribution(&folded);
    let mut status = match d_recent.non_subagent_pct {
        Some(p) if p >= pass_pct => "PASS",
        _ => "WARN",
    };
    let wip = wip_status(&folded, limits);
    if wip.values().any(|w| w.full) {
        status = "WARN";
    }
    let now = now.unwrap_or_else(crate::util::now_unix);
    UsageReport {
        status,
        ledger_items: folded.len(),
        recent_window: recent.len(),
        recent: d_recent,
        all: d_all,
        via_gateway_recent: via,
        horizontal_recent: horizontal,
        wip,
        inflight: inflight(&folded, now, naive_offset),
        cycle: cycle_time(&folded, naive_offset),
        note: "horizontal capability counts are keyword lower bounds; timestamps use explicit offsets",
    }
}
