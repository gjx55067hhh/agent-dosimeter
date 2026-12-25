//! Workspace configuration (`dosimeter.toml`). Defaults reproduce the
//! thresholds of the source mechanisms.
//!
//! `slots` is a framework-agnostic, user-defined list: declare any number of
//! injection slots and paths for your own agent runtime. The built-in slots
//! from `Config::default_slots` are one default reference template.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SinkKind {
    #[serde(rename_all = "lowercase")]
    /// Only `- ` bullet lines are sink candidates.
    #[default]
    Bullet,
    /// Paragraph lines, excluding tables, code and quotes.
    Para,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    pub name: String,
    pub path: String,
    pub budget_bytes: usize,
    /// Archive directory (relative to root) for sunk originals. `None` = not sinkable.
    #[serde(default)]
    pub sink_archive: Option<String>,
    #[serde(default)]
    pub sink_kind: SinkKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Paths {
    pub ledger: String,
    pub skill_reads_export: String,
    pub skills_dir: String,
    pub rsi_inbox: String,
    pub drift_register: String,
    pub expiry_queue: String,
    pub topics_dir: String,
    pub history: String,
    pub spawn_export: String,
    pub pool_manifest: String,
    pub output_gate_log: String,
    pub failure_ledger: String,
    pub memory_file: String,
    pub state_dir: String,
}

