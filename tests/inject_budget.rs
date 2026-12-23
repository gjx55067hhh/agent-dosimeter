//! Tests for the injection guard (F2) and ten-slot budget audit (F1),
//! ported from the source smoke test and extended with adversarial cases.
use std::fs;
use std::path::Path;

use agent_dosimeter::config::Config;
use agent_dosimeter::inject::{GuardMode, guard};

fn fixture(root: &Path, mem: &[&str], align: &[&str]) {
    fs::create_dir_all(root.join("dreams/alignment/derived")).unwrap();
    fs::write(root.join("MEMORY.md"), format!("{}\n", mem.join("\n"))).unwrap();
    fs::write(
        root.join("dreams/alignment/derived/ALIGNMENT_SYNTHESIS.md"),
        format!("{}\n", align.join("\n")),
    )
    .unwrap();
}

fn long_mem(title: &str) -> String {
    format!(
        "- **{title}**：当前状态句。{}尾。",
        "细节填充，".repeat(1600)
    )
}
fn protected() -> String {
    format!("- **第一行铁律**：{}尾。", "保护内容，".repeat(1600))
}
fn long_align(head: &str) -> String {
    format!("{head} {}", "detail filler, ".repeat(900))
}

const TODAY: &str = "2026-12-22";

#[test]
fn guard_green_within_budget() {
    let td = tempfile::tempdir().unwrap();
    fixture(
        td.path(),
        &["# MEMORY.md", "- **短条目**：不动。"],
        &["# Alignment", "small"],
    );
    let r = guard(td.path(), &Config::default(), GuardMode::Check, TODAY, 512).unwrap();
    assert!(r.slots.iter().all(|s| s.status == "ok"), "{:?}", r.slots);
    assert_eq!(r.exit_code(), 0);
}

#[test]
fn guard_red_check_reports_and_does_not_modify() {
    let td = tempfile::tempdir().unwrap();
    let (a, b) = (long_mem("长条目甲"), long_mem("长条目乙"));
    fixture(
        td.path(),
        &["# MEMORY.md", &protected(), "- **短条目**：不动。", &a, &b],
        &[
            "# Alignment",
            &long_align("Landscape paragraph one."),
            &long_align("- Repair item two."),
        ],
    );
    let before = fs::read(td.path().join("MEMORY.md")).unwrap();
    let r = guard(td.path(), &Config::default(), GuardMode::Check, TODAY, 512).unwrap();
    assert!(r.slots.iter().all(|s| s.status == "over"), "{:?}", r.slots);
    assert_eq!(r.exit_code(), 2);
    assert_eq!(fs::read(td.path().join("MEMORY.md")).unwrap(), before);
    assert!(!td.path().join(".dosimeter").exists());
}

#[test]
fn guard_fix_sinks_archives_backs_up_and_is_idempotent() {
    let td = tempfile::tempdir().unwrap();
    let root = td.path();
    let (a, b, p, s) = (
        long_mem("长条目甲"),
        long_mem("长条目乙"),
        protected(),
        "- **短条目**：不动。",
    );
    let (c, d) = (
        long_align("Landscape paragraph one."),
        long_align("- Repair item two."),
    );
    fixture(
        root,
        &["# MEMORY.md", &p, s, &a, &b],
        &["# Alignment", &c, &d],
    );
    let r = guard(root, &Config::default(), GuardMode::Fix, TODAY, 512).unwrap();
    assert!(r.slots.iter().all(|s| s.status == "fixed"), "{:?}", r.slots);
    assert_eq!(r.exit_code(), 0);
    let mem = fs::read_to_string(root.join("MEMORY.md")).unwrap();
    let ali =
        fs::read_to_string(root.join("dreams/alignment/derived/ALIGNMENT_SYNTHESIS.md")).unwrap();
    assert!(mem.len() <= 35 * 1024);
    assert!(ali.len() <= 12 * 1024);
    assert!(mem.contains(&p), "protected untouched");
    assert!(mem.contains(s), "short untouched");
    assert!(
        mem.contains("长条目甲") && mem.contains("inject-sink-20261222.md"),
        "stub keeps title+pointer"
    );
    let arch = fs::read_to_string(root.join("memory/topics/inject-sink-20261222.md")).unwrap();
    let aarch =
        fs::read_to_string(root.join("dreams/alignment/topics/inject-sink-20261222.md")).unwrap();
    assert!(
        arch.contains(&a) && aarch.contains(&c),
        "originals archived whole"
    );
    assert!(
        root.join(".dosimeter/backups/2026-12-22-inject-guard/MEMORY.md.bak")
            .exists()
    );

    let again = guard(root, &Config::default(), GuardMode::Check, TODAY, 512).unwrap();
    assert_eq!(again.exit_code(), 0);
    let again = guard(root, &Config::default(), GuardMode::Fix, TODAY, 512).unwrap();
    assert_eq!(again.exit_code(), 0);
    assert_eq!(fs::read_to_string(root.join("MEMORY.md")).unwrap(), mem);
}

