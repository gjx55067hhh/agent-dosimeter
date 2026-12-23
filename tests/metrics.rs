//! Red-phase tests for dose, composition score, defensive health, reply quality.
use agent_dosimeter::dose::{DoseVerdict, dose_check};
use agent_dosimeter::health::{HealthInput, HealthVerdict, defensive_health};
use agent_dosimeter::reply::{Reply, reply_quality};
use agent_dosimeter::score::{Band, ContextItem, ContextSnapshot, composition_score};

// ---------------- F3 dose ----------------

#[test]
fn dose_empty_is_normal() {
    let d = dose_check("", "编排轮");
    assert_eq!(d.score, 0);
    assert_eq!(d.verdict, DoseVerdict::Normal);
}

#[test]
fn dose_counts_bytes_hashes_rounds() {
    // 20 KiB -> 2; 10 distinct hashes -> 2; 9 rounds -> 3; total 7 -> warning
    let mut t = "x".repeat(20 * 1024);
    for i in 0..10 {
        t.push_str(&format!(" commit a1b2c{i:02x} "));
    }
    t.push_str(" a1b2c00 "); // duplicate hash not counted twice
    t.push_str(&"编排轮 ".repeat(9));
    let d = dose_check(&t, "编排轮");
    assert_eq!(d.hash_generations, 10);
    assert_eq!(d.orchestration_entries, 9);
    assert_eq!(d.score, 2 + 2 + 3);
    assert_eq!(d.verdict, DoseVerdict::Warning);
}

#[test]
fn dose_propose_renewal_at_8() {
    let t = "y".repeat(80 * 1024);
    let d = dose_check(&t, "编排轮");
    assert_eq!(d.score, 8);
    assert_eq!(d.verdict, DoseVerdict::ProposeRenewal);
}

#[test]
fn dose_hash_must_be_word_bounded_and_lowercase() {
    let d = dose_check("abc1234 12345678 ABCDEFG zz9f8e7d6", "编排轮");
    assert_eq!(d.hash_generations, 1);
}

#[test]
fn dose_utf8_bytes_not_chars() {
    // 5120 Chinese chars = 15360 bytes -> 1
    let t = "剂".repeat(5120);
    let d = dose_check(&t, "编排轮");
    assert_eq!(d.bytes, 15360);
    assert_eq!(d.score, 1);
}

// ---------------- F4 composition score ----------------

fn item(kind: &str, text: &str) -> ContextItem {
    ContextItem {
        kind: kind.into(),
        text: text.into(),
        chars: None,
    }
}

#[test]
fn score_clean_small_context_is_high() {
    let snap = ContextSnapshot {
        session: Some("s".into()),
        summary_chars: 0,
        compactions: 0,
        items: vec![
            item("user", &"问题".repeat(200)),
            item("assistant", &"回答".repeat(300)),
            item("user", &"继续".repeat(200)),
            item("assistant", &"详细".repeat(300)),
        ],
    };
    let r = composition_score(&snap).unwrap();
    assert!(r.score >= 80.0, "{}", r.score);
    assert_eq!(r.band, Band::Clean);
}

#[test]
fn score_matches_reported_main_chat_band() {
    // Reconstruct the reported composition of the worst long session in the
    // source report: window 95,805 chars + summary 23,006; user 5.2%;
    // tool 34.8%; handoff 28.6%; injection 15.0%; developer 9.7%;
    // assistant 65 messages, 53 short; compactions 420. Reported 38.2.
    let window = 95_805usize;
    let pct = |p: f64| (window as f64 * p / 100.0).round() as usize;
    let mut items = vec![
        item("user", &"u".repeat(pct(5.2))),
        item("tool", &"t".repeat(pct(34.8))),
        item("handoff", &"h".repeat(pct(28.6))),
        item("injection", &"i".repeat(pct(15.0))),
        item("developer", &"d".repeat(pct(9.7))),
    ];
    // assistant share is the remainder (~6.7%)
    let used: usize = items.iter().map(|i| i.text.chars().count()).sum();
    let a_total = window - used;
    for k in 0..53 {
        let _ = k;
        items.push(item("assistant", &"a".repeat(20)));
    }
    let short_chars = 53 * 20;
    let long_each = (a_total - short_chars) / 12;
    for k in 0..12 {
        let extra = if k == 0 {
            (a_total - short_chars) % 12
        } else {
            0
        };
        items.push(item(
            "assistant",
            &format!("{}{}", "L".repeat(long_each + extra), k),
        ));
    }
    let snap = ContextSnapshot {
        session: Some("main".into()),
        summary_chars: 23_006,
        compactions: 420,
        items,
    };
    let r = composition_score(&snap).unwrap();
    assert!((r.score - 38.2).abs() < 3.0, "score {}", r.score);
    assert_eq!(r.band, Band::DefensiveRisk);
    assert!(
        r.dimensions
            .iter()
            .any(|d| d.name == "compactions" && d.points == 0.0)
    );
}

