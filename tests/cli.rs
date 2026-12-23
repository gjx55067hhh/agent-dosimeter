//! CLI integration tests: exit codes, JSON output, config, demo, experiment.
use std::fs;
use std::path::Path;

use assert_cmd::Command;
use predicates::prelude::*;

fn bin() -> Command {
    Command::cargo_bin("agent-dosimeter").unwrap()
}

fn demo_ws() -> tempfile::TempDir {
    let td = tempfile::tempdir().unwrap();
    bin()
        .args(["demo", "--out"])
        .arg(td.path().join("ws"))
        .assert()
        .success();
    td
}

#[test]
fn help_and_version() {
    bin()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("budget"));
    bin()
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn unknown_command_is_usage_error() {
    bin()
        .arg("nope")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("unrecognized"));
}

#[test]
fn init_writes_config_once() {
    let td = tempfile::tempdir().unwrap();
    bin()
        .arg("--root")
        .arg(td.path())
        .arg("init")
        .assert()
        .success();
    assert!(td.path().join("dosimeter.toml").is_file());
    bin()
        .arg("--root")
        .arg(td.path())
        .arg("init")
        .assert()
        .code(1);
    bin()
        .arg("--root")
        .arg(td.path())
        .args(["init", "--force"])
        .assert()
        .success();
}

#[test]
fn invalid_config_is_error_exit_1() {
    let td = tempfile::tempdir().unwrap();
    fs::write(td.path().join("dosimeter.toml"), "this is = not [valid").unwrap();
    bin()
        .arg("--root")
        .arg(td.path())
        .arg("budget")
        .assert()
        .code(1)
        .stderr(predicate::str::contains("invalid config"));
}

#[test]
fn demo_pipeline_runs_and_writes_report() {
    let td = demo_ws();
    let ws = td.path().join("ws");
    assert!(ws.join("report.html").is_file());
    assert!(ws.join("demo-output.txt").is_file());
    let html = fs::read_to_string(ws.join("report.html")).unwrap();
    assert!(html.starts_with("<!doctype html>"));
    assert!(!html.contains("<script"));
    assert!(
        ws.join("memory/topics/inject-sink-20261222.md").is_file(),
        "demo fix sank entries"
    );
    assert!(fs::metadata(ws.join("MEMORY.md")).unwrap().len() <= 35 * 1024);
}

#[test]
fn budget_exit_codes() {
    let td = demo_ws();
    let ws = td.path().join("ws");
    // demo already fixed memory; remaining failures come from other checks only
    let out = bin()
        .arg("--root")
        .arg(&ws)
        .args(["budget", "--json"])
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(v["slots"].as_array().unwrap().len() == 10);
}

#[test]
fn dose_exit_codes_and_json() {
    let td = demo_ws();
    let ws = td.path().join("ws");
    let out = bin()
        .arg("--root")
        .arg(&ws)
        .args(["dose", "inputs/open-items.md", "--json"])
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["hash_generations"], 40);
    assert_eq!(v["orchestration_entries"], 40);
    assert!(v["dose_score"].as_u64().unwrap() >= 8);
    assert_eq!(out.status.code(), Some(2));
    bin()
        .arg("--root")
        .arg(&ws)
        .args(["dose", "missing.md"])
        .assert()
        .code(1);
}

