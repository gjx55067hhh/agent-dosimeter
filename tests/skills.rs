//! Skill true-read audit tests (ported from the source self-test + adversarial).
use std::fs;

use agent_dosimeter::skills::{SkillReadOptions, skill_true_read};

fn setup() -> (tempfile::TempDir, Vec<String>) {
    let td = tempfile::tempdir().unwrap();
    let keys = agent_dosimeter::config::Config::default().key_skills;
    for s in keys.iter().map(String::as_str).chain(["some-domain-skill"]) {
        fs::create_dir_all(td.path().join(s)).unwrap();
        fs::write(td.path().join(s).join("SKILL.md"), "x").unwrap();
    }
    fs::create_dir_all(td.path().join("not-a-skill")).unwrap();
    (td, keys)
}

#[test]
fn key_skill_zero_reads_fails() {
    let (td, keys) = setup();
    let mut reads = serde_json::Map::new();
    for k in &keys {
        reads.insert(k.clone(), 3.into());
    }
    reads.insert(keys[1].clone(), 0.into());
    let exp = td.path().join("export.json");
    fs::write(
        &exp,
        serde_json::json!({"window": {}, "reads": reads}).to_string(),
    )
    .unwrap();
    let r = skill_true_read(&exp, td.path(), &SkillReadOptions::default()).unwrap();
    assert_eq!(r.status, "FAIL");
    assert_eq!(r.key_zero, vec![keys[1].clone()]);
}

#[test]
fn non_key_zero_read_only_named() {
    let (td, keys) = setup();
    let mut reads = serde_json::Map::new();
    for k in &keys {
        reads.insert(k.clone(), 3.into());
    }
    reads.insert("ghost-skill".into(), 1.into());
    let exp = td.path().join("export.json");
    fs::write(&exp, serde_json::json!({"reads": reads}).to_string()).unwrap();
    let r = skill_true_read(&exp, td.path(), &SkillReadOptions::default()).unwrap();
    assert_eq!(r.status, "PASS");
    assert_eq!(r.zero, vec!["some-domain-skill".to_string()]);
    assert_eq!(r.unknown_in_export, vec!["ghost-skill".to_string()]);
    assert_eq!(r.total_skills, keys.len() + 1);
}

#[test]
fn missing_or_stale_export_is_warn_and_strict_fails() {
    let (td, _) = setup();
    let exp = td.path().join("nope.json");
    let r = skill_true_read(&exp, td.path(), &SkillReadOptions::default()).unwrap();
    assert_eq!(r.status, "WARN");
    let exp = td.path().join("export.json");
    fs::write(&exp, r#"{"reads":{}}"#).unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(9 * 86400);
    fs::File::options()
        .write(true)
        .open(&exp)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let r = skill_true_read(&exp, td.path(), &SkillReadOptions::default()).unwrap();
    assert_eq!(r.status, "WARN");
}

#[test]
fn malformed_export_fails() {
    let (td, _) = setup();
    let exp = td.path().join("export.json");
    fs::write(&exp, r#"{"reads": [1,2]}"#).unwrap();
    let r = skill_true_read(&exp, td.path(), &SkillReadOptions::default()).unwrap();
    assert_eq!(r.status, "FAIL");
    fs::write(&exp, "not json").unwrap();
    let r = skill_true_read(&exp, td.path(), &SkillReadOptions::default()).unwrap();
    assert_eq!(r.status, "FAIL");
}