impl Default for Paths {
    fn default() -> Self {
        Self {
            ledger: "metrics/dispatch-ledger.jsonl".into(),
            skill_reads_export: "metrics/skill-true-read-export.json".into(),
            skills_dir: "skills".into(),
            rsi_inbox: "metrics/rsi-inbox".into(),
            drift_register: "metrics/drift-register.jsonl".into(),
            expiry_queue: "queues/expiry.md".into(),
            topics_dir: "memory/topics".into(),
            history: "metrics/dosimeter-history.jsonl".into(),
            spawn_export: "metrics/spawn-export.json".into(),
            pool_manifest: "metrics/pool-manifest.json".into(),
            output_gate_log: "metrics/output-gate.jsonl".into(),
            failure_ledger: "metrics/failure-ledger.json".into(),
            memory_file: "MEMORY.md".into(),
            state_dir: ".dosimeter".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Thresholds {
    pub total_budget_bytes: usize,
    pub nightly_injection_budget_bytes: usize,
    pub inject_margin_bytes: usize,
    pub dose_warn: u64,
    pub dose_renew: u64,
    pub dose_marker: String,
    pub silence_minutes: f64,
    pub export_stale_days: f64,
    pub rsi_recent_days: f64,
    pub stale_topic_days: i64,
    pub expiry_soon_days: i64,
    pub manifest_stale_hours: f64,
    /// Offset in minutes applied to naive `YYYY-MM-DD HH:MM:SS` timestamps.
    pub naive_utc_offset_minutes: i32,
    pub short_ack_rate_max: f64,
    pub median_len_min: f64,
    pub non_subagent_pass_pct: f64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            total_budget_bytes: 105 * 1024,
            nightly_injection_budget_bytes: 85_000,
            inject_margin_bytes: 512,
            dose_warn: 5,
            dose_renew: 8,
            dose_marker: "编排轮".into(),
            silence_minutes: 60.0,
            export_stale_days: 8.0,
            rsi_recent_days: 7.0,
            stale_topic_days: 14,
            expiry_soon_days: 3,
            manifest_stale_hours: 48.0,
            naive_utc_offset_minutes: 0,
            short_ack_rate_max: 0.15,
            median_len_min: 80.0,
            non_subagent_pass_pct: 50.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub paths: Paths,
    pub thresholds: Thresholds,
    pub slots: Vec<Slot>,
    pub key_skills: Vec<String>,
    /// Pool name -> max open items.
    pub wip: std::collections::BTreeMap<String, usize>,
    /// Injection files counted by the nightly total (subset of slots).
    pub nightly_injection: Vec<String>,
}

fn slot(name: &str, path: &str, kib: f64) -> Slot {
    Slot {
        name: name.into(),
        path: path.into(),
        budget_bytes: (kib * 1024.0) as usize,
        sink_archive: None,
        sink_kind: SinkKind::Bullet,
    }
}

/// Relative path rule: must not be absolute and must not contain `..`.
/// Applied to every configured path so writes cannot escape the workspace root.
pub fn check_rel_path(p: &str, label: &str) -> Result<(), String> {
    let path = Path::new(p);
    if path.is_absolute() {
        return Err(format!("{label} must be relative, not absolute: {p}"));
    }
    if p.split(['/', '\\']).any(|c| c == "..") {
        return Err(format!("{label} must stay inside root (no ..): {p}"));
    }
    if p.is_empty() {
        return Err(format!("{label} must not be empty"));
    }
    Ok(())
}

impl Config {
    pub fn default_slots() -> Vec<Slot> {
        let mut memory = slot("MEMORY", "MEMORY.md", 35.0);
        memory.sink_archive = Some("memory/topics".into());
        let mut alignment = slot(
            "ALIGNMENT",
            "dreams/alignment/derived/ALIGNMENT_SYNTHESIS.md",
            12.0,
        );
        alignment.sink_archive = Some("dreams/alignment/topics".into());
        alignment.sink_kind = SinkKind::Para;
        vec![
            slot("AGENTS", "AGENTS.md", 18.0),
            slot("SOUL", "SOUL.md", 2.5),
            slot("TOOLS", "TOOLS.md", 6.0),
            slot("IDENTITY", "IDENTITY.md", 1.5),
            slot("USER", "USER.md", 4.0),
            memory,
            slot("PROACTIVE", "PROACTIVE_PREFERENCES.md", 10.0),
            slot("people", "memory/people/INDEX.md", 8.0),
            slot("groups", "memory/groups/INDEX.md", 3.0),
            alignment,
        ]
    }

    pub fn default_key_skills() -> Vec<String> {
        [
            "model-catalog",
            "visual-inspection",
            "deploy-runbook",
            "verify-deploy",
            "efficient-dev-flow",
            "image-production-director",
            "computer-use-director",
            "worker-dispatch",
            "self-harness",
            "browser-use",
            "agent-desktop",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }

    /// Load `<root>/dosimeter.toml` if present, else defaults.
    pub fn load(root: &Path, explicit: Option<&Path>) -> Result<Config, String> {
        let path: PathBuf = match explicit {
            Some(p) => p.to_path_buf(),
            None => root.join("dosimeter.toml"),
        };
        let mut cfg = if path.is_file() {
            let text = std::fs::read_to_string(&path)
                .map_err(|e| format!("cannot read config {}: {e}", path.display()))?;
            toml::from_str::<Config>(&text)
                .map_err(|e| format!("invalid config {}: {e}", path.display()))?
        } else if explicit.is_some() {
            return Err(format!("config {} not found", path.display()));
        } else {
            Config::default()
        };
        if cfg.slots.is_empty() {
            cfg.slots = Config::default_slots();
        }
        if cfg.key_skills.is_empty() {
            cfg.key_skills = Config::default_key_skills();
        }
        if cfg.nightly_injection.is_empty() {
            cfg.nightly_injection = cfg
                .slots
                .iter()
                .filter(|s| s.name != "PROACTIVE")
                .map(|s| s.path.clone())
                .collect();
        }
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> Result<(), String> {
        for s in &self.slots {
            if s.budget_bytes == 0 {
                return Err(format!("slot {} has zero budget", s.name));
            }
            check_rel_path(&s.path, &format!("slot {} path", s.name))?;
            if let Some(arch) = &s.sink_archive {
                check_rel_path(arch, &format!("slot {} sink_archive", s.name))?;
            }
        }
        check_rel_path(&self.paths.ledger, "paths.ledger")?;
        check_rel_path(&self.paths.skill_reads_export, "paths.skill_reads_export")?;
        check_rel_path(&self.paths.skills_dir, "paths.skills_dir")?;
        check_rel_path(&self.paths.rsi_inbox, "paths.rsi_inbox")?;
        check_rel_path(&self.paths.drift_register, "paths.drift_register")?;
        check_rel_path(&self.paths.expiry_queue, "paths.expiry_queue")?;
        check_rel_path(&self.paths.topics_dir, "paths.topics_dir")?;
        check_rel_path(&self.paths.history, "paths.history")?;
        check_rel_path(&self.paths.spawn_export, "paths.spawn_export")?;
        check_rel_path(&self.paths.pool_manifest, "paths.pool_manifest")?;
        check_rel_path(&self.paths.output_gate_log, "paths.output_gate_log")?;
        check_rel_path(&self.paths.failure_ledger, "paths.failure_ledger")?;
        check_rel_path(&self.paths.memory_file, "paths.memory_file")?;
        check_rel_path(&self.paths.state_dir, "paths.state_dir")?;
        for (i, p) in self.nightly_injection.iter().enumerate() {
            check_rel_path(p, &format!("nightly_injection[{i}]"))?;
        }
        if self.thresholds.dose_warn > self.thresholds.dose_renew {
            return Err("dose_warn must be <= dose_renew".into());
        }
        Ok(())
    }

    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).unwrap_or_default()
    }
}

impl Default for Config {
    fn default() -> Self {
        let slots = Config::default_slots();
        let nightly_injection = slots
            .iter()
            .filter(|s| s.name != "PROACTIVE")
            .map(|s| s.path.clone())
            .collect();
        Self {
            paths: Paths::default(),
            thresholds: Thresholds::default(),
            slots,
            key_skills: Config::default_key_skills(),
            wip: Default::default(),
            nightly_injection,
        }
    }
}
