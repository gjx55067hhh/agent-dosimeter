//! Tests for skill reads, usage metrics, RSI, gates, weekly metrics, half-life.
use agent_dosimeter::usage::{LedgerRow, cycle_time, fold_ledger, inflight, usage_metrics};

fn row(json: &str) -> LedgerRow {
    serde_json::from_str(json).unwrap()
}

#[test]
fn ledger_events_fold_by_id_latest_wins() {
    let rows = vec![
        row(r#"{"id":"d1","status":"open","pool":"worker","opened_at":"2026-12-20T10:00:00Z"}"#),
        row(r#"{"id":"d1","status":"closed","closed_at":"2026-12-20T10:30:00Z"}"#),
        row(r#"{"id":"d2","status":"open","pool":"subagent","opened_at":"2026-12-20T11:00:00Z"}"#),
    ];
    let folded = fold_ledger(&rows);
    assert_eq!(folded.len(), 2);
    let d1 = folded
        .iter()
        .find(|r| r.id.as_deref() == Some("d1"))
        .unwrap();
    assert_eq!(d1.status.as_deref(), Some("closed"));
    assert_eq!(
        d1.pool.as_deref(),
        Some("worker"),
        "fields from the open event survive"
    );
}

#[test]
fn usage_distribution_pass_line_50_percent() {
    let rows: Vec<LedgerRow> = (0..10)
        .map(|i| {
            let pool = if i < 6 { "worker" } else { "subagent" };
            row(&format!(
                r#"{{"id":"d{i}","status":"open","pool":"{pool}"}}"#
            ))
        })
        .collect();
    let m = usage_metrics(&rows, 50, &Default::default(), None);
    assert_eq!(m.recent.non_subagent, 6);
    assert_eq!(m.recent.non_subagent_pct, Some(60.0));
    assert_eq!(m.status, "PASS");
}

#[test]
fn usage_empty_ledger_is_warn_not_pass() {
    let m = usage_metrics(&[], 50, &Default::default(), None);
    assert_eq!(m.status, "WARN");
    assert_eq!(m.recent.non_subagent_pct, None);
}

#[test]
fn cycle_time_handles_offsets_and_excludes_negative() {
    let rows = vec![
        row(
            r#"{"id":"a","status":"closed","opened_at":"2026-12-20T10:00:00+08:00","closed_at":"2026-12-20T02:30:00Z"}"#,
        ),
        row(
            r#"{"id":"b","status":"closed","opened_at":"2026-12-20 10:00:00","closed_at":"2026-12-20 11:00:00"}"#,
        ),
        row(
            r#"{"id":"c","status":"closed","opened_at":"2026-12-20 10:00:00","closed_at":"2026-12-20 09:00:00"}"#,
        ),
    ];
    let folded = fold_ledger(&rows);
    let c = cycle_time(&folded, 0);
    assert_eq!(c.n, 2);
    assert_eq!(c.negative_excluded, 1);
    assert_eq!(c.median_min, Some(45.0)); // 30 and 60
}

#[test]
fn inflight_sorted_by_age_desc_unknown_last() {
    let rows = fold_ledger(&[
        row(r#"{"id":"a","status":"open","opened_at":"2026-12-20T10:00:00Z"}"#),
        row(r#"{"id":"b","status":"open","opened_at":"2026-12-20T08:00:00Z"}"#),
        row(r#"{"id":"c","status":"open"}"#),
        row(r#"{"id":"d","status":"closed","opened_at":"2026-12-20T01:00:00Z"}"#),
    ]);
    let now = chrono::DateTime::parse_from_rfc3339("2026-12-20T12:00:00Z")
        .unwrap()
        .timestamp();
    let f = inflight(&rows, now, 0);
    let ids: Vec<_> = f.iter().map(|x| x.id.clone().unwrap()).collect();
    assert_eq!(ids, vec!["b", "a", "c"]);
    assert_eq!(f[0].age_min, Some(240.0));
    assert_eq!(f[2].age_min, None);
}
