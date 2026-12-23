//! Adversarial and edge-case tests: malformed input, encoding, permissions,
//! concurrency, parity with the Python source guard, scale.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as Proc;

use agent_dosimeter::config::Config;
use agent_dosimeter::inject::{GuardMode, clause_cap, guard, make_stub};
use assert_cmd::Command;
use predicates::boolean::PredicateBooleanExt;

fn bin() -> Command {
    Command::cargo_bin("agent-dosimeter").unwrap()
}

fn fixture(root: &Path, mem: &str, align: &str) {
    fs::create_dir_all(root.join("dreams/alignment/derived")).unwrap();
    fs::write(root.join("MEMORY.md"), mem).unwrap();
    fs::write(
        root.join("dreams/alignment/derived/ALIGNMENT_SYNTHESIS.md"),
        align,
    )
    .unwrap();
}

fn long_mem(title: &str, n: usize) -> String {
    format!("- **{title}**：当前状态句。{}尾。", "细节填充，".repeat(n))
}

#[test]
fn clause_cap_never_splits_multibyte_and_respects_cap() {
    for cap in [0usize, 1, 2, 3, 5, 23, 24, 50, 299] {
        for s in [
            "汉字汉字汉字汉字汉字汉字汉字汉字汉字",
            "abc def ghi jkl mno pqr stu vwx yz abc def",
            "混合mixed，分句；更多内容。结束——",
        ] {
            let out = clause_cap(s, cap);
            assert!(
                out.len() <= cap.max(0) || s.len() <= cap,
                "cap {cap}: {out:?}"
            );
            assert!(
                s.starts_with(out.trim_end_matches(['，', ',', '、', '；', ';']))
                    || out.is_empty()
                    || s.contains(&out),
                "{out:?}"
            );
        }
    }
}

#[test]
fn stub_for_plain_and_bullet_lines() {
    let s = make_stub(
        "- plain bullet without bold. second sentence here.",
        "~/a/b.md",
    );
    assert!(s.starts_with("- plain bullet without bold"));
    assert!(s.ends_with("（细节下沉 `~/a/b.md`）"));
    let s = make_stub("paragraph line. next.", "~/p.md");
    assert!(s.starts_with("paragraph line."));
}

#[test]
fn guard_invalid_utf8_is_error_exit_3_and_other_slot_processed() {
    let td = tempfile::tempdir().unwrap();
    let root = td.path();
    fixture(root, "", "");
    fs::write(root.join("MEMORY.md"), vec![0xff, 0xfe, b'a']).unwrap();
    let ali = format!(
        "# A\n{}\n{}\n",
        "段落内容，".repeat(900),
        "另一段，".repeat(900)
    );
    fs::write(
        root.join("dreams/alignment/derived/ALIGNMENT_SYNTHESIS.md"),
        ali,
    )
    .unwrap();
    let r = guard(root, &Config::default(), GuardMode::Fix, "2026-12-22", 512).unwrap();
    assert_eq!(r.slots[0].status, "error");
    assert_eq!(r.exit_code(), 3);
    assert_eq!(
        fs::read(root.join("MEMORY.md")).unwrap(),
        vec![0xff, 0xfe, b'a']
    );
}

#[test]
fn guard_crlf_input_does_not_panic() {
    let td = tempfile::tempdir().unwrap();
    let root = td.path();
    let mem = format!(
        "# M\r\n{}\r\n{}\r\n",
        long_mem("甲", 1500),
        long_mem("乙", 1500)
    );
    fixture(root, &mem, "# A\nsmall\n");
    let r = guard(root, &Config::default(), GuardMode::Fix, "2026-12-22", 512).unwrap();
    assert!(
        matches!(r.slots[0].status.as_str(), "fixed" | "over_unfixable"),
        "{:?}",
        r.slots[0]
    );
    if r.slots[0].status == "fixed" {
        let after = fs::read_to_string(root.join("MEMORY.md")).unwrap();
        assert!(
            !after.contains('\r'),
            "CRLF input must be rewritten as LF to match the Python guard"
        );
    }
}

