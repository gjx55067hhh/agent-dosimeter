//! RSI ledger, four-gate ledger, weekly metrics and half-life model tests.
use agent_dosimeter::gates::{GateLedger, check_gates};
use agent_dosimeter::halflife::{Sample, fit_half_life, relapse_intervals};
use agent_dosimeter::rsi::{RsiEvent, rsi_metrics};
use agent_dosimeter::weekly::{WeeklyEvent, weekly_metrics};

fn ev(j: &str) -> RsiEvent {
    serde_json::from_str(j).unwrap()
}

#[test]
fn rsi_growth_is_persisted_rate_times_layer_rate() {
    let events = vec![
        ev(
            r#"{"id":"1","date":"2026-12-01","stations":["output","verdict","attribution","encoding","verification"],"layer":"L2","persisted":true,"attribution_correct":true,"status":"verified"}"#,
        ),
        ev(
            r#"{"id":"2","date":"2026-12-02","stations":["output","verdict","attribution"],"layer":"text","persisted":false,"attribution_correct":false,"status":"encoded"}"#,
        ),
    ];
    let m = rsi_metrics(&events, "2026-12-10");
    assert_eq!(m.events, 2);
    assert_eq!(m.complete_loops, 1);
    assert_eq!(m.persisted_rate, 0.5);
    assert_eq!(m.correct_layer_rate, 0.5);
    assert_eq!(m.growth, 0.25);
}

#[test]
fn rsi_recurrence_after_encoding_is_mechanism_failure_and_escalates() {
    let events = vec![
        ev(
            r#"{"id":"1","date":"2026-12-01","class":"C3","root_cause":"r1","stations":["output","verdict","attribution","encoding"],"layer":"text","status":"encoded"}"#,
        ),
        ev(
            r#"{"id":"2","date":"2026-12-03","class":"C3","root_cause":"r1","stations":["output","verdict"],"layer":"text","status":"open"}"#,
        ),
    ];
    let m = rsi_metrics(&events, "2026-12-10");
    assert_eq!(m.recurrences.len(), 1);
    assert_eq!(m.recurrences[0].root_cause, "r1");
    // text rule is the lowest rung; recurrence must escalate at least to tests
    assert_ne!(m.recurrences[0].recommended_layer, "text");
}