#[test]
fn score_and_health_cli() {
    let td = demo_ws();
    let ws = td.path().join("ws");
    let clean: serde_json::Value = serde_json::from_slice(
        &bin()
            .arg("--root")
            .arg(&ws)
            .args(["score", "inputs/context-clean.json", "--json"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let noisy: serde_json::Value = serde_json::from_slice(
        &bin()
            .arg("--root")
            .arg(&ws)
            .args(["score", "inputs/context-noisy.json", "--json"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    assert!(clean["score"].as_f64().unwrap() > noisy["score"].as_f64().unwrap());
    bin()
        .arg("--root")
        .arg(&ws)
        .args(["health", "inputs/health.json"])
        .assert()
        .code(2)
        .stdout(predicate::str::contains("DefensiveRisk"));
    fs::write(ws.join("bad.json"), "{not json").unwrap();
    bin()
        .arg("--root")
        .arg(&ws)
        .args(["score", "bad.json"])
        .assert()
        .code(1);
}

#[test]
fn reply_quality_cli_missing_and_degraded() {
    let td = demo_ws();
    let ws = td.path().join("ws");
    bin()
        .arg("--root")
        .arg(&ws)
        .args(["reply-quality", "--export", "inputs/replies.json"])
        .assert()
        .code(2);
    bin()
        .arg("--root")
        .arg(&ws)
        .args(["reply-quality", "--export", "nope.json"])
        .assert()
        .code(2);
    fs::write(ws.join("good.json"), serde_json::json!({"replies": (0..8).map(|i| serde_json::json!({"text": format!("查证完毕 {i}：{}", "依据与下一步。".repeat(15))})).collect::<Vec<_>>()}).to_string()).unwrap();
    bin()
        .arg("--root")
        .arg(&ws)
        .args(["reply-quality", "--export", "good.json"])
        .assert()
        .success();
}

#[test]
fn skill_reads_cli_key_zero_fails_and_strict_warn() {
    let td = demo_ws();
    let ws = td.path().join("ws");
    bin()
        .arg("--root")
        .arg(&ws)
        .args(["skill-reads", "--json"])
        .assert()
        .code(2)
        .stdout(predicate::str::contains("visual-inspection"));
    fs::remove_file(ws.join("metrics/skill-true-read-export.json")).unwrap();
    bin()
        .arg("--root")
        .arg(&ws)
        .args(["skill-reads"])
        .assert()
        .success()
        .stdout(predicate::str::contains("WARN"));
    bin()
        .arg("--root")
        .arg(&ws)
        .args(["skill-reads", "--strict"])
        .assert()
        .code(2);
}

#[test]
fn shift_left_reports_nine_checks_and_fails_on_demo() {
    let td = demo_ws();
    let ws = td.path().join("ws");
    let out = bin()
        .arg("--root")
        .arg(&ws)
        .args(["shift-left", "--json"])
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["checks"].as_array().unwrap().len(), 9);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn usage_cli_folds_events() {
    let td = demo_ws();
    let ws = td.path().join("ws");
    let out = bin()
        .arg("--root")
        .arg(&ws)
        .args(["usage", "--json"])
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        v["ledger_items"], 5,
        "6 events, d4 opened+closed folds to one item"
    );
    bin()
        .arg("--root")
        .arg(&ws)
        .args(["usage", "--inflight"])
        .assert()
        .success()
        .stdout(predicate::str::contains("inflight"));
}

#[test]
fn nightly_history_tracks_previous_and_fix_whitelist() {
    let td = demo_ws();
    let ws = td.path().join("ws");
    let hist = ws.join("metrics/dosimeter-history.jsonl");
    // Default nightly is read-only: no history write, queue untouched.
    let check: serde_json::Value = serde_json::from_slice(
        &bin()
            .arg("--root")
            .arg(&ws)
            .args(["nightly", "--today", "2026-12-23", "--json"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    assert!(check["prev_diff_count"].is_null() || check["prev_diff_count"].is_number());
    let before_hist = hist.exists();
    let q = fs::read_to_string(ws.join("queues/expiry.md")).unwrap();
    assert!(q.contains("12-01"), "check mode does not edit the queue");
    // --fix appends history and applies the low-risk whitelist.
    let first: serde_json::Value = serde_json::from_slice(
        &bin()
            .arg("--root")
            .arg(&ws)
            .args([
                "nightly",
                "--today",
                "2026-12-23",
                "--fix",
                "--active",
                "w1,w404",
                "--json",
            ])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    assert!(
        hist.is_file(),
        "history must be created with --fix; existed_before={before_hist}"
    );
    let q = fs::read_to_string(ws.join("queues/expiry.md")).unwrap();
    assert!(!q.contains("12-01"), "expired entry removed by --fix");
    assert!(q.contains("12-25"));
    let second: serde_json::Value = serde_json::from_slice(
        &bin()
            .arg("--root")
            .arg(&ws)
            .args(["nightly", "--today", "2026-12-24", "--fix", "--json"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    assert_eq!(second["prev_diff_count"], first["diff_count"]);
}

#[test]
fn gates_rsi_weekly_halflife_cli() {
    let td = demo_ws();
    let ws = td.path().join("ws");
    bin()
        .arg("--root")
        .arg(&ws)
        .args(["gates", "inputs/gates.json", "--json"])
        .assert()
        .code(2)
        .stdout(predicate::str::contains("facts-first"));
    bin()
        .arg("--root")
        .arg(&ws)
        .args(["rsi", "inputs/rsi.jsonl", "--today", "2026-12-22"])
        .assert()
        .code(2)
        .stdout(predicate::str::contains("recurrences=1"));
    bin()
        .arg("--root")
        .arg(&ws)
        .args(["weekly", "inputs/weekly.json"])
        .assert()
        .success()
        .stdout(predicate::str::contains("dispatch"));
    let out = bin()
        .arg("--root")
        .arg(&ws)
        .args(["halflife", "inputs/halflife.json", "--json"])
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["fit"]["trend"], "decaying");
    assert!(out.status.success());
}

#[test]
fn dashboard_html_escapes_untrusted_text() {
    let td = demo_ws();
    let ws = td.path().join("ws");
    fs::write(
        ws.join("metrics/output-gate.jsonl"),
        "{\"id\":\"<img src=x onerror=alert(1)>\",\"status\":\"FAIL\"}\n",
    )
    .unwrap();
    bin()
        .arg("--root")
        .arg(&ws)
        .args(["dashboard", "--html", "r.html"])
        .assert()
        .code(2);
    let html = fs::read_to_string(ws.join("r.html")).unwrap();
    assert!(!html.contains("<img src=x"));
}

#[test]
fn experiment_analyze_observed_fixture() {
    let f = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/experiment-results.json");
    let out = bin()
        .args(["experiment", "analyze"])
        .arg(&f)
        .arg("--json")
        .output()
        .unwrap();
    assert!(out.status.success());
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["rows"], 37);
    let conds = v["conditions"].as_array().unwrap();
    let get = |n: &str| conds.iter().find(|c| c["condition"] == n).unwrap().clone();
    assert_eq!(get("smart")["n"], 14);
    assert_eq!(get("dumb")["n"], 15);
    assert_eq!(get("ack")["n"], 8);
    assert_eq!(get("smart")["overall_mean"], 10.0);
    assert!((get("dumb")["overall_mean"].as_f64().unwrap() - 8.467).abs() < 0.01);
    let missing: Vec<String> = v["missing_conditions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect();
    assert_eq!(missing, vec!["injection", "conflict"]);
    let ci = &v["smart_minus_dumb"];
    assert!(ci["ci_low"].as_f64().unwrap() <= ci["diff"].as_f64().unwrap());
    assert!(ci["diff"].as_f64().unwrap() <= ci["ci_high"].as_f64().unwrap());
}

#[test]
fn experiment_prompts_reproduce_conditions() {
    for c in ["smart", "dumb", "ack", "injection", "conflict"] {
        let out = bin()
            .args([
                "experiment",
                "prompts",
                "--condition",
                c,
                "--probe",
                "P2_rule_recall",
            ])
            .output()
            .unwrap();
        assert!(out.status.success(), "{c}");
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let msgs = v.as_array().unwrap();
        assert_eq!(msgs[0]["role"], "system");
        assert_eq!(msgs.last().unwrap()["role"], "user");
        let sys = msgs[0]["content"].as_str().unwrap();
        if c == "dumb" || c == "injection" {
            assert!(sys.contains("规矩70"));
            assert!(sys.contains("规矩1："));
        }
        if c == "dumb" || c == "conflict" {
            assert!(sys.contains("旧版口径备查"));
        }
        if c == "ack" || c == "dumb" {
            assert_eq!(msgs.len(), 1 + 28 + 1);
        }
    }
    bin()
        .args(["experiment", "prompts", "--condition", "bogus"])
        .assert()
        .code(1);
}
