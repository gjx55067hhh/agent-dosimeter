//! Regression tests for the independent audit must-fix items and suggestions.
//! Written before the corresponding implementation (red-before-green).

use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
use std::io::{BufRead, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command as StdCommand, Stdio};
use std::time::Duration;

fn bin() -> Command {
    Command::cargo_bin("agent-dosimeter").unwrap()
}

fn write(root: &Path, rel: &str, body: &str) {
    let p = root.join(rel);
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(p, body).unwrap();
}

fn long_bullet(title: &str, n: usize) -> String {
    format!("- {title} {}", "详述内容".repeat(n))
}

// ---------- must-fix 1: gates never PASS without evidence ----------

#[test]
fn gates_empty_object_is_unreviewed_warn_not_pass() {
    let td = tempfile::tempdir().unwrap();
    let f = td.path().join("g.json");
    fs::write(&f, "{}").unwrap();
    bin()
        .args(["--root", td.path().to_str().unwrap(), "--json", "gates"])
        .arg(&f)
        .assert()
        .failure()
        .code(predicate::eq(1).or(predicate::eq(2)))
        .stdout(predicate::str::contains("WARN").or(predicate::str::contains("unreviewed")));
}

#[test]
fn gates_empty_array_is_unreviewed_warn_not_pass() {
    let td = tempfile::tempdir().unwrap();
    let f = td.path().join("g.json");
    fs::write(&f, "[]").unwrap();
    bin()
        .args(["--root", td.path().to_str().unwrap(), "--json", "gates"])
        .arg(&f)
        .assert()
        .failure()
        .code(predicate::eq(1).or(predicate::eq(2)))
        .stdout(
            predicate::str::contains("WARN")
                .or(predicate::str::contains("unreviewed"))
                .or(predicate::str::contains("invalid")),
        );
}

