//! Zero-secret local demo (F17): builds a synthetic workspace that
//! exercises every check, including over-budget slots and risk sessions.

use std::fs;
use std::path::Path;

use crate::config::Config;

fn w(root: &Path, rel: &str, data: &str) -> std::io::Result<()> {
    let p = root.join(rel);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(p, data)
}

pub fn build_workspace(out: &Path) -> std::io::Result<()> {
    let cfg = Config::default();
    fs::create_dir_all(out)?;
    for s in &cfg.slots {
        w(out, &s.path, &format!("# {}\n- short entry.\n", s.name))?;
    }
    // memory: over 35 KiB with long entries, one protected rule, one short
    let long = |t: &str| format!("- **{t}**：当前状态句。{}尾。\n", "细节填充，".repeat(1500));
    let mut mem = String::from("# MEMORY.md\n");
    mem.push_str(&format!(
        "- **第一行铁律**：{}\n",
        "先查现成经验。".repeat(20)
    ));
    mem.push_str("- **短条目**：不动。\n");
    mem.push_str("- 指针 `~/memory/topics/exists.md` 与断链 `~/memory/topics/gone.md`\n");
    mem.push_str(&long("长条目甲"));
    mem.push_str(&long("长条目乙"));
    w(out, "MEMORY.md", &mem)?;
    let mut ali = String::from("# Alignment\n");
    ali.push_str(&format!(
        "Landscape paragraph. {}\n",
        "detail filler, ".repeat(800)
    ));
    w(out, "dreams/alignment/derived/ALIGNMENT_SYNTHESIS.md", &ali)?;
    w(out, "memory/topics/exists.md", "ok\n")?;
    w(
        out,
        &cfg.paths.expiry_queue,
        "- alpha-api 12-01 到期 → beta-api 12-25 到期 → gamma 03-01 到期。\n",
    )?;
    w(
        out,
        &cfg.paths.drift_register,
        "{\"item\":\"stale-route\",\"event\":\"add\"}\n{\"item\":\"fixed-one\",\"event\":\"add\"}\n{\"item\":\"fixed-one\",\"status\":\"closed\"}\n",
    )?;
    let now = chrono::Utc::now();
    let fmt = |mins: i64| {
        (now - chrono::Duration::minutes(mins)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    };
    let ledger = [
        format!("{{\"id\":\"d1\",\"status\":\"open\",\"pool\":\"worker\",\"model\":\"m1\",\"title\":\"前端页面验收\",\"worker_id\":\"w1\",\"opened_at\":\"{}\"}}", fmt(300)),
        format!("{{\"id\":\"d2\",\"status\":\"open\",\"pool\":\"subagent\",\"title\":\"爬虫抓网页\",\"worker_id\":\"w2\",\"opened_at\":\"{}\"}}", fmt(20)),
        format!("{{\"id\":\"d3\",\"status\":\"open\",\"pool\":\"browser\",\"model\":\"m2\",\"title\":\"browser check\",\"worker_id\":\"w3\",\"opened_at\":\"{}\"}}", fmt(5)),
        format!("{{\"id\":\"d4\",\"status\":\"open\",\"pool\":\"worker\",\"model\":\"m1\",\"opened_at\":\"{}\"}}", fmt(40)),
        format!("{{\"id\":\"d4\",\"status\":\"closed\",\"closed_at\":\"{}\"}}", fmt(10)),
        format!("{{\"id\":\"d5\",\"status\":\"closed\",\"pool\":\"worker\",\"model\":\"m1\",\"opened_at\":\"{}\",\"closed_at\":\"{}\"}}", fmt(200), fmt(120)),
    ]
    .join("\n");
    w(out, &cfg.paths.ledger, &(ledger + "\n"))?;
    for k in cfg.key_skills.iter().chain([&"demo-domain".to_string()]) {
        w(
            out,
            &format!("{}/{k}/SKILL.md", cfg.paths.skills_dir),
            "# skill\n",
        )?;
    }
    let mut reads = serde_json::Map::new();
    for (i, k) in cfg.key_skills.iter().enumerate() {
        reads.insert(k.clone(), if i == 1 { 0 } else { 4 }.into());
    }
    w(
        out,
        &cfg.paths.skill_reads_export,
        &serde_json::json!({"window": {"days": 7}, "reads": reads}).to_string(),
    )?;
    fs::create_dir_all(out.join(&cfg.paths.rsi_inbox))?;
    w(
        out,
        &format!("{}/week.md", cfg.paths.rsi_inbox),
        "rsi feedback\n",
    )?;
    w(
        out,
        &cfg.paths.output_gate_log,
        "{\"id\":\"o1\",\"status\":\"FAIL\",\"resolved\":false}\n{\"id\":\"o2\",\"status\":\"PASS\"}\n",
    )?;
    w(
        out,
        &cfg.paths.failure_ledger,
        "{\"classes\":{\"C1\":{\"count\":2,\"instances\":[1]}}}\n",
    )?;
    w(
        out,
        &cfg.paths.spawn_export,
        "{\"spawns\":[{\"worker_id\":\"w1\",\"dispatch_id\":\"d1\"},{\"worker_id\":\"w9\"}]}\n",
    )?;
    w(
        out,
        &cfg.paths.pool_manifest,
        &format!(
            "{{\"updated_at\":\"{}\",\"pools\":[{{\"name\":\"worker\",\"status\":\"busy\",\"assigned\":true,\"model\":\"m1\"}},{{\"name\":\"night\",\"status\":\"idle\",\"assigned\":true,\"model\":\"TBD\"}}]}}",
            fmt(10)
        ),
    )?;

    // analysis inputs
    let mk_items = |noise: bool| -> Vec<serde_json::Value> {
        let mut v = Vec::new();
        for i in 0..30 {
            if noise {
                v.push(
                    serde_json::json!({"kind":"handoff","text": format!("[交接] 水位更新 {i}")}),
                );
                v.push(serde_json::json!({"kind":"tool","text": "x".repeat(400)}));
                v.push(serde_json::json!({"kind":"assistant","text":"收到，继续盯。"}));
            } else {
                v.push(
                    serde_json::json!({"kind":"user","text": "请核对这一步的依据。".repeat(20)}),
                );
                v.push(serde_json::json!({"kind":"assistant","text": format!("查过了，依据如下：{}", "逐项对照并给出下一步。".repeat(20))}));
            }
        }
        v
    };
    w(out, "inputs/context-clean.json", &serde_json::json!({"session":"clean-demo","summary_chars":0,"compactions":0,"items":mk_items(false)}).to_string())?;
    w(out, "inputs/context-noisy.json", &serde_json::json!({"session":"noisy-demo","summary_chars":23006,"compactions":120,"items":mk_items(true)}).to_string())?;
    w(
        out,
        "inputs/health.json",
        &serde_json::json!({"sessions":[
            {"session":"main-demo","mean_reply_len":825,"short_reply_share":7.7,"handoff_user_ratio":78.7,"tools_per_turn":7.96},
            {"session":"lane-b-demo","mean_reply_len":328,"short_reply_share":44.8,"handoff_user_ratio":29.1,"tools_per_turn":3.64},
            {"session":"lane-c-demo","mean_reply_len":111,"short_reply_share":78.6,"handoff_user_ratio":93.3,"tools_per_turn":1.44}
        ]})
        .to_string(),
    )?;
    let mut dose = String::from("# open items\n");
    for i in 0..40 {
        dose.push_str(&format!(
            "- item {i} 编排轮 commit {:07x} {}\n",
            0xa00000 + i,
            "状态说明".repeat(30)
        ));
    }
    w(out, "inputs/open-items.md", &dose)?;
    w(out, "inputs/replies.json", &serde_json::json!({"replies":[{"text":"好的"},{"text":"收到"},{"text":"查证完毕：依据与下一步验收。".repeat(6)},{"text":"明白"}]}).to_string())?;
    w(
        out,
        "inputs/rsi.jsonl",
        concat!(
            "{\"id\":\"r1\",\"date\":\"2026-11-01\",\"class\":\"C3\",\"root_cause\":\"route-miss\",\"stations\":[\"output\",\"verdict\",\"attribution\",\"encoding\",\"verification\"],\"layer\":\"text\",\"persisted\":true,\"attribution_correct\":true,\"status\":\"verified\"}\n",
            "{\"id\":\"r2\",\"date\":\"2026-12-02\",\"class\":\"C3\",\"root_cause\":\"route-miss\",\"stations\":[\"output\",\"verdict\"],\"layer\":\"text\",\"persisted\":false,\"attribution_correct\":true,\"status\":\"open\",\"repeated_instruction\":true}\n",
            "{\"id\":\"r3\",\"date\":\"2026-12-03\",\"class\":\"C5\",\"root_cause\":\"missing-fact\",\"stations\":[\"output\",\"verdict\",\"attribution\",\"encoding\"],\"layer\":\"lint\",\"persisted\":true,\"attribution_correct\":false,\"status\":\"encoded\"}\n"
        ),
    )?;
    w(
        out,
        "inputs/gates.json",
        &serde_json::json!({"rules":[{"id":"facts-first","gate":"audit","enforcement":"prose"},{"id":"slot-budget","gate":"knowledge","enforcement":"script"}],
          "turns":[{"id":"t1","claims":[{"text":"disk has 100G","kind":"capacity"}],"acceptance_report":"looks fine","announced_actions":["deploy"],"started_actions":[]},
                   {"id":"t2","claims":[{"text":"tests pass","kind":"fact","evidence":{"type":"reading","ref":"cargo test output"}}],"acceptance_report":"逐项核对\n裁决：合格，差异 0 条","files_created_for_user":[],"user_requested_file":false}]})
        .to_string(),
    )?;
    w(
        out,
        "inputs/weekly.json",
        &serde_json::json!({"expected_uploads":5,"received_uploads":4,"events":[
            {"surface":"dispatch","opportunities":10,"compliant":1,"rsi":true,"root_cause":"a","layer":"L1","fix_status":"encoded"},
            {"surface":"dispatch","opportunities":0,"compliant":0,"rsi":true,"root_cause":"a","layer":"L1","fix_status":"verified"},
            {"surface":"routing","opportunities":8,"compliant":7,"rsi":false}],
          "previous":[{"surface":"dispatch","opportunities":10,"compliant":3}]})
        .to_string(),
    )?;
    let samples: Vec<serde_json::Value> = (0..12).map(|i| serde_json::json!({"t_hours": i as f64 * 2.0, "value": 90.0 * 0.5f64.powf(i as f64 * 2.0 / 6.0) + 5.0})).collect();
    w(
        out,
        "inputs/halflife.json",
        &serde_json::json!({"samples": samples}).to_string(),
    )?;
    w(out, "dosimeter.toml", &cfg.to_toml())?;
    Ok(())
}
