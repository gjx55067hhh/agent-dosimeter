//! Tests for the one-click session IQ command (iq) and for framework-agnostic
//! injection slot configuration. Written before the implementation
//! (red-before-green).

use std::fs;
use std::path::Path;

use assert_cmd::Command;
use serde_json::Value;

fn bin() -> Command {
    Command::cargo_bin("agent-dosimeter").unwrap()
}

fn manifest() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn run(args: &[&str]) -> (i32, String, String) {
    let o = bin().args(args).output().unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

fn run_stdin(args: &[&str], input: &str) -> (i32, String, String) {
    let o = bin().args(args).write_stdin(input).output().unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

fn json_of(args: &[&str]) -> (i32, Value) {
    let (code, out, err) = run(args);
    let v: Value = serde_json::from_str(&out).unwrap_or_else(|e| {
        panic!("not JSON ({e}): args={args:?} code={code} out={out} err={err}")
    });
    (code, v)
}

fn write(dir: &Path, name: &str, body: &str) -> String {
    let p = dir.join(name);
    fs::write(&p, body).unwrap();
    p.to_str().unwrap().to_string()
}

fn long(prefix: &str, n: usize) -> String {
    let mut s = String::from(prefix);
    while s.chars().count() < n {
        s.push_str(" detail about the requested change and its verification");
    }
    s
}

/// A clean multi-turn coding transcript in Claude Code JSONL shape.
fn clean_claude_jsonl() -> String {
    let mut lines = Vec::new();
    for i in 0..12 {
        lines.push(
            serde_json::json!({"type":"user","message":{"role":"user","content":
                format!("Step {i}: {}", long("please check why the parser drops the last row", 260))}})
            .to_string(),
        );
        lines.push(
            serde_json::json!({"type":"assistant","message":{"role":"assistant","content":[
                {"type":"text","text": format!("Finding {i}: {}", long("the loop stops one element early", 320))},
                {"type":"tool_use","id": format!("t{i}"), "name":"Read","input":{"file_path":"src/parser.rs"}}
            ]}})
            .to_string(),
        );
        lines.push(
            serde_json::json!({"type":"user","message":{"role":"user","content":[
                {"type":"tool_result","tool_use_id": format!("t{i}"), "content": format!("fn parse_{i}() {{}}")}
            ]}})
            .to_string(),
        );
    }
    lines.join("\n")
}

/// A degraded transcript: handoff chatter, huge duplicated tool receipts,
/// short acknowledgements and repeated compactions.
fn degraded_jsonl() -> String {
    let mut lines = Vec::new();
    let receipt = "x".repeat(1500);
    for i in 0..30 {
        lines.push(
            serde_json::json!({"type":"user","message":{"role":"user","content":
                format!("[handoff] worker status update {i}")}})
            .to_string(),
        );
        lines.push(
            serde_json::json!({"type":"user","message":{"role":"user","content":[
                {"type":"tool_result","tool_use_id":"t","content": receipt}
            ]}})
            .to_string(),
        );
        lines.push(
            serde_json::json!({"type":"assistant","message":{"role":"assistant","content":[
                {"type":"text","text":"ok, continuing."}
            ]}})
            .to_string(),
        );
        if i % 3 == 0 {
            lines.push(
                serde_json::json!({"type":"system","subtype":"compact_boundary","content":"Conversation compacted"})
                    .to_string(),
            );
        }
    }
    lines.join("\n")
}

fn pct(v: &Value) -> f64 {
    v["iq_percent"].as_f64().expect("iq_percent number")
}

fn assert_report_shape(v: &Value) {
    let p = pct(v);
    assert!((0.0..=100.0).contains(&p), "iq_percent out of range: {p}");
    assert_eq!(v["score"].as_f64().unwrap(), p, "score mirrors iq_percent");
    for k in [
        "band",
        "verdict",
        "health",
        "deductions",
        "suggestions",
        "metrics",
        "input_format",
    ] {
        assert!(v.get(k).is_some(), "missing key {k} in {v}");
    }
    assert!(v["deductions"].is_array());
    assert!(v["suggestions"].is_array());
    assert!(v["metrics"].is_object());
}

// ---------------------------------------------------------------- demo

#[test]
fn iq_demo_human_readout_is_scannable() {
    let (code, out, err) = run(&["iq", "--demo"]);
    assert_eq!(code, 0, "stdout={out} stderr={err}");
    assert!(out.contains("Session IQ:"), "{out}");
    assert!(out.contains('%'), "{out}");
    assert!(out.contains("/ 100"), "{out}");
    let lower = out.to_lowercase();
    assert!(
        lower.contains("degraded") || lower.contains("defensive") || lower.contains("critical"),
        "demo defaults to a degraded sample: {out}"
    );
    assert!(lower.contains("deduction"), "{out}");
    assert!(lower.contains("suggest"), "{out}");
    assert!(lower.contains("occupancy"), "{out}");
}

#[test]
fn iq_demo_json_has_full_structure() {
    let (code, v) = json_of(&["iq", "--demo", "--json"]);
    assert_eq!(code, 0);
    assert_report_shape(&v);
    assert!(pct(&v) < 80.0, "degraded demo should not be healthy: {v}");
    assert!(!v["deductions"].as_array().unwrap().is_empty());
    assert!(!v["suggestions"].as_array().unwrap().is_empty());
    let lost: Vec<f64> = v["deductions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["points_lost"].as_f64().unwrap())
        .collect();
    assert!(lost.windows(2).all(|w| w[0] >= w[1]), "{lost:?}");
    assert!(v["demo"]["clean"]["iq_percent"].as_f64().unwrap() > pct(&v));
}

#[test]
fn iq_demo_clean_sample_is_healthy() {
    let (code, v) = json_of(&["iq", "--demo", "clean", "--json"]);
    assert_eq!(code, 0);
    assert_report_shape(&v);
    assert!(pct(&v) >= 80.0, "{v}");
    assert_eq!(v["band"], "healthy");
}

#[test]
fn iq_demo_conflicts_with_file() {
    let (code, _o, err) = run(&["iq", "--demo", "some-file.json"]);
    assert_ne!(code, 0);
    assert!(!err.contains("panicked"), "{err}");
}

#[test]
fn iq_without_input_is_a_clean_error() {
    let (code, _o, err) = run(&["iq"]);
    assert_ne!(code, 0);
    assert!(err.contains("--demo"), "{err}");
    assert!(!err.contains("panicked"), "{err}");
}

// ---------------------------------------------------------------- native JSON

#[test]
fn iq_native_clean_snapshot_matches_score_engine() {
    let f = manifest().join("evidence/demo-outputs/inputs/context-clean.json");
    let f = f.to_str().unwrap();
    let (code, v) = json_of(&["iq", f, "--json"]);
    assert_eq!(code, 0);
    assert_report_shape(&v);
    assert_eq!(v["input_format"], "native_snapshot");
    let (_c, score_out, _e) = run(&["score", f, "--json"]);
    let s: Value = serde_json::from_str(&score_out).unwrap();
    assert_eq!(v["score"], s["score"], "iq reuses the composition score");
    assert_eq!(pct(&v), 95.0);
    assert_eq!(v["band"], "healthy");
}

#[test]
fn iq_native_noisy_snapshot_is_degraded() {
    let f = manifest().join("evidence/demo-outputs/inputs/context-noisy.json");
    let (code, v) = json_of(&["iq", f.to_str().unwrap(), "--json"]);
    assert_eq!(code, 0);
    assert_report_shape(&v);
    assert_eq!(pct(&v), 42.0);
    assert_eq!(v["band"], "defensive_risk");
    let reasons: Vec<String> = v["deductions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["dimension"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(reasons[0], "signal_share", "{reasons:?}");
}

#[test]
fn iq_native_health_aggregates_are_supported() {
    let f = manifest().join("evidence/demo-outputs/inputs/health.json");
    let td = tempfile::tempdir().unwrap();
    let d: Value = serde_json::from_str(&fs::read_to_string(&f).unwrap()).unwrap();
    let one = d["sessions"][2].clone();
    let p = write(td.path(), "one.json", &one.to_string());
    let (code, v) = json_of(&["iq", &p, "--json"]);
    assert_eq!(code, 0);
    assert_report_shape(&v);
    assert_eq!(v["input_format"], "native_health");
    assert_eq!(v["health"]["verdict"], "defensive_risk");
    assert_ne!(v["band"], "healthy");
}

// ---------------------------------------------------------------- transcripts

#[test]
fn iq_clean_claude_code_jsonl_scores_higher_than_degraded() {
    let td = tempfile::tempdir().unwrap();
    let clean = write(td.path(), "clean.jsonl", &clean_claude_jsonl());
    let bad = write(td.path(), "bad.jsonl", &degraded_jsonl());
    let (c1, a) = json_of(&["iq", &clean, "--json"]);
    let (c2, b) = json_of(&["iq", &bad, "--json"]);
    assert_eq!(c1, 0);
    assert_eq!(c2, 0);
    assert_report_shape(&a);
    assert_report_shape(&b);
    assert_eq!(a["input_format"], "jsonl_transcript");
    assert!(
        pct(&a) > pct(&b),
        "clean {} vs degraded {}",
        pct(&a),
        pct(&b)
    );
    assert!(pct(&a) >= 65.0, "{a}");
    assert!(pct(&b) < 65.0, "{b}");
    assert!(b["metrics"]["compactions"].as_u64().unwrap() >= 10, "{b}");
    assert!(b["metrics"]["tool_share"].as_f64().unwrap() > 0.5, "{b}");
    assert!(a["metrics"]["turns"].as_u64().unwrap() >= 24, "{a}");
}

#[test]
fn iq_openai_chat_array_and_messages_object() {
    let td = tempfile::tempdir().unwrap();
    let mut msgs =
        vec![serde_json::json!({"role":"system","content":"You are a coding assistant."})];
    for i in 0..8 {
        msgs.push(serde_json::json!({"role":"user","content": format!("Question {i}: {}", long("explain the failing test", 240))}));
        msgs.push(serde_json::json!({"role":"assistant","content": format!("Answer {i}: {}", long("the assertion compares lengths", 300)),
            "tool_calls":[{"id":"c","type":"function","function":{"name":"grep","arguments":"{}"}}]}));
        msgs.push(serde_json::json!({"role":"tool","tool_call_id":"c","content":"src/lib.rs:10"}));
    }
    let arr = write(
        td.path(),
        "chat.json",
        &Value::Array(msgs.clone()).to_string(),
    );
    let obj = write(
        td.path(),
        "chat-obj.json",
        &serde_json::json!({"messages": msgs}).to_string(),
    );
    let (c1, a) = json_of(&["iq", &arr, "--json"]);
    let (c2, b) = json_of(&["iq", &obj, "--json"]);
    assert_eq!(c1, 0, "{a}");
    assert_eq!(c2, 0, "{b}");
    assert_eq!(a["input_format"], "json_transcript");
    assert_eq!(a["score"], b["score"]);
    assert!(pct(&a) >= 65.0, "{a}");
}

#[test]
fn iq_codex_rollout_jsonl() {
    let td = tempfile::tempdir().unwrap();
    let mut lines = vec![
        serde_json::json!({"timestamp":"2026-12-01T00:00:00Z","type":"session_meta","payload":{"id":"s"}})
            .to_string(),
    ];
    for i in 0..10 {
        lines.push(serde_json::json!({"type":"response_item","payload":{"type":"message","role":"user",
            "content":[{"type":"input_text","text": format!("Task {i}: {}", long("rename the module", 220))}]}}).to_string());
        lines.push(serde_json::json!({"type":"response_item","payload":{"type":"function_call","name":"shell","arguments":"{\"command\":[\"ls\"]}"}}).to_string());
        lines.push(serde_json::json!({"type":"response_item","payload":{"type":"function_call_output","call_id":"c","output":"src\nCargo.toml"}}).to_string());
        lines.push(serde_json::json!({"type":"response_item","payload":{"type":"message","role":"assistant",
            "content":[{"type":"output_text","text": format!("Done {i}: {}", long("renamed and rebuilt", 260))}]}}).to_string());
        lines.push(
            serde_json::json!({"type":"event_msg","payload":{"type":"token_count","info":{}}})
                .to_string(),
        );
    }
    let p = write(td.path(), "rollout.jsonl", &lines.join("\n"));
    let (code, v) = json_of(&["iq", &p, "--json"]);
    assert_eq!(code, 0, "{v}");
    assert_report_shape(&v);
    assert_eq!(v["input_format"], "jsonl_transcript");
    assert!(v["metrics"]["tool_share"].as_f64().unwrap() > 0.0, "{v}");
    assert!(pct(&v) >= 65.0, "{v}");
}

#[test]
fn iq_plain_markdown_transcript() {
    let td = tempfile::tempdir().unwrap();
    let mut md = String::from("# Session export\n\n");
    for i in 0..10 {
        md.push_str(&format!(
            "## User\n\nRequest {i}: {}\n\n## Assistant\n\nReply {i}: {}\n\n{}\n\n",
            long("please review the migration", 220),
            long("reviewed, the migration is reversible", 300),
            "~~~text\ntool output line\n~~~"
        ));
    }
    let p = write(td.path(), "session.md", &md);
    let (code, v) = json_of(&["iq", &p, "--json"]);
    assert_eq!(code, 0, "{v}");
    assert_report_shape(&v);
    assert_eq!(v["input_format"], "text_transcript");
    assert!(v["metrics"]["turns"].as_u64().unwrap() >= 20, "{v}");

    let (code, out, _e) = run(&["iq", &p]);
    assert_eq!(code, 0);
    assert!(out.contains("Session IQ:"), "{out}");
}

#[test]
fn iq_reads_stdin_with_dash() {
    let (code, out, err) = run_stdin(&["iq", "-", "--json"], &clean_claude_jsonl());
    assert_eq!(code, 0, "{err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_report_shape(&v);
    assert_eq!(v["input_format"], "jsonl_transcript");
    assert_eq!(v["source"], "stdin");

    let native =
        fs::read_to_string(manifest().join("evidence/demo-outputs/inputs/context-clean.json"))
            .unwrap();
    let (code, out, _e) = run_stdin(&["iq", "-", "--json"], &native);
    assert_eq!(code, 0);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["input_format"], "native_snapshot");
    assert_eq!(pct(&v), 95.0);
}

// ---------------------------------------------------------------- flags

#[test]
fn iq_window_chars_changes_occupancy_and_zero_is_rejected() {
    let td = tempfile::tempdir().unwrap();
    let p = write(td.path(), "c.jsonl", &clean_claude_jsonl());
    let (_c, a) = json_of(&["iq", &p, "--json"]);
    let (_c, b) = json_of(&["iq", &p, "--json", "--window-chars", "20000"]);
    assert_eq!(a["metrics"]["window_limit_chars"], 200000);
    assert_eq!(b["metrics"]["window_limit_chars"], 20000);
    assert!(
        b["metrics"]["window_occupancy"].as_f64().unwrap()
            > a["metrics"]["window_occupancy"].as_f64().unwrap()
    );
    let (code, _o, err) = run(&["iq", &p, "--window-chars", "0"]);
    assert_ne!(code, 0);
    assert!(err.contains("--window-chars"), "{err}");
    assert!(!err.contains("panicked"), "{err}");
}

#[test]
fn iq_strict_exit_codes() {
    let clean = manifest().join("evidence/demo-outputs/inputs/context-clean.json");
    let noisy = manifest().join("evidence/demo-outputs/inputs/context-noisy.json");
    let (c, _o, _e) = run(&["iq", clean.to_str().unwrap(), "--strict"]);
    assert_eq!(c, 0);
    let (c, _o, _e) = run(&["iq", noisy.to_str().unwrap(), "--strict"]);
    assert_eq!(c, 1);
    let (c, _o, _e) = run(&["iq", noisy.to_str().unwrap()]);
    assert_eq!(c, 0);
    let (c, _o, _e) = run(&["iq", "--demo", "--strict"]);
    assert_eq!(c, 1);
}

// ---------------------------------------------------------------- adversarial

#[test]
fn iq_empty_file_is_a_clean_error() {
    let td = tempfile::tempdir().unwrap();
    let p = write(td.path(), "empty.jsonl", "\n  \n");
    let (code, _o, err) = run(&["iq", &p]);
    assert_ne!(code, 0);
    assert!(err.to_lowercase().contains("empty"), "{err}");
    assert!(!err.contains("panicked"), "{err}");
    let (code, _o, err) = run_stdin(&["iq", "-"], "");
    assert_ne!(code, 0);
    assert!(!err.contains("panicked"), "{err}");
}

#[test]
fn iq_malformed_json_and_jsonl_are_clean_errors() {
    let td = tempfile::tempdir().unwrap();
    let p = write(td.path(), "broken.json", "{\"items\": [{\"kind\": \"user\"");
    let (code, _o, err) = run(&["iq", &p]);
    assert_ne!(code, 0);
    assert!(err.to_lowercase().contains("json"), "{err}");
    assert!(!err.contains("panicked"), "{err}");

    let p = write(
        td.path(),
        "broken.jsonl",
        "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"hi\"}}\n{\"type\":\"assistant\",\"message\":\n",
    );
    let (code, _o, err) = run(&["iq", &p]);
    assert_ne!(code, 0);
    assert!(err.contains("line 2"), "{err}");
    assert!(!err.contains("panicked"), "{err}");

    let p = write(td.path(), "noitems.json", "{\"items\": []}");
    let (code, _o, err) = run(&["iq", &p]);
    assert_ne!(code, 0);
    assert!(!err.contains("panicked"), "{err}");
}

#[test]
fn iq_nonexistent_file_is_a_clean_error() {
    let (code, _o, err) = run(&["iq", "definitely-missing-session.jsonl"]);
    assert_ne!(code, 0);
    assert!(err.contains("definitely-missing-session.jsonl"), "{err}");
    assert!(!err.contains("panicked"), "{err}");
}

#[test]
fn iq_huge_duplicate_noise_scores_low_without_panic() {
    let td = tempfile::tempdir().unwrap();
    let block = "duplicated tool receipt line\n".repeat(200);
    let mut lines = Vec::new();
    for _ in 0..400 {
        lines.push(serde_json::json!({"role":"tool","content": block}).to_string());
        lines.push(serde_json::json!({"role":"assistant","content":"ok"}).to_string());
    }
    let p = write(td.path(), "huge.jsonl", &lines.join("\n"));
    let (code, v) = json_of(&["iq", &p, "--json"]);
    assert_eq!(code, 0, "{v}");
    assert_report_shape(&v);
    assert!(pct(&v) < 50.0, "{v}");
    assert!(
        v["metrics"]["duplicate_share"].as_f64().unwrap() > 0.9,
        "{v}"
    );
}

#[test]
fn iq_is_read_only_and_deterministic() {
    let td = tempfile::tempdir().unwrap();
    let p = write(td.path(), "c.jsonl", &clean_claude_jsonl());
    let before = fs::read(&p).unwrap();
    let (_c, a, _e1) = run(&["iq", &p, "--json"]);
    let (_c, b, _e2) = run(&["iq", &p, "--json"]);
    assert_eq!(a, b);
    assert_eq!(before, fs::read(&p).unwrap());
    assert_eq!(fs::read_dir(td.path()).unwrap().count(), 1);
}

// ---------------------------------------------------------------- slots

#[test]
fn budget_accepts_arbitrary_slot_counts_from_config() {
    for n in [1usize, 2, 3, 5] {
        let td = tempfile::tempdir().unwrap();
        let mut cfg = String::new();
        for i in 0..n {
            let name = format!("slot{i}.md");
            fs::write(td.path().join(&name), "rules\n").unwrap();
            cfg.push_str(&format!(
                "[[slots]]\nname = \"S{i}\"\npath = \"{name}\"\nbudget_bytes = 4096\n\n"
            ));
        }
        fs::write(td.path().join("dosimeter.toml"), cfg).unwrap();
        let o = bin()
            .args(["--root", td.path().to_str().unwrap(), "--json", "budget"])
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let v: Value = serde_json::from_slice(&o.stdout).unwrap();
        assert_eq!(v["slots"].as_array().unwrap().len(), n);
        assert_eq!(v["status"], "PASS");
    }
}

#[test]
fn budget_flags_over_budget_custom_slot() {
    let td = tempfile::tempdir().unwrap();
    fs::write(td.path().join("CLAUDE.md"), "x".repeat(5000)).unwrap();
    fs::write(td.path().join("AGENTS.md"), "small").unwrap();
    fs::write(
        td.path().join("dosimeter.toml"),
        "[[slots]]\nname = \"CLAUDE\"\npath = \"CLAUDE.md\"\nbudget_bytes = 4096\n\n[[slots]]\nname = \"AGENTS\"\npath = \"AGENTS.md\"\nbudget_bytes = 4096\n",
    )
    .unwrap();
    let o = bin()
        .args(["--root", td.path().to_str().unwrap(), "--json", "budget"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["slots"].as_array().unwrap().len(), 2);
}

#[test]
fn examples_include_custom_slot_config() {
    let p = manifest().join("examples/dosimeter.custom-slots.toml");
    let text = fs::read_to_string(&p).expect("examples/dosimeter.custom-slots.toml");
    let slots = text.matches("[[slots]]").count();
    assert!(
        slots >= 2 && slots != 10,
        "custom example slot count {slots}"
    );
}

// ---------------------------------------------------------------- docs

#[test]
fn readmes_document_iq_and_configurable_slots() {
    for name in ["README.md", "README.zh-CN.md"] {
        let text = fs::read_to_string(manifest().join(name)).unwrap();
        assert!(text.contains("agent-dosimeter iq"), "{name} documents iq");
        assert!(text.contains("iq --demo"), "{name} documents iq --demo");
        assert!(
            text.contains("[[slots]]"),
            "{name} shows a slot config example"
        );
        assert!(
            !text.contains("Ten slots, each") && !text.contains("十个槽位各有"),
            "{name} still frames the slot count as fixed"
        );
        let lower = text.to_lowercase();
        assert!(
            lower.contains("claude code") && lower.contains("codex") && lower.contains("opencode"),
            "{name} names common agent frameworks for slot configuration"
        );
    }
    let help = run(&["--help"]).1;
    assert!(help.contains("iq"), "{help}");
    assert!(!help.contains("Ten-slot"), "{help}");
    let iq_help = run(&["iq", "--help"]).1;
    assert!(iq_help.contains("--demo"), "{iq_help}");
    assert!(iq_help.contains("--window-chars"), "{iq_help}");
    assert!(iq_help.contains("--strict"), "{iq_help}");
}

#[test]
fn version_is_bumped_consistently() {
    let cargo = fs::read_to_string(manifest().join("Cargo.toml")).unwrap();
    assert!(cargo.contains("version = \"0.2.0\""), "{cargo}");
    let (_c, out, _e) = run(&["--version"]);
    assert!(out.contains("0.2.0"), "{out}");
    let log = fs::read_to_string(manifest().join("CHANGELOG.md")).unwrap();
    assert!(log.contains("## 0.2.0"), "changelog");
}
