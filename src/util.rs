//! Shared helpers: time parsing, JSONL reading, atomic writes, statistics.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, NaiveDate, NaiveDateTime};

/// Parse RFC 3339 (with offset) or naive `YYYY-MM-DD[ T]HH:MM[:SS]`,
/// interpreting naive values at `naive_offset_minutes`. Returns Unix seconds.
pub fn parse_ts(s: &str, naive_offset_minutes: i32) -> Option<i64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(dt.timestamp());
    }
    for fmt in [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M",
        "%Y-%m-%dT%H:%M",
    ] {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(s, fmt) {
            return Some(ndt.and_utc().timestamp() - i64::from(naive_offset_minutes) * 60);
        }
    }
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        let ndt = d.and_hms_opt(0, 0, 0)?;
        return Some(ndt.and_utc().timestamp() - i64::from(naive_offset_minutes) * 60);
    }
    None
}

pub fn parse_date(s: &str) -> Result<NaiveDate, String> {
    NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d")
        .map_err(|_| format!("invalid date {s:?}, expected YYYY-MM-DD"))
}

pub fn now_unix() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn mtime_unix(path: &Path) -> Option<i64> {
    let m = fs::metadata(path).ok()?.modified().ok()?;
    Some(match m.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs() as i64),
    })
}

/// Read a JSONL file. Blank lines are skipped; malformed lines are counted.
pub fn read_jsonl<T: serde::de::DeserializeOwned>(path: &Path) -> std::io::Result<(Vec<T>, usize)> {
    let text = fs::read_to_string(path)?;
    let mut out = Vec::new();
    let mut bad = 0;
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<T>(line) {
            Ok(v) => out.push(v),
            Err(_) => bad += 1,
        }
    }
    Ok((out, bad))
}

/// Write via a temp file in the same directory and rename over the target.
/// Ensure `target` resolves inside `root`, refusing absolute escapes and
/// symlinks (including symlinked parents) that point outside the workspace.
pub fn ensure_inside(root: &Path, target: &Path) -> std::io::Result<()> {
    let root_canon = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    // Walk existing parents; the final component may not exist yet.
    let mut probe = target.to_path_buf();
    while !probe.exists() {
        match probe.parent() {
            Some(p) if p != probe => probe = p.to_path_buf(),
            _ => break,
        }
    }
    if probe.exists() {
        let canon = fs::canonicalize(&probe)?;
        if !canon.starts_with(&root_canon) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!(
                    "refusing write outside workspace root ({} is outside {})",
                    canon.display(),
                    root_canon.display()
                ),
            ));
        }
    } else {
        // Nothing on the path exists yet: require the joined path's normal form
        // to stay under root without relying on filesystem links.
        let joined = if target.is_absolute() {
            target.to_path_buf()
        } else {
            root.join(target)
        };
        let mut norm = PathBuf::new();
        for c in joined.components() {
            match c {
                std::path::Component::ParentDir => {
                    if !norm.pop() {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::PermissionDenied,
                            "refusing write that escapes workspace root via ..",
                        ));
                    }
                }
                std::path::Component::RootDir | std::path::Component::Prefix(_) => {
                    norm.push(c);
                }
                std::path::Component::CurDir => {}
                std::path::Component::Normal(s) => norm.push(s),
            }
        }
        if !norm.starts_with(&root_canon) && !norm.starts_with(root) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!(
                    "refusing write outside workspace root ({})",
                    target.display()
                ),
            ));
        }
    }
    Ok(())
}

pub fn atomic_write(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let tmp = dir.join(format!(".{name}.dosimeter-{}.tmp", std::process::id()));
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    match fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

pub fn median(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut v = values.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    })
}

pub fn round_to(x: f64, places: i32) -> f64 {
    let f = 10f64.powi(places);
    (x * f).round() / f
}

pub fn char_len(s: &str) -> usize {
    s.chars().count()
}
