//! Injection guard (F2): per-slot byte budgets with incremental sinking.
//!
//! Over-budget slots sink their longest eligible entries into a dated
//! archive and keep a stub (title / first sentence + pointer). Protected
//! lines are never sunk; if candidates run out the slot is reported
//! unfixable instead of hard-cut. Every write is backed up first and
//! verified afterwards; a failed verification restores the backup.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use serde::Serialize;

use crate::config::{Config, SinkKind, Slot};

pub const MIN_LINE: usize = 420;
pub const MIN_SAVING: usize = 200;
pub const STUB_CAP: usize = 300;
pub const PROTECTED: [&str; 5] = [
    "第一行铁律",
    "收录路由",
    "inject-sink",
    "细节见归档",
    "细节下沉",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardMode {
    Check,
    Fix,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SlotResult {
    pub slot: String,
    pub status: String,
    pub bytes: usize,
    pub budget: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projected: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sink_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sink_titles: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes_after: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archive: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archived: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backup: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl SlotResult {
    fn new(name: &str, status: &str, bytes: usize, budget: usize) -> Self {
        Self {
            slot: name.into(),
            status: status.into(),
            bytes,
            budget,
            projected: None,
            sink_count: None,
            sink_titles: None,
            bytes_after: None,
            archive: None,
            archived: None,
            backup: None,
            error: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GuardReport {
    pub date: String,
    pub fix: bool,
    pub slots: Vec<SlotResult>,
}

impl GuardReport {
    pub fn exit_code(&self) -> i32 {
        if self
            .slots
            .iter()
            .any(|s| s.status == "rolled_back" || s.status == "error")
        {
            3
        } else if self
            .slots
            .iter()
            .any(|s| matches!(s.status.as_str(), "over" | "over_unfixable" | "missing"))
        {
            2
        } else {
            0
        }
    }
}

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).expect("static regex"))
}

fn title_re() -> &'static Regex {
    static C: OnceLock<Regex> = OnceLock::new();
    re(&C, r"^(- \*\*.+?\*\*[：:]?)\s*(.*)$")
}

fn clause_split_re() -> &'static Regex {
    static C: OnceLock<Regex> = OnceLock::new();
    re(&C, r"([。；;，,、])")
}

/// Split keeping the delimiter at the end of each segment (like a lookbehind).
fn split_keep(s: &str, delims: &[char]) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in s.chars() {
        cur.push(ch);
        if delims.contains(&ch) {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Cut on clause boundaries without splitting a word; never splits UTF-8.
pub fn clause_cap(s: &str, cap: usize) -> String {
    let s = s.trim();
    if s.len() <= cap {
        return s.to_string();
    }
    let _ = clause_split_re();
    let mut out = String::new();
    for seg in split_keep(s, &['。', '；', ';', '，', ',', '、']) {
        let seg = seg.trim();
        if seg.is_empty() {
            continue;
        }
        let cand = if out.is_empty() {
            seg.to_string()
        } else {
            format!("{out}{seg}")
        };
        if cand.len() <= cap {
            out = cand;
        } else {
            break;
        }
    }
    if out.len() >= 24 {
        return out
            .trim_end_matches(['，', ',', '、', '；', ';'])
            .to_string();
    }
    let mut end = cap.min(s.len());
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end]
        .trim_end_matches([' ', ',', ';', '；', '，', '。', '—', '-', '·', '/'])
        .to_string()
}

fn first_sentence_cn(rest: &str) -> String {
    // re.split(r"(?<=。)", rest)[0]
    split_keep(rest, &['。'])
        .into_iter()
        .next()
        .unwrap_or_default()
}

fn first_sentence_plain(text: &str) -> String {
    // re.split(r"(?<=[。.])\s", text)[0]: split only where a space follows.
    let chars: Vec<char> = text.chars().collect();
    for i in 0..chars.len() {
        if (chars[i] == '。' || chars[i] == '.')
            && i + 1 < chars.len()
            && chars[i + 1].is_whitespace()
        {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            return chars[..=i].iter().collect();
        }
    }
    text.to_string()
}

pub fn make_stub(line: &str, pointer: &str) -> String {
    let stub = if let Some(c) = title_re().captures(line) {
        let head = c.get(1).map(|m| m.as_str()).unwrap_or("");
        let rest = c.get(2).map(|m| m.as_str()).unwrap_or("");
        let first = if rest.is_empty() {
            String::new()
        } else {
            first_sentence_cn(rest)
        };
        let body = clause_cap(&first, STUB_CAP.saturating_sub(head.len()));
        format!("{head}{body}")
    } else {
        let prefix = if line.starts_with("- ") { "- " } else { "" };
        let text = &line[prefix.len()..];
        let first = first_sentence_plain(text);
        format!("{prefix}{}", clause_cap(&first, STUB_CAP))
    };
    format!("{}（细节下沉 `{pointer}`）", stub.trim_end_matches('。'))
}

fn is_protected(line: &str) -> bool {
    PROTECTED.iter().any(|p| line.contains(p))
}

pub fn candidates(lines: &[&str], kind: SinkKind) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    for (i, ln) in lines.iter().enumerate() {
        if ln.len() < MIN_LINE || ln.starts_with('#') {
            continue;
        }
        if is_protected(ln) {
            continue;
        }
        match kind {
            SinkKind::Bullet if !ln.starts_with("- ") => continue,
            SinkKind::Para if ln.starts_with('|') || ln.starts_with('`') || ln.starts_with('>') => {
                continue;
            }
            _ => {}
        }
        out.push(i);
    }
    out.sort_by(|a, b| lines[*b].len().cmp(&lines[*a].len()).then(a.cmp(b)));
    out
}

struct Plan {
    items: Vec<(usize, String)>,
    projected: usize,
}

fn plan(
    lines: &[&str],
    kind: SinkKind,
    before: usize,
    budget: usize,
    margin: usize,
    pointer: &str,
) -> Plan {
    let mut items = Vec::new();
    let mut projected = before;
    for i in candidates(lines, kind) {
        if projected <= budget.saturating_sub(margin) {
            break;
        }
        let stub = make_stub(lines[i], pointer);
        let saving = lines[i].len() as i64 - stub.len() as i64;
        if saving < MIN_SAVING as i64 {
            continue;
        }
        items.push((i, stub));
        projected = (projected as i64 - saving).max(0) as usize;
    }
    Plan { items, projected }
}

fn sinkable(cfg: &Config) -> Vec<&Slot> {
    cfg.slots
        .iter()
        .filter(|s| s.sink_archive.is_some())
        .collect()
}

fn process_slot(
    root: &Path,
    slot: &Slot,
    cfg: &Config,
    today: &str,
    margin: usize,
    fix: bool,
) -> std::io::Result<SlotResult> {
    let path = root.join(&slot.path);
    let budget = slot.budget_bytes;
    if !path.is_file() {
        return Ok(SlotResult::new(&slot.name, "missing", 0, budget));
    }
    let bytes_on_disk = fs::metadata(&path)?.len() as usize;
    let raw = fs::read(&path)?;
    let text = String::from_utf8(raw).map_err(|e| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, format!("not UTF-8: {e}"))
    })?;
    // Match the Python guard: splitlines() + "\n".join, so CRLF inputs
    // are rewritten as LF. Budget comparison uses the on-disk byte length.
    let normalized = text.replace("\r\n", "\n").replace("\r", "\n");
    let before = text.len();
    debug_assert_eq!(before, bytes_on_disk);
    if before <= budget {
        return Ok(SlotResult::new(&slot.name, "ok", before, budget));
    }
    let trailing_newline = normalized.ends_with('\n');
    let body = normalized.strip_suffix('\n').unwrap_or(normalized.as_str());
    let lines: Vec<&str> = body.split('\n').collect();
    let arch_rel = slot.sink_archive.clone().unwrap_or_default();
    let arch_name = format!("inject-sink-{}.md", today.replace('-', ""));
    let pointer = format!("~/{}/{arch_name}", arch_rel.trim_end_matches('/'));
    let p = plan(&lines, slot.sink_kind, before, budget, margin, &pointer);
    let mut res = SlotResult::new(&slot.name, "over", before, budget);
    res.projected = Some(p.projected);
    res.sink_count = Some(p.items.len());
    res.sink_titles = Some(
        p.items
            .iter()
            .map(|(i, _)| lines[*i].chars().take(60).collect::<String>())
            .collect(),
    );
    if !fix {
        return Ok(res);
    }
    if p.projected > budget {
        res.status = "over_unfixable".into();
        return Ok(res);
    }
    // 1. backup first (never overwrite an existing backup from the same day)
    let backup_dir = root
        .join(&cfg.paths.state_dir)
        .join("backups")
        .join(format!("{today}-inject-guard"));
    crate::util::ensure_inside(root, &backup_dir)?;
    let arch = root.join(&arch_rel).join(&arch_name);
    crate::util::ensure_inside(root, &arch)?;
    crate::util::ensure_inside(root, &path)?;
    fs::create_dir_all(&backup_dir)?;
    let fname = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "slot".into());
    let backup = backup_dir.join(format!("{fname}.bak"));
    if !backup.exists() {
        fs::copy(&path, &backup)?;
    }
    res.backup = Some(rel(root, &backup));
    // 2. originals into archive, de-duplicated
    fs::create_dir_all(arch.parent().unwrap_or(root))?;
    let mut arch_text = if arch.is_file() {
        fs::read_to_string(&arch)?
    } else {
        format!("# 注入下沉归档 {today}（inject_guard 自动下沉，原文整行保留）\n")
    };
    let mut added = 0;
    for (i, _) in &p.items {
        if !arch_text.contains(lines[*i]) {
            arch_text.push_str(&format!(
                "\n## {} 下沉条目 {today}\n{}\n",
                slot.name, lines[*i]
            ));
            added += 1;
        }
    }
    crate::util::atomic_write(&arch, arch_text.as_bytes())?;
    res.archive = Some(pointer.clone());
    res.archived = Some(added);
    // 3. write back atomically
    let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    for (i, stub) in &p.items {
        out[*i] = stub.clone();
    }
    let mut new_text = out.join("\n");
    if trailing_newline {
        new_text.push('\n');
    }
    if let Err(e) = crate::util::atomic_write(&path, new_text.as_bytes()) {
        res.status = "error".into();
        res.error = Some(format!("write failed: {e}"));
        return Ok(res);
    }
    // 4. read-back verification: within budget and originals archived
    let after = fs::metadata(&path)?.len() as usize;
    let arch_now = fs::read_to_string(&arch).unwrap_or_default();
    if after > budget || p.items.iter().any(|(i, _)| !arch_now.contains(lines[*i])) {
        fs::copy(&backup, &path)?;
        res.status = "rolled_back".into();
        res.bytes_after = Some(after);
        return Ok(res);
    }
    res.status = "fixed".into();
    res.bytes_after = Some(after);
    Ok(res)
}

fn rel(root: &Path, p: &Path) -> String {
    p.strip_prefix(root)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

pub fn guard(
    root: &Path,
    cfg: &Config,
    mode: GuardMode,
    today: &str,
    margin: usize,
) -> Result<GuardReport, String> {
    crate::util::parse_date(today)?;
    let fix = mode == GuardMode::Fix;
    let mut slots = Vec::new();
    for slot in sinkable(cfg) {
        let r = match process_slot(root, slot, cfg, today, margin, fix) {
            Ok(r) => r,
            Err(e) => {
                let mut r = SlotResult::new(&slot.name, "error", 0, slot.budget_bytes);
                r.error = Some(format!("{:?}: {e}", e.kind()));
                r
            }
        };
        slots.push(r);
    }
    Ok(GuardReport {
        date: today.into(),
        fix,
        slots,
    })
}

/// Path helper exposed for tests.
pub fn backup_path(root: &Path, cfg: &Config, today: &str, file: &str) -> PathBuf {
    root.join(&cfg.paths.state_dir)
        .join("backups")
        .join(format!("{today}-inject-guard"))
        .join(format!("{file}.bak"))
}