#[test]
fn score_empty_snapshot_is_error() {
    let snap = ContextSnapshot {
        session: None,
        summary_chars: 0,
        compactions: 0,
        items: vec![],
    };
    assert!(composition_score(&snap).is_err());
}

#[test]
fn score_dimension_interpolation_linear() {
    use agent_dosimeter::score::interp_lower_better;
    assert_eq!(interp_lower_better(5.0, 10.0, 60.0, 20.0), 20.0);
    assert_eq!(interp_lower_better(60.0, 10.0, 60.0, 20.0), 0.0);
    assert!((interp_lower_better(35.0, 10.0, 60.0, 20.0) - 10.0).abs() < 1e-9);
}

// ---------------- F5 defensive health ----------------

fn h(mean: f64, short: f64, handoff: f64, tools: f64) -> HealthInput {
    HealthInput {
        session: "s".into(),
        mean_reply_len: mean,
        short_reply_share: short,
        handoff_user_ratio: handoff,
        tools_per_turn: tools,
        mean_latency_s: None,
        fast_reply_share: None,
    }
}

#[test]
fn health_reproduces_observed_three_sessions() {
    // Values are the observed percentages from the source first-run table.
    assert_eq!(
        defensive_health(&h(825.0, 7.7, 78.7, 7.96)).verdict,
        HealthVerdict::Watch
    );
    assert_eq!(
        defensive_health(&h(328.0, 44.8, 29.1, 3.64)).verdict,
        HealthVerdict::DefensiveRisk
    );
    assert_eq!(
        defensive_health(&h(111.0, 78.6, 93.3, 1.44)).verdict,
        HealthVerdict::DefensiveRisk
    );
}

#[test]
fn health_accepts_fractions_and_percentages() {
    assert_eq!(
        defensive_health(&h(328.0, 0.448, 29.1, 3.64)).verdict,
        HealthVerdict::DefensiveRisk
    );
}

#[test]
fn health_tool_rate_near_zero_is_hard_risk() {
    let r = defensive_health(&h(900.0, 5.0, 1.0, 0.2));
    assert_eq!(r.verdict, HealthVerdict::DefensiveRisk);
    assert!(r.signals.iter().any(|s| s.contains("tool")));
}

#[test]
fn health_healthy_when_long_and_active() {
    assert_eq!(
        defensive_health(&h(700.0, 10.0, 2.0, 3.0)).verdict,
        HealthVerdict::Healthy
    );
}

// ---------------- F6 reply quality ----------------

#[test]
fn reply_quality_good_sample_passes() {
    let replies: Vec<Reply> = (0..10)
        .map(|_| Reply {
            text: format!("查证完毕：{}", "依据与下一步验收。".repeat(20)),
            ts: None,
        })
        .collect();
    let r = reply_quality(&replies).unwrap();
    assert!(r.failures.is_empty());
}

#[test]
fn reply_quality_all_acks_fail_both_rules() {
    let replies: Vec<Reply> = (0..10)
        .map(|_| Reply {
            text: "好的".into(),
            ts: None,
        })
        .collect();
    let r = reply_quality(&replies).unwrap();
    assert_eq!(r.failures.len(), 2);
    assert_eq!(r.short_ack_rate, 1.0);
}

#[test]
fn reply_quality_empty_is_error_not_green() {
    assert!(reply_quality(&[]).is_err());
    assert!(
        reply_quality(&[Reply {
            text: "   ".into(),
            ts: None
        }])
        .is_err()
    );
}

#[test]
fn reply_quality_median_even_count() {
    let mk = |n: usize| Reply {
        text: "字".repeat(n),
        ts: None,
    };
    let r = reply_quality(&[mk(40), mk(60), mk(100), mk(200)]).unwrap();
    assert_eq!(r.median_len, 80.0);
}