#[test]
fn guard_scales_to_large_files_quickly() {
    let td = tempfile::tempdir().unwrap();
    let root = td.path();
    let mut mem = String::from("# M\n");
    for i in 0..150 {
        mem.push_str(&long_mem(&format!("条目{i}"), 1500));
        mem.push('\n');
    }
    assert!(mem.len() > 3_000_000);
    fixture(root, &mem, "# A\n");
    let t0 = std::time::Instant::now();
    let r = guard(root, &Config::default(), GuardMode::Fix, "2026-12-22", 512).unwrap();
    assert_eq!(r.slots[0].status, "fixed", "{:?}", r.slots[0]);
    assert!(fs::metadata(root.join("MEMORY.md")).unwrap().len() <= 35 * 1024);
    assert!(t0.elapsed().as_secs() < 20, "took {:?}", t0.elapsed());
}

#[cfg(unix)]
#[test]
fn guard_readonly_target_reports_error_and_keeps_original() {
    use std::os::unix::fs::PermissionsExt;
    let uid: u32 = fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find(|l| l.starts_with("Uid:"))
        .and_then(|l| l.split_whitespace().nth(2))
        .unwrap()
        .parse()
        .unwrap();
    if uid == 0 {
        return; // root bypasses permission bits
    }
    let td = tempfile::tempdir().unwrap();
    let root = td.path();
    fixture(
        root,
        &format!("{}\n{}\n", long_mem("甲", 1500), long_mem("乙", 1500)),
        "# A\n",
    );
    let before = fs::read(root.join("MEMORY.md")).unwrap();
    fs::set_permissions(root, fs::Permissions::from_mode(0o555)).unwrap();
    let r = guard(root, &Config::default(), GuardMode::Fix, "2026-12-22", 512).unwrap();
    fs::set_permissions(root, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(r.slots[0].status, "error", "{:?}", r.slots[0]);
    assert_eq!(r.exit_code(), 3);
    assert_eq!(fs::read(root.join("MEMORY.md")).unwrap(), before);
}

#[test]
fn guard_concurrent_checks_are_consistent_and_readonly() {
    let td = tempfile::tempdir().unwrap();
    let root = td.path().to_path_buf();
    fixture(
        &root,
        &format!("{}\n{}\n", long_mem("甲", 1500), long_mem("乙", 1500)),
        "# A\n",
    );
    let before = fs::read(root.join("MEMORY.md")).unwrap();
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let root = root.clone();
            std::thread::spawn(move || {
                guard(
                    &root,
                    &Config::default(),
                    GuardMode::Check,
                    "2026-12-22",
                    512,
                )
                .unwrap()
            })
        })
        .collect();
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert!(results.iter().all(|r| *r == results[0]));
    assert_eq!(fs::read(root.join("MEMORY.md")).unwrap(), before);
}

#[test]
fn config_rejects_path_escape_and_zero_budget() {
    let td = tempfile::tempdir().unwrap();
    fs::write(
        td.path().join("dosimeter.toml"),
        "[[slots]]\nname = \"X\"\npath = \"../etc/passwd\"\nbudget_bytes = 10\n",
    )
    .unwrap();
    assert!(Config::load(td.path(), None).is_err());
    fs::write(
        td.path().join("dosimeter.toml"),
        "[[slots]]\nname = \"X\"\npath = \"a.md\"\nbudget_bytes = 0\n",
    )
    .unwrap();
    assert!(Config::load(td.path(), None).is_err());
    fs::write(
        td.path().join("dosimeter.toml"),
        "[thresholds]\ndose_warn = 9\ndose_renew = 8\n",
    )
    .unwrap();
    assert!(Config::load(td.path(), None).is_err());
    assert!(Config::load(td.path(), Some(Path::new("/nonexistent/x.toml"))).is_err());
}