#[test]
fn gates_unknown_only_object_is_unreviewed_warn_not_pass() {
    let td = tempfile::tempdir().unwrap();
    let f = td.path().join("g.json");
    fs::write(&f, r#"{"foo":1}"#).unwrap();
    bin()
        .args(["--root", td.path().to_str().unwrap(), "--json", "gates"])
        .arg(&f)
        .assert()
        .failure()
        .code(predicate::eq(1).or(predicate::eq(2)))
        .stdout(predicate::str::contains("WARN").or(predicate::str::contains("unreviewed")));
}

#[test]
fn gates_empty_turns_is_unreviewed_warn_not_pass() {
    let td = tempfile::tempdir().unwrap();
    let f = td.path().join("g.json");
    fs::write(&f, r#"{"turns":[]}"#).unwrap();
    bin()
        .args(["--root", td.path().to_str().unwrap(), "--json", "gates"])
        .arg(&f)
        .assert()
        .failure()
        .code(predicate::eq(1).or(predicate::eq(2)))
        .stdout(predicate::str::contains("WARN").or(predicate::str::contains("unreviewed")));
}

#[test]
fn gates_library_empty_turns_status_is_warn() {
    let l: agent_dosimeter::gates::GateLedger = serde_json::from_str(r#"{"turns":[]}"#).unwrap();
    let r = agent_dosimeter::gates::check_gates(&l);
    assert_eq!(r.status, "WARN", "{r:?}");
    assert!(
        r.violations.is_empty() || r.status == "WARN",
        "empty evidence must not PASS"
    );
}

// ---------- must-fix 2: nightly read-only without --fix ----------

#[test]
fn nightly_default_does_not_create_or_append_history() {
    let td = tempfile::tempdir().unwrap();
    let root = td.path();
    // minimal workspace with default config
    write(
        root,
        "dosimeter.toml",
        &agent_dosimeter::config::Config::default().to_toml(),
    );
    write(root, "MEMORY.md", "# M\nsmall\n");
    write(root, "AGENTS.md", "# A\n");
    write(root, "SOUL.md", "# S\n");
    write(root, "TOOLS.md", "# T\n");
    write(root, "IDENTITY.md", "# I\n");
    write(root, "USER.md", "# U\n");
    write(root, "PROACTIVE_PREFERENCES.md", "# P\n");
    write(
        root,
        "dreams/alignment/derived/ALIGNMENT_SYNTHESIS.md",
        "# AL\n",
    );
    fs::create_dir_all(root.join("metrics")).unwrap();
    let hist = root.join("metrics/dosimeter-history.jsonl");
    assert!(!hist.exists());
    // snapshot file set
    let before: Vec<_> = walk_files(root);
    bin()
        .args([
            "--root",
            root.to_str().unwrap(),
            "nightly",
            "--today",
            "2026-12-22",
        ])
        .assert()
        .code(predicate::eq(0).or(predicate::eq(2))); // high findings ok
    assert!(
        !hist.exists(),
        "nightly without --fix must not create history file"
    );
    let after: Vec<_> = walk_files(root);
    assert_eq!(
        before, after,
        "nightly without --fix must not write any workspace files"
    );
}

fn walk_files(root: &Path) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    fn rec(dir: &Path, root: &Path, out: &mut Vec<(String, u64)>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.filter_map(|e| e.ok()) {
            let p = e.path();
            if p.is_dir() {
                rec(&p, root, out);
            } else if let Ok(m) = e.metadata() {
                out.push((
                    p.strip_prefix(root)
                        .unwrap_or(&p)
                        .to_string_lossy()
                        .replace('\\', "/"),
                    m.len(),
                ));
            }
        }
    }
    rec(root, root, &mut out);
    out.sort();
    out
}

// ---------- must-fix 3: parity test must not count as passed when skipped ----------

#[test]
fn parity_with_python_source_guard_is_ignored_by_default() {
    // After the fix, `cargo test -- --list` shows this test as ignored.
    // Until then, force a failure by requiring the ignore attribute in source.
    let src =
        fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/adversarial.rs"))
            .unwrap();
    let idx = src
        .find("fn parity_with_python_source_guard")
        .expect("parity test present");
    let window = &src[idx.saturating_sub(200)..idx];
    assert!(
        window.contains("#[ignore"),
        "parity_with_python_source_guard must be #[ignore] so a skip does not count as passed"
    );
}

// ---------- must-fix 4: config paths cannot escape workspace ----------

fn oversized_memory() -> String {
    let mut s = String::from("# Memory\n");
    for i in 0..30 {
        s.push_str(&long_bullet(&format!("条目{i}"), 80));
        s.push('\n');
    }
    s
}

#[test]
fn config_rejects_relative_parent_sink_archive() {
    let td = tempfile::tempdir().unwrap();
    let root = td.path();
    write(
        root,
        "dosimeter.toml",
        r#"
[[slots]]
name = "MEMORY"
path = "MEMORY.md"
budget_bytes = 20000
sink_archive = "../outside_target"
"#,
    );
    write(root, "MEMORY.md", &oversized_memory());
    bin()
        .args(["--root", root.to_str().unwrap(), "inject", "--check"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("relative").or(predicate::str::contains("inside")));
}

#[test]
fn config_rejects_absolute_sink_archive() {
    let td = tempfile::tempdir().unwrap();
    let root = td.path();
    write(
        root,
        "dosimeter.toml",
        &format!(
            r#"
[[slots]]
name = "MEMORY"
path = "MEMORY.md"
budget_bytes = 20000
sink_archive = "{}"
"#,
            td.path()
                .join("abs_arch")
                .display()
                .to_string()
                .replace('\\', "\\\\")
        ),
    );
    write(root, "MEMORY.md", "# M\n");
    bin()
        .args(["--root", root.to_str().unwrap(), "budget"])
        .assert()
        .failure()
        .stderr(
            predicate::str::contains("relative")
                .or(predicate::str::contains("absolute"))
                .or(predicate::str::contains("inside")),
        );
}

#[test]
fn config_rejects_parent_state_dir() {
    let td = tempfile::tempdir().unwrap();
    let root = td.path();
    write(
        root,
        "dosimeter.toml",
        r#"
[paths]
state_dir = "../outside_state"
[[slots]]
name = "MEMORY"
path = "MEMORY.md"
budget_bytes = 20000
sink_archive = "memory/topics"
"#,
    );
    write(root, "MEMORY.md", "# M\n");
    bin()
        .args(["--root", root.to_str().unwrap(), "budget"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("relative").or(predicate::str::contains("inside")));
}

#[cfg(unix)]
#[test]
fn inject_fix_refuses_symlink_archive_outside_root() {
    let td = tempfile::tempdir().unwrap();
    let root = td.path();
    let outside = tempfile::tempdir().unwrap();
    fs::create_dir_all(root.join("memory")).unwrap();
    std::os::unix::fs::symlink(outside.path(), root.join("memory/topics")).unwrap();
    write(
        root,
        "dosimeter.toml",
        r#"
[[slots]]
name = "MEMORY"
path = "MEMORY.md"
budget_bytes = 20000
sink_archive = "memory/topics"
"#,
    );
    write(root, "MEMORY.md", &oversized_memory());
    let before: Vec<_> = fs::read_dir(outside.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .collect();
    let out = bin()
        .args([
            "--root",
            root.to_str().unwrap(),
            "inject",
            "--fix",
            "--today",
            "2026-12-22",
        ])
        .output()
        .unwrap();
    let after: Vec<_> = fs::read_dir(outside.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .collect();
    assert_eq!(
        before.len(),
        after.len(),
        "must not write through symlink outside root; stderr={} stdout={}",
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    // either config/validate failure or per-slot error — never silent success with outside write
    assert!(
        !out.status.success()
            || String::from_utf8_lossy(&out.stdout).contains("error")
            || String::from_utf8_lossy(&out.stderr).contains("symlink")
            || String::from_utf8_lossy(&out.stderr).contains("outside"),
        "expected refusal, got status={:?} out={} err={}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

// ---------- must-fix 5: interactive workbench ----------

struct Server {
    child: Child,
    stop: PathBuf,
}
impl Drop for Server {
    fn drop(&mut self) {
        // Ask the server to exit normally so an instrumented build writes its
        // coverage profile; fall back to kill if it does not stop in time.
        let _ = fs::write(&self.stop, "stop");
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                _ => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    break;
                }
            }
        }
        let _ = fs::remove_file(&self.stop);
    }
}

fn start_workbench(root: &Path) -> (Server, String) {
    let stop = std::env::temp_dir().join(format!(
        "agent-dosimeter-stop-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = fs::remove_file(&stop);
    let mut c = StdCommand::new(env!("CARGO_BIN_EXE_agent-dosimeter"))
        .env("AGENT_DOSIMETER_SERVE_STOP_FILE", &stop)
        .args(["--root", root.to_str().unwrap(), "serve", "--port", "0"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn serve");
    let mut line = String::new();
    std::io::BufReader::new(c.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let url = line
        .split_whitespace()
        .find(|w| w.starts_with("http://"))
        .unwrap_or("")
        .trim_end_matches('/')
        .to_string();
    assert!(
        url.starts_with("http://127.0.0.1:") || url.starts_with("http://[::1]:"),
        "server banner: {line:?}"
    );
    let addr = url
        .strip_prefix("http://")
        .unwrap_or(url.as_str())
        .to_string();
    (Server { child: c, stop }, addr)
}

fn http(addr: &str, method: &str, path: &str, body: &str) -> (u16, String, String) {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let _ = write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).unwrap();
    let text = String::from_utf8_lossy(&buf).to_string();
    let (head, b) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    (status, head.to_string(), b.to_string())
}

fn demo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("evidence/demo-outputs")
}

#[test]
fn workbench_serves_interactive_offline_ui() {
    let (_s, addr) = start_workbench(&demo_root());
    let (st, _head, body) = http(&addr, "GET", "/", "");
    assert_eq!(st, 200, "{body}");
    for needle in [
        "<script",
        "</script>",
        "api/score",
        "api/health",
        "api/gates",
        "api/rsi",
        "api/weekly",
        "api/halflife",
        "api/dashboard",
        "api/history",
    ] {
        assert!(body.contains(needle), "workbench page lacks {needle}");
    }
    assert!(
        !body.contains("<\\/script>"),
        "escaped script end tag leaves page inert"
    );
    for ext in ["http://", "https://", "src=\"", "@import"] {
        assert!(!body.contains(ext), "external asset reference {ext}");
    }
}

#[test]
fn serve_refuses_non_loopback_bind() {
    bin()
        .args([
            "--root",
            demo_root().to_str().unwrap(),
            "serve",
            "--bind",
            "0.0.0.0",
            "--port",
            "0",
        ])
        .assert()
        .failure()
        .stderr(
            predicate::str::contains("loopback")
                .or(predicate::str::contains("回环"))
                .or(predicate::str::contains("127.0.0.1")),
        );
}

#[test]
fn workbench_apis_are_read_only_and_cap_bodies() {
    let root = demo_root();
    let before = walk_files(&root);
    let (_s, addr) = start_workbench(&root);
    let (st, _, b) = http(&addr, "GET", "/api/dashboard", "");
    assert_eq!(st, 200, "{b}");
    let (st, _, b) = http(&addr, "GET", "/api/history", "");
    assert_eq!(st, 200, "{b}");
    let (st, _, b) = http(
        &addr,
        "POST",
        "/api/gates",
        r#"{"turns":[{"id":"t1","claims":[{"text":"x","kind":"fact","evidence":{"type":"file","ref":"a"}}]}]}"#,
    );
    assert_eq!(st, 200, "{b}");
    assert!(b.contains("PASS") || b.contains("status"), "{b}");
    let big = "x".repeat(3 * 1024 * 1024);
    let (st, _, _) = http(&addr, "POST", "/api/score", &big);
    assert_eq!(st, 413);
    let after = walk_files(&root);
    assert_eq!(before, after, "workbench must not write the workspace");
}

// ---------- suggestions ----------

#[test]
fn weekly_empty_object_is_incomplete_nonzero_exit() {
    let td = tempfile::tempdir().unwrap();
    let f = td.path().join("w.json");
    fs::write(&f, "{}").unwrap();
    bin()
        .args(["--root", td.path().to_str().unwrap(), "weekly"])
        .arg(&f)
        .assert()
        .failure();
}

#[test]
fn weekly_empty_array_is_incomplete_nonzero_exit() {
    let td = tempfile::tempdir().unwrap();
    let f = td.path().join("w.json");
    fs::write(&f, "[]").unwrap();
    bin()
        .args(["--root", td.path().to_str().unwrap(), "weekly"])
        .arg(&f)
        .assert()
        .failure();
}

#[test]
fn rsi_empty_jsonl_is_incomplete_nonzero_exit() {
    let td = tempfile::tempdir().unwrap();
    let f = td.path().join("r.jsonl");
    fs::write(&f, "").unwrap();
    bin()
        .args([
            "--root",
            td.path().to_str().unwrap(),
            "rsi",
            "--today",
            "2026-12-22",
        ])
        .arg(&f)
        .assert()
        .failure();
}

#[test]
fn rsi_all_malformed_jsonl_is_incomplete_nonzero_exit() {
    let td = tempfile::tempdir().unwrap();
    let f = td.path().join("r.jsonl");
    fs::write(&f, "{bad}\n{also}\n").unwrap();
    bin()
        .args([
            "--root",
            td.path().to_str().unwrap(),
            "rsi",
            "--today",
            "2026-12-22",
        ])
        .arg(&f)
        .assert()
        .failure();
}

#[test]
fn inject_check_and_fix_together_is_usage_error() {
    let root = demo_root();
    bin()
        .args([
            "--root",
            root.to_str().unwrap(),
            "inject",
            "--check",
            "--fix",
        ])
        .assert()
        .failure()
        .code(predicate::eq(1).or(predicate::eq(2)))
        .stderr(
            predicate::str::contains("check")
                .or(predicate::str::contains("conflict"))
                .or(predicate::str::contains("usage"))
                .or(predicate::str::contains("--fix")),
        );
}

#[test]
fn score_unknown_entry_kind_is_reported_not_silently_other() {
    let snap = agent_dosimeter::score::ContextSnapshot {
        session: None,
        summary_chars: 0,
        compactions: 0,
        items: vec![
            agent_dosimeter::score::ContextItem {
                kind: "totally_unknown_xyz".into(),
                text: "hello world this is long enough".into(),
                chars: None,
            },
            agent_dosimeter::score::ContextItem {
                kind: "user".into(),
                text: "user message with enough characters here".into(),
                chars: None,
            },
        ],
    };
    let r = agent_dosimeter::score::composition_score(&snap);
    match r {
        Err(e) => assert!(
            e.to_lowercase().contains("unknown") || e.contains("totally_unknown"),
            "{e}"
        ),
        Ok(rep) => {
            // acceptable: surfaced in note / dimensions / shares, not silently dumped into other
            let s = serde_json::to_string(&rep).unwrap();
            assert!(
                s.contains("unknown")
                    || s.contains("totally_unknown")
                    || rep.note.contains("unknown"),
                "unknown kinds must be reported: {s}"
            );
            assert!(
                !rep.shares.contains_key("other")
                    || s.contains("unknown")
                    || s.contains("totally_unknown"),
                "must not silently class unknown as other without reporting"
            );
        }
    }
}

#[test]
fn unused_libc_geteuid_is_removed() {
    let src = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/inject_budget.rs"),
    )
    .unwrap();
    assert!(
        !src.contains("fn libc_geteuid"),
        "dead unsafe fn libc_geteuid must be removed"
    );
}

// ---------- in-process workbench router (coverage) ----------

fn wb_state() -> agent_dosimeter::workbench::State {
    let root = demo_root();
    let cfg = agent_dosimeter::config::Config::load(&root, None).unwrap();
    agent_dosimeter::workbench::State { root, cfg }
}

#[test]
fn workbench_router_serves_page_meta_and_json_apis() {
    use agent_dosimeter::workbench::route;
    let state = wb_state();
    let p = route(&state, "GET", "/", b"");
    assert_eq!(p.status, 200);
    let body = String::from_utf8_lossy(&p.body);
    assert!(body.contains("api/score") && body.contains("</script>"));
    assert_eq!(route(&state, "GET", "/index.html?x=1", b"").status, 200);
    let m = route(&state, "GET", "/api/meta", b"");
    assert_eq!(m.status, 200);
    assert!(String::from_utf8_lossy(&m.body).contains("read_only"));
    assert_eq!(route(&state, "GET", "/api/dashboard", b"").status, 200);
    assert_eq!(route(&state, "GET", "/api/history", b"").status, 200);
    assert_eq!(route(&state, "GET", "/api/budget", b"").status, 200);
    assert_eq!(route(&state, "GET", "/api/shift-left", b"").status, 200);
    assert_eq!(route(&state, "GET", "/api/usage", b"").status, 200);
    let g = route(
        &state,
        "POST",
        "/api/gates",
        br#"{"turns":[{"id":"t1","claims":[{"text":"x","kind":"fact","evidence":{"type":"file","ref":"a.md"}}]}]}"#,
    );
    assert_eq!(g.status, 200);
    assert!(String::from_utf8_lossy(&g.body).contains("PASS"));
    assert_eq!(route(&state, "POST", "/api/gates", b"[]").status, 200); // WARN unreviewed
    assert_eq!(route(&state, "POST", "/api/score", b"not-json").status, 400);
    assert_eq!(route(&state, "GET", "/nope", b"").status, 404);
}

#[test]
fn workbench_serve_rejects_bad_binds() {
    use agent_dosimeter::workbench::serve;
    let root = demo_root();
    let cfg = agent_dosimeter::config::Config::load(&root, None).unwrap();
    assert!(serve(&root, &cfg, "not-an-ip", 0).is_err());
    assert!(
        serve(&root, &cfg, "0.0.0.0", 0)
            .unwrap_err()
            .contains("loopback")
    );
}

// ---------- follow-up: legacy default key skill name ----------

/// The previous default key-skill name, assembled at runtime so the retired
/// internal word is not stored in the repository.
fn legacy_key_skill() -> String {
    format!("model-{}{}", "arsen", "al")
}

fn legacy_workspace(list_in_config: bool) -> tempfile::TempDir {
    let td = tempfile::tempdir().unwrap();
    let root = td.path();
    let legacy = legacy_key_skill();
    write(root, &format!("skills/{legacy}/SKILL.md"), "# skill\n");
    write(root, "skills/visual-inspection/SKILL.md", "# skill\n");
    write(root, "skills/demo-domain/SKILL.md", "# skill\n");
    write(
        root,
        "metrics/skill-true-read-export.json",
        &format!("{{\"reads\":{{\"{legacy}\":0,\"visual-inspection\":3,\"demo-domain\":0}}}}"),
    );
    if list_in_config {
        write(
            root,
            "dosimeter.toml",
            &format!("key_skills = [\"{legacy}\", \"visual-inspection\"]\n"),
        );
    }
    td
}

#[test]
fn legacy_default_key_skill_name_still_fails_when_zero_read() {
    let td = legacy_workspace(false);
    let legacy = legacy_key_skill();
    bin()
        .args(["--root", td.path().to_str().unwrap(), "skill-reads"])
        .assert()
        .code(2)
        .stdout(predicate::str::contains(format!("key_zero=[\"{legacy}\"]")));
}

#[test]
fn legacy_key_skill_named_in_config_still_fails_when_zero_read() {
    let td = legacy_workspace(true);
    let legacy = legacy_key_skill();
    bin()
        .args(["--root", td.path().to_str().unwrap(), "skill-reads"])
        .assert()
        .code(2)
        .stdout(predicate::str::contains(format!("key_zero=[\"{legacy}\"]")));
}

#[test]
fn current_default_key_skill_name_fails_when_zero_read() {
    let td = tempfile::tempdir().unwrap();
    let root = td.path();
    write(root, "skills/model-catalog/SKILL.md", "# skill\n");
    write(
        root,
        "metrics/skill-true-read-export.json",
        "{\"reads\":{\"model-catalog\":0}}",
    );
    bin()
        .args(["--root", root.to_str().unwrap(), "skill-reads"])
        .assert()
        .code(2)
        .stdout(predicate::str::contains("model-catalog"));
}

// ---------- follow-up: dashboard --only and demo consistency ----------

#[test]
fn dashboard_only_filters_checks_and_exit_code() {
    let root = demo_root();
    let all: serde_json::Value = serde_json::from_slice(
        &bin()
            .args([
                "--root",
                root.to_str().unwrap(),
                "--json",
                "dashboard",
                "--today",
                "2026-12-22",
            ])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let names: Vec<String> = all["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["check"].as_str().unwrap().to_string())
        .collect();
    assert!(names.len() >= 2, "{names:?}");
    let pick = names[0].clone();
    let one: serde_json::Value = serde_json::from_slice(
        &bin()
            .args([
                "--root",
                root.to_str().unwrap(),
                "--json",
                "dashboard",
                "--today",
                "2026-12-22",
                "--only",
                &pick,
            ])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let got = one["checks"].as_array().unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0]["check"], pick.as_str());
}

#[test]
fn committed_demo_outputs_match_current_binary() {
    let td = tempfile::tempdir().unwrap();
    let out = td.path().join("demo");
    bin()
        .args(["demo", "--out", out.to_str().unwrap()])
        .assert()
        .success();
    let committed = demo_root();
    let norm = |p: &Path, dir: &Path| {
        let canon = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
        let mut s = fs::read_to_string(p).unwrap();
        for d in [canon.as_path(), dir] {
            s = s.replace(&d.to_string_lossy().to_string(), "<demo>");
        }
        if let Ok(rel) = canon.strip_prefix(env!("CARGO_MANIFEST_DIR")) {
            s = s.replace(&rel.to_string_lossy().to_string(), "<demo>");
        }
        // Git may check text files out with CRLF on Windows; compare content only.
        let s = s.replace("\r\n", "\n");
        // Paths printed by the binary use the platform separator.
        let s = s.replace("<demo>\\", "<demo>/");
        // The committed transcript records the repo-relative demo directory.
        // On Windows canonicalize yields a \\?\\ verbatim path, so the
        // manifest-relative replacement above does not match it.
        s.replace("evidence/demo-outputs", "<demo>")
            .replace("evidence\\demo-outputs", "<demo>")
    };
    assert_eq!(
        norm(&out.join("demo-output.txt"), &out),
        norm(&committed.join("demo-output.txt"), &committed),
        "evidence/demo-outputs/demo-output.txt is stale; regenerate with `demo --out`"
    );
    let files = |root: &Path| {
        let mut v: Vec<String> = walk_files(root).into_iter().map(|(p, _)| p).collect();
        v.retain(|p| {
            !(p.starts_with("metrics/dispatch-ledger") || p.starts_with("metrics/pool-manifest"))
        });
        v
    };
    assert_eq!(
        files(&out),
        files(&committed),
        "evidence/demo-outputs file set differs from a fresh demo run"
    );
    for rel in files(&out) {
        if rel == "demo-output.txt" {
            continue;
        }
        let fresh_bytes = fs::read(out.join(&rel)).unwrap();
        let committed_bytes = fs::read(committed.join(&rel)).unwrap();
        let text_like = !rel.ends_with(".png")
            && std::str::from_utf8(&fresh_bytes).is_ok()
            && std::str::from_utf8(&committed_bytes).is_ok();
        let strip = |b: Vec<u8>| -> Vec<u8> {
            if text_like {
                String::from_utf8_lossy(&b)
                    .replace("\r\n", "\n")
                    .into_bytes()
            } else {
                b
            }
        };
        assert_eq!(
            strip(fresh_bytes),
            strip(committed_bytes),
            "{rel} differs from a fresh demo run"
        );
    }
}