#[test]
fn guard_unfixable_when_only_protected_lines_never_hard_cuts() {
    let td = tempfile::tempdir().unwrap();
    let root = td.path();
    let mut mem = vec!["# MEMORY.md".to_string()];
    for i in 0..30 {
        mem.push(protected().replace("铁律", &format!("铁律{i}")));
    }
    let refs: Vec<&str> = mem.iter().map(String::as_str).collect();
    fixture(root, &refs, &["# Alignment", "small"]);
    let before = fs::read(root.join("MEMORY.md")).unwrap();
    let r = guard(root, &Config::default(), GuardMode::Fix, TODAY, 512).unwrap();
    let m = r.slots.iter().find(|s| s.slot == "MEMORY").unwrap();
    assert_eq!(m.status, "over_unfixable");
    assert_eq!(r.exit_code(), 2);
    assert_eq!(fs::read(root.join("MEMORY.md")).unwrap(), before);
}

#[test]
fn guard_missing_slot_reported() {
    let td = tempfile::tempdir().unwrap();
    let r = guard(td.path(), &Config::default(), GuardMode::Check, TODAY, 512).unwrap();
    assert!(r.slots.iter().all(|s| s.status == "missing"));
    assert_eq!(r.exit_code(), 2);
}

#[test]
fn guard_stub_never_splits_utf8_and_pointer_uses_today() {
    let td = tempfile::tempdir().unwrap();
    let root = td.path();
    let line = format!("- **标题**：{}。", "汉字没有标点".repeat(3000));
    fixture(root, &["# M", &line, &long_mem("乙")], &["# A", "s"]);
    let r = guard(root, &Config::default(), GuardMode::Fix, "2027-01-02", 512).unwrap();
    assert_eq!(r.slots[0].status, "fixed", "{:?}", r.slots);
    let mem = fs::read_to_string(root.join("MEMORY.md")).unwrap();
    assert!(mem.contains("inject-sink-20270102.md"));
    assert!(!mem.contains('\u{FFFD}'));
}

#[test]
fn guard_archive_dedup_on_second_sink_same_day() {
    let td = tempfile::tempdir().unwrap();
    let root = td.path();
    let a = long_mem("甲");
    fixture(root, &["# M", &a], &["# A", "s"]);
    guard(root, &Config::default(), GuardMode::Fix, TODAY, 512).unwrap();
    // regrow: the same long line is appended again and exceeds budget
    let mut mem = fs::read_to_string(root.join("MEMORY.md")).unwrap();
    mem.push_str(&a);
    mem.push('\n');
    fs::write(root.join("MEMORY.md"), mem).unwrap();
    let r = guard(root, &Config::default(), GuardMode::Fix, TODAY, 512).unwrap();
    assert_eq!(r.slots[0].status, "fixed", "{:?}", r.slots);
    let arch = fs::read_to_string(root.join("memory/topics/inject-sink-20261222.md")).unwrap();
    assert_eq!(
        arch.matches(a.as_str()).count(),
        1,
        "archive must not duplicate originals"
    );
}