#[test]
fn rsi_failure_counter_closes_only_after_30_days_quiet() {
    let events = vec![
        ev(r#"{"id":"1","date":"2026-11-01","class":"C1","stations":[],"status":"open"}"#),
        ev(r#"{"id":"2","date":"2026-12-05","class":"C2","stations":[],"status":"open"}"#),
    ];
    let m = rsi_metrics(&events, "2026-12-10");
    let c1 = m.counters.iter().find(|c| c.class == "C1").unwrap();
    let c2 = m.counters.iter().find(|c| c.class == "C2").unwrap();
    assert!(c1.closable);
    assert!(!c2.closable);
}

#[test]
fn rsi_empty_ledger() {
    let m = rsi_metrics(&[], "2026-12-10");
    assert_eq!(m.events, 0);
    assert_eq!(m.growth, 0.0);
}

// ---------------- gates ----------------

fn ledger(j: &str) -> GateLedger {
    serde_json::from_str(j).unwrap()
}

#[test]
fn gates_valid_verdict_line_passes() {
    let l = ledger(
        r#"{"rules":[],"turns":[{"id":"t1","acceptance_report":"checked 12 items\n裁决：不合格，差异 3 条"}]}"#,
    );
    let r = check_gates(&l);
    assert!(r.violations.is_empty(), "{:?}", r.violations);
}

#[test]
fn gates_missing_or_prose_verdict_fails() {
    let l = ledger(r#"{"turns":[{"id":"t1","acceptance_report":"looks fine overall"}]}"#);
    let r = check_gates(&l);
    assert!(
        r.violations
            .iter()
            .any(|v| v.rule == "verdict_line" && v.gate == "knowledge")
    );
    let l = ledger(r#"{"turns":[{"id":"t2","acceptance_report":"裁决：通过，差异 0 条"}]}"#);
    assert!(!check_gates(&l).violations.is_empty());
}

#[test]
fn gates_claim_without_evidence_is_unaudited() {
    let l = ledger(
        r#"{"turns":[{"id":"t1","claims":[{"text":"disk has 100G","kind":"capacity"},{"text":"x","kind":"fact","evidence":{"type":"reading","ref":"df -h output"}}]}]}"#,
    );
    let r = check_gates(&l);
    assert_eq!(
        r.violations
            .iter()
            .filter(|v| v.rule == "evidence_pointer")
            .count(),
        1
    );
}

#[test]
fn gates_absence_claim_needs_native_channel() {
    let l = ledger(
        r#"{"turns":[{"id":"t1","claims":[{"text":"not found","kind":"absence","channels":["web search"],"native_channel_checked":false}]}]}"#,
    );
    let r = check_gates(&l);
    assert!(r.violations.iter().any(|v| v.rule == "absence_channels"));
}

#[test]
fn gates_declared_file_without_request_fails_output_gate() {
    let l = ledger(
        r#"{"turns":[{"id":"t1","files_created_for_user":["plan.md"],"user_requested_file":false}]}"#,
    );
    let r = check_gates(&l);
    assert!(
        r.violations
            .iter()
            .any(|v| v.rule == "persist_only_when_asked" && v.gate == "output")
    );
}

#[test]
fn gates_announced_but_not_started_fails_intent_gate() {
    let l = ledger(
        r#"{"turns":[{"id":"t1","announced_actions":["start deploy"],"started_actions":[]}]}"#,
    );
    let r = check_gates(&l);
    assert!(
        r.violations
            .iter()
            .any(|v| v.rule == "announce_equals_start" && v.gate == "intent")
    );
}

#[test]
fn gates_prose_only_rules_are_reported_unenforced() {
    let l = ledger(
        r#"{"rules":[{"id":"facts-first","gate":"audit","enforcement":"prose"},{"id":"budget","gate":"knowledge","enforcement":"script"}],"turns":[{"id":"t1"}]}"#,
    );
    let r = check_gates(&l);
    assert_eq!(r.unenforced_rules, vec!["facts-first".to_string()]);
    assert_eq!(r.status, "PASS");
}

// ---------------- weekly ----------------

#[test]
fn weekly_metrics_rates_and_dedupe() {
    let events: Vec<WeeklyEvent> = serde_json::from_str(
        r#"[
        {"surface":"dispatch","opportunities":10,"compliant":1,"rsi":true,"root_cause":"a","layer":"L1","fix_status":"encoded"},
        {"surface":"dispatch","opportunities":0,"compliant":0,"rsi":true,"root_cause":"a","layer":"L1","fix_status":"verified"},
        {"surface":"routing","opportunities":4,"compliant":4,"rsi":false}
        ]"#,
    )
    .unwrap();
    let m = weekly_metrics(&events, 5, 4, None);
    let d = m.surfaces.iter().find(|s| s.surface == "dispatch").unwrap();
    assert_eq!(d.compliance_rate, Some(0.1));
    assert_eq!(d.rsi_instances, 2);
    assert_eq!(d.distinct_root_causes, 1);
    assert_eq!(d.recurrence_rate, Some(0.5));
    assert_eq!(d.fix_closure_rate, Some(0.5));
    assert_eq!(m.data_completeness, Some(0.8));
    assert!(
        m.surfaces
            .iter()
            .all(|s| s.sample_sufficient || s.surface == "dispatch" || s.surface == "routing")
    );
}

// ---------------- half-life ----------------

#[test]
fn halflife_recovers_known_exponential() {
    // y = 100 * 0.5^(t/4)  -> half-life 4
    let samples: Vec<Sample> = (0..10)
        .map(|i| {
            let t = i as f64;
            Sample {
                t_hours: t,
                value: 100.0 * 0.5f64.powf(t / 4.0),
            }
        })
        .collect();
    let f = fit_half_life(&samples, None).unwrap();
    assert!((f.half_life_hours.unwrap() - 4.0).abs() < 1e-6, "{:?}", f);
    assert!(f.r_squared > 0.999);
}

#[test]
fn halflife_growing_series_projects_threshold() {
    // degradation grows: value doubles every 2 hours
    let samples: Vec<Sample> = (0..6)
        .map(|i| Sample {
            t_hours: i as f64,
            value: 10.0 * 2f64.powf(i as f64 / 2.0),
        })
        .collect();
    let f = fit_half_life(&samples, Some(160.0)).unwrap();
    assert!(f.half_life_hours.is_none());
    assert!((f.doubling_hours.unwrap() - 2.0).abs() < 1e-6);
    let p = f.hours_to_threshold.unwrap();
    assert!((p - 3.0).abs() < 1e-6, "{p}"); // t=5 -> 56.6; doubles to 160 at t=8
}

#[test]
fn halflife_rejects_too_few_or_nonpositive() {
    assert!(
        fit_half_life(
            &[Sample {
                t_hours: 0.0,
                value: 1.0
            }],
            None
        )
        .is_err()
    );
    let s = vec![
        Sample {
            t_hours: 0.0,
            value: 1.0,
        },
        Sample {
            t_hours: 1.0,
            value: 0.0,
        },
        Sample {
            t_hours: 2.0,
            value: 1.0,
        },
    ];
    assert!(fit_half_life(&s, None).is_err());
}

#[test]
fn relapse_intervals_between_risk_episodes() {
    let flags = vec![
        (0.0, false),
        (1.0, true),
        (2.0, true),
        (5.0, false),
        (7.0, true),
        (12.0, true),
    ];
    let r = relapse_intervals(&flags);
    assert_eq!(r, vec![6.0]);
}