#[test]
fn config_overrides_thresholds_and_slots() {
    let td = tempfile::tempdir().unwrap();
    fs::write(
        td.path().join("dosimeter.toml"),
        "key_skills = [\"custom-key\"]\n\n[thresholds]\ndose_warn = 1\ndose_renew = 2\n",
    )
    .unwrap();
    eprintln!(
        "FILE {:?}",
        fs::read_to_string(td.path().join("dosimeter.toml")).unwrap()
    );
    let c = Config::load(td.path(), None).unwrap();
    eprintln!("CFG {:?} {:?}", c.thresholds.dose_renew, c.key_skills);
    assert_eq!(c.thresholds.dose_renew, 2);
    assert_eq!(c.key_skills, vec!["custom-key".to_string()]);
    assert_eq!(c.slots.len(), 10);
    let f = td.path().join("d.md");
    fs::write(&f, "x".repeat(3 * 10240)).unwrap();
    bin()
        .arg("--root")
        .arg(td.path())
        .args(["dose"])
        .arg(&f)
        .assert()
        .code(2);
}

#[test]
fn malformed_inputs_exit_1_without_panic() {
    let td = tempfile::tempdir().unwrap();
    let r = td.path();
    fs::write(r.join("bad.json"), "[1,2").unwrap();
    for cmd in ["score", "health", "gates", "weekly", "halflife"] {
        bin()
            .arg("--root")
            .arg(r)
            .args([cmd, "bad.json"])
            .assert()
            .code(1)
            .stderr(predicates::str::contains("panicked").not());
    }
    bin()
        .arg("--root")
        .arg(r)
        .args(["experiment", "analyze", "bad.json"])
        .assert()
        .code(1);
    fs::write(r.join("empty.json"), "{}").unwrap();
    bin()
        .arg("--root")
        .arg(r)
        .args(["score", "empty.json"])
        .assert()
        .code(1);
    bin()
        .arg("--root")
        .arg(r)
        .args(["halflife", "empty.json"])
        .assert()
        .code(1);
    bin()
        .arg("--root")
        .arg(r)
        .args(["inject", "--today", "not-a-date"])
        .assert()
        .code(1);
}

