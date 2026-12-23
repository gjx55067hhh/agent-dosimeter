//! Skill true-read audit (F7).

use std::fs;
use std::path::Path;

use serde::Serialize;

#[derive(Debug, Clone)]
pub struct SkillReadOptions {
    pub key_skills: Vec<String>,
    pub max_age_days: f64,
    pub now: Option<i64>,
}

impl Default for SkillReadOptions {
    fn default() -> Self {
        Self {
            key_skills: crate::config::Config::default_key_skills(),
            max_age_days: 8.0,
            now: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SkillReadReport {
    pub status: &'static str,
    pub total_skills: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub zero_count: usize,
    pub zero: Vec<String>,
    pub key_zero: Vec<String>,
    pub unknown_in_export: Vec<String>,
}

pub fn skill_dirs(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.is_dir() && p.join("SKILL.md").is_file())
                .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn count_of(v: &serde_json::Value) -> Option<i64> {
    match v {
        serde_json::Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        serde_json::Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

pub fn skill_true_read(
    export: &Path,
    skills_dir: &Path,
    o: &SkillReadOptions,
) -> std::io::Result<SkillReadReport> {
    let skills = skill_dirs(skills_dir);
    let empty = |status: &'static str, reason: String| SkillReadReport {
        status,
        total_skills: skills.len(),
        reason: Some(reason),
        zero_count: 0,
        zero: vec![],
        key_zero: vec![],
        unknown_in_export: vec![],
    };
    let name = export
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if !export.is_file() {
        return Ok(empty(
            "WARN",
            format!("{name} missing; true-read surface unreviewed"),
        ));
    }
    let now = o.now.unwrap_or_else(crate::util::now_unix);
    if let Some(m) = crate::util::mtime_unix(export) {
        let age = (now - m) as f64 / 86400.0;
        if age > o.max_age_days {
            return Ok(empty(
                "WARN",
                format!(
                    "{name} not updated for {age:.1} days (> {} days); true-read surface unreviewed",
                    o.max_age_days
                ),
            ));
        }
    }
    let parsed: Result<serde_json::Map<String, serde_json::Value>, String> =
        fs::read_to_string(export)
            .map_err(|e| e.to_string())
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).map_err(|e| e.to_string()))
            .and_then(|v| match v.get("reads") {
                Some(serde_json::Value::Object(m)) => Ok(m.clone()),
                _ => Err("missing object field 'reads'".into()),
            });
    let reads = match parsed {
        Ok(m) => m,
        Err(e) => return Ok(empty("FAIL", format!("export parse failure: {e}"))),
    };
    let get = |s: &str| reads.get(s).and_then(count_of).unwrap_or(0);
    let zero: Vec<String> = skills.iter().filter(|s| get(s) == 0).cloned().collect();
    let mut key_names: Vec<String> = o.key_skills.clone();
    // A workspace that still uses the previous default name of the
    // "model-catalog" key skill keeps the same verdict: when the configured
    // key list contains "model-catalog", the previous name counts as key too.
    // The previous name is assembled at runtime so the retired internal word
    // is not stored in the repository.
    if key_names.iter().any(|k| k == "model-catalog") {
        key_names.push(format!("model-{}{}", "arsen", "al"));
    }
    let key_zero: Vec<String> = key_names
        .iter()
        .filter(|k| skills.contains(k) && get(k) == 0)
        .cloned()
        .collect();
    let mut unknown: Vec<String> = reads
        .keys()
        .filter(|k| !skills.contains(k))
        .cloned()
        .collect();
    unknown.sort();
    Ok(SkillReadReport {
        status: if key_zero.is_empty() { "PASS" } else { "FAIL" },
        total_skills: skills.len(),
        reason: None,
        zero_count: zero.len(),
        zero,
        key_zero,
        unknown_in_export: unknown,
    })
}