#[cfg(unix)]
#[test]
fn guard_write_failure_is_isolated_per_slot_and_exit_3() {
    let td = tempfile::tempdir().unwrap();
    let root = td.path();
    fixture(
        root,
        &["# M", &long_mem("甲"), &long_mem("乙")],
        &["# A", &long_align("p."), &long_align("q.")],
    );
    // make the MEMORY archive path impossible: "memory" is a regular file
    fs::write(root.join("memory"), "not a dir").unwrap();
    let before = fs::read(root.join("MEMORY.md")).unwrap();
    let r = guard(root, &Config::default(), GuardMode::Fix, TODAY, 512).unwrap();
    let m = r.slots.iter().find(|s| s.slot == "MEMORY").unwrap();
    let al = r.slots.iter().find(|s| s.slot == "ALIGNMENT").unwrap();
    assert_eq!(m.status, "error", "{m:?}");
    assert_eq!(al.status, "fixed", "{al:?}");
    assert_eq!(r.exit_code(), 3);
    assert_eq!(
        fs::read(root.join("MEMORY.md")).unwrap(),
        before,
        "failed slot unchanged"
    );
}

#[test]
fn guard_rejects_bad_date() {
    let td = tempfile::tempdir().unwrap();
    assert!(
        guard(
            td.path(),
            &Config::default(),
            GuardMode::Check,
            "2026-13-40",
            512
        )
        .is_err()
    );
}

// ---------------- F1 ten-slot budgets ----------------

#[test]
fn budget_all_small_passes_and_flags_missing() {
    use agent_dosimeter::budget::budget_audit;
    let td = tempfile::tempdir().unwrap();
    let cfg = Config::default();
    for s in &cfg.slots {
        let p = td.path().join(&s.path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "x".repeat(100)).unwrap();
    }
    let r = budget_audit(td.path(), &cfg).unwrap();
    assert_eq!(r.status, "PASS");
    fs::write(td.path().join("MEMORY.md"), "x".repeat(36 * 1024)).unwrap();
    let r = budget_audit(td.path(), &cfg).unwrap();
    assert_eq!(r.status, "FAIL");
    assert!(
        r.slots
            .iter()
            .any(|s| s.name == "MEMORY" && s.status == "over")
    );
    fs::write(td.path().join("MEMORY.md"), "x".repeat(100)).unwrap();
    fs::remove_file(td.path().join("SOUL.md")).unwrap();
    let r = budget_audit(td.path(), &cfg).unwrap();
    assert_eq!(r.status, "FAIL");
    assert!(
        r.slots
            .iter()
            .any(|s| s.name == "SOUL" && s.status == "missing")
    );
}

#[test]
fn budget_total_over_105k_fails_even_if_each_slot_fits() {
    use agent_dosimeter::budget::budget_audit;
    let td = tempfile::tempdir().unwrap();
    let mut cfg = Config::default();
    // default per-slot budgets sum to 100 KiB, below the 105 KiB total cap,
    // so lower the cap to exercise the total rule with every slot in budget
    cfg.thresholds.total_budget_bytes = 90 * 1024;
    for s in &cfg.slots {
        let p = td.path().join(&s.path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "x".repeat(s.budget_bytes)).unwrap();
    }
    let r = budget_audit(td.path(), &cfg).unwrap();
    assert!(r.slots.iter().all(|s| s.status == "ok"));
    assert!(r.problems.iter().any(|p| p.starts_with("total=")));
    assert_eq!(r.status, "FAIL");
}

#[test]
fn budget_boundary_equal_to_budget_is_ok() {
    use agent_dosimeter::budget::budget_audit;
    let td = tempfile::tempdir().unwrap();
    let cfg = Config::default();
    for s in &cfg.slots {
        let p = td.path().join(&s.path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "x").unwrap();
    }
    fs::write(td.path().join("SOUL.md"), "x".repeat(2560)).unwrap();
    let r = budget_audit(td.path(), &cfg).unwrap();
    assert!(r.slots.iter().any(|s| s.name == "SOUL" && s.status == "ok"));
}