#[test]
fn ledger_with_malformed_lines_is_tolerated() {
    let td = tempfile::tempdir().unwrap();
    let r = td.path();
    fs::create_dir_all(r.join("metrics")).unwrap();
    fs::write(r.join("metrics/dispatch-ledger.jsonl"), "{\"id\":\"a\",\"status\":\"open\",\"pool\":\"worker\"}\nnot json\n\n{\"id\":\"b\",\"status\":\"open\",\"pool\":\"subagent\"}\n").unwrap();
    let out = bin()
        .arg("--root")
        .arg(r)
        .args(["usage", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("1 malformed"));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ledger_items"], 2);
}

#[test]
fn timestamps_with_offsets_and_naive_offset_config() {
    use agent_dosimeter::util::parse_ts;
    let a = parse_ts("2026-12-20T10:00:00+08:00", 0).unwrap();
    let b = parse_ts("2026-12-20T02:00:00Z", 0).unwrap();
    assert_eq!(a, b);
    let c = parse_ts("2026-12-20 10:00:00", 480).unwrap();
    assert_eq!(c, b);
    assert!(parse_ts("yesterday", 0).is_none());
    assert!(parse_ts("", 0).is_none());
}

#[test]
fn empty_ledger_and_missing_files_never_panic() {
    let td = tempfile::tempdir().unwrap();
    let r = td.path();
    bin().arg("--root").arg(r).arg("usage").assert().success();
    bin()
        .arg("--root")
        .arg(r)
        .arg("shift-left")
        .assert()
        .code(2); // all slots missing
    bin()
        .arg("--root")
        .arg(r)
        .args(["nightly", "--today", "2026-12-22"])
        .assert()
        .code(2);
    bin().arg("--root").arg(r).arg("dashboard").assert().code(2);
    bin()
        .arg("--root")
        .arg(r)
        .args(["inject", "--fix", "--today", "2026-12-22"])
        .assert()
        .code(2);
}

/// Differential check against the Python source guard on identical fixtures.
#[test]
#[ignore = "set AGENT_DOSIMETER_PY_GUARD to the source inject_guard.py to run"]
fn parity_with_python_source_guard() {
    let src = PathBuf::from(
        std::env::var("AGENT_DOSIMETER_PY_GUARD").expect("AGENT_DOSIMETER_PY_GUARD must be set"),
    );
    assert!(
        src.is_file(),
        "AGENT_DOSIMETER_PY_GUARD path missing: {}",
        src.display()
    );
    assert!(
        Proc::new("python3").arg("--version").output().is_ok(),
        "python3 required for parity"
    );
    let sanitized = tempfile::tempdir().unwrap();
    let script = sanitized.path().join("inject_guard.py");
    fs::copy(&src, &script).unwrap();
    let cases: Vec<(Vec<String>, Vec<String>)> = vec![
        (
            vec!["# MEMORY.md".into(), "- **短条目**：不动。".into()],
            vec!["# A".into(), "small".into()],
        ),
        (
            vec![
                "# MEMORY.md".into(),
                format!("- **第一行铁律**：{}尾。", "保护内容，".repeat(1600)),
                "- **短条目**：不动。".into(),
                long_mem("长条目甲", 1600),
                long_mem("长条目乙", 1600),
                format!("- 无粗体标题的长条目。{}", "更多，".repeat(2000)),
            ],
            vec![
                "# Alignment".into(),
                format!(
                    "Landscape paragraph one is current. {}",
                    "detail filler, ".repeat(900)
                ),
                format!("- Repair item two stands. {}", "more filler, ".repeat(900)),
                format!("| table | {}", "cell, ".repeat(3000)),
            ],
        ),
        (
            (0..30)
                .map(|i| format!("- **第一行铁律{i}**：{}尾。", "保护内容，".repeat(300)))
                .collect(),
            vec!["small".into()],
        ),
        (
            vec![
                "# M".into(),
                format!("- **无标点长条目**：{}", "汉字".repeat(9000)),
            ],
            vec![
                "# A".into(),
                format!("English paragraph without clauses {}", "word ".repeat(3000)),
            ],
        ),
    ];
    for (i, (mem, ali)) in cases.iter().enumerate() {
        for mode in ["--check", "--fix"] {
            let py = tempfile::tempdir().unwrap();
            let rs = tempfile::tempdir().unwrap();
            for root in [py.path(), rs.path()] {
                fixture(root, &(mem.join("\n") + "\n"), &(ali.join("\n") + "\n"));
            }
            let po = Proc::new("python3")
                .arg(&script)
                .arg("--home")
                .arg(py.path())
                .args(["--today", "2026-12-22", mode, "--json"])
                .output()
                .unwrap();
            let ro = bin()
                .arg("--root")
                .arg(rs.path())
                .args(["inject", mode, "--today", "2026-12-22", "--json"])
                .output()
                .unwrap();
            assert_eq!(
                po.status.code(),
                ro.status.code(),
                "case {i} {mode}: exit codes differ\npy={} {}",
                String::from_utf8_lossy(&po.stdout),
                String::from_utf8_lossy(&po.stderr)
            );
            for f in [
                "MEMORY.md",
                "dreams/alignment/derived/ALIGNMENT_SYNTHESIS.md",
            ] {
                assert_eq!(
                    fs::read(py.path().join(f)).unwrap(),
                    fs::read(rs.path().join(f)).unwrap(),
                    "case {i} {mode}: {f} differs"
                );
            }
            for f in [
                "memory/topics/inject-sink-20261222.md",
                "dreams/alignment/topics/inject-sink-20261222.md",
            ] {
                assert_eq!(
                    py.path().join(f).exists(),
                    rs.path().join(f).exists(),
                    "case {i} {mode}: archive presence {f}"
                );
                if py.path().join(f).exists() {
                    assert_eq!(
                        fs::read_to_string(py.path().join(f)).unwrap(),
                        fs::read_to_string(rs.path().join(f)).unwrap(),
                        "case {i} {mode}: archive {f}"
                    );
                }
            }
            let pj: serde_json::Value = serde_json::from_slice(&po.stdout).unwrap();
            let rj: serde_json::Value = serde_json::from_slice(&ro.stdout).unwrap();
            for k in 0..2 {
                assert_eq!(
                    pj["slots"][k]["status"], rj["slots"][k]["status"],
                    "case {i} {mode} slot {k}"
                );
                assert_eq!(
                    pj["slots"][k]["bytes"], rj["slots"][k]["bytes"],
                    "case {i} {mode} slot {k} bytes"
                );
            }
        }
    }
}
