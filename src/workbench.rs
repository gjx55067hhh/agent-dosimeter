//! Local interactive workbench: a loopback-only HTTP server that exposes
//! score, health, gates, RSI, weekly, half-life, dashboard, history and the
//! shift-left / budget / usage surfaces. Fully offline and read-only with
//! respect to the workspace: the page and all assets are embedded; no
//! external requests, cookies or credentials; POST bodies are analysed in
//! memory and never written to disk.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::json;

use crate::config::Config;

/// Maximum accepted request body (2 MiB).
pub const MAX_BODY: usize = 2 * 1024 * 1024;
const MAX_HEADER_BYTES: usize = 16 * 1024;

pub const INDEX_HTML: &str = include_str!("workbench.html");

pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

fn json_response(status: u16, v: &serde_json::Value) -> Response {
    Response {
        status,
        content_type: "application/json; charset=utf-8",
        body: serde_json::to_vec_pretty(v).unwrap_or_default(),
    }
}

fn error(status: u16, msg: impl Into<String>) -> Response {
    json_response(status, &json!({"error": msg.into()}))
}

fn parse_object<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, String> {
    let v: serde_json::Value =
        serde_json::from_slice(body).map_err(|e| format!("invalid JSON: {e}"))?;
    if !v.is_object() && !v.is_array() {
        return Err("expected a JSON object or array".into());
    }
    serde_json::from_value(v).map_err(|e| format!("invalid payload: {e}"))
}

/// Shared server state (workspace root + config). Read-only.
#[derive(Clone)]
pub struct State {
    pub root: PathBuf,
    pub cfg: Config,
}

/// Route one request. Pure apart from reading workspace files.
pub fn route(state: &State, method: &str, path: &str, body: &[u8]) -> Response {
    let path = path.split('?').next().unwrap_or(path);
    match (method, path) {
        ("GET", "/") | ("GET", "/index.html") => Response {
            status: 200,
            content_type: "text/html; charset=utf-8",
            body: INDEX_HTML.as_bytes().to_vec(),
        },
        ("GET", "/api/meta") => json_response(
            200,
            &json!({
                "name": "agent-dosimeter",
                "version": env!("CARGO_PKG_VERSION"),
                "root": state.root.display().to_string(),
                "surfaces": [
                    "dashboard", "history", "budget", "shift-left", "usage",
                    "score", "health", "gates", "rsi", "weekly", "halflife"
                ],
                "read_only": true,
            }),
        ),
        ("GET", "/api/dashboard") => match crate::dashboard::dashboard(
            &state.root,
            &state.cfg,
            crate::util::now_unix(),
            &chrono::Local::now()
                .date_naive()
                .format("%Y-%m-%d")
                .to_string(),
        ) {
            Ok(r) => json_response(200, &serde_json::to_value(r).unwrap_or_default()),
            Err(e) => error(500, e),
        },
        ("GET", "/api/history") => match read_history(&state.root, &state.cfg) {
            Ok(v) => json_response(200, &v),
            Err(e) => error(500, e),
        },
        ("GET", "/api/budget") => match crate::budget::budget_audit(&state.root, &state.cfg) {
            Ok(r) => json_response(200, &serde_json::to_value(r).unwrap_or_default()),
            Err(e) => error(500, e.to_string()),
        },
        ("GET", "/api/shift-left") => {
            let r = crate::audit::shift_left(&state.root, &state.cfg, crate::util::now_unix());
            json_response(200, &serde_json::to_value(r).unwrap_or_default())
        }
        ("GET", "/api/usage") => {
            let ledger = state.root.join(&state.cfg.paths.ledger);
            let rows = match crate::audit::load_ledger(&ledger) {
                Some((r, _)) => r,
                None => Vec::new(),
            };
            let r = crate::usage::usage_metrics_tz(
                &rows,
                50,
                &state.cfg.wip,
                Some(crate::util::now_unix()),
                state.cfg.thresholds.naive_utc_offset_minutes,
                state.cfg.thresholds.non_subagent_pass_pct,
            );
            json_response(200, &serde_json::to_value(r).unwrap_or_default())
        }
        ("POST", "/api/score") => match parse_object::<crate::score::ContextSnapshot>(body) {
            Ok(snap) => match crate::score::composition_score(&snap) {
                Ok(r) => json_response(200, &serde_json::to_value(r).unwrap_or_default()),
                Err(e) => error(400, e),
            },
            Err(e) => error(400, e),
        },
        ("POST", "/api/health") => match parse_health(body) {
            Ok(sessions) => {
                let r: Vec<_> = sessions
                    .iter()
                    .map(crate::health::defensive_health)
                    .collect();
                json_response(200, &serde_json::to_value(r).unwrap_or_default())
            }
            Err(e) => error(400, e),
        },
        ("POST", "/api/gates") => match parse_object::<crate::gates::GateLedger>(body) {
            Ok(l) => {
                let r = crate::gates::check_gates(&l);
                json_response(200, &serde_json::to_value(r).unwrap_or_default())
            }
            Err(e) => error(400, e),
        },
        ("POST", "/api/rsi") => match parse_rsi(body) {
            Ok(events) => {
                if events.is_empty() {
                    return error(400, "no RSI evidence");
                }
                let today = chrono::Local::now()
                    .date_naive()
                    .format("%Y-%m-%d")
                    .to_string();
                let r = crate::rsi::rsi_metrics(&events, &today);
                json_response(200, &serde_json::to_value(r).unwrap_or_default())
            }
            Err(e) => error(400, e),
        },
        ("POST", "/api/weekly") => match parse_weekly(body) {
            Ok((events, expected, received, previous)) => {
                if events.is_empty() && expected == 0 && received == 0 {
                    return error(400, "no weekly evidence");
                }
                let r =
                    crate::weekly::weekly_metrics(&events, expected, received, previous.as_deref());
                json_response(200, &serde_json::to_value(r).unwrap_or_default())
            }
            Err(e) => error(400, e),
        },
        ("POST", "/api/halflife") => match parse_object::<HalflifeIn>(body) {
            Ok(h) => match crate::halflife::fit_half_life(&h.series, h.threshold) {
                Ok(r) => json_response(200, &serde_json::to_value(r).unwrap_or_default()),
                Err(e) => error(400, e),
            },
            Err(e) => error(400, e),
        },
        _ => error(404, format!("not found: {method} {path}")),
    }
}

#[derive(serde::Deserialize)]
struct HalflifeIn {
    series: Vec<crate::halflife::Sample>,
    #[serde(default)]
    threshold: Option<f64>,
}

fn parse_health(body: &[u8]) -> Result<Vec<crate::health::HealthInput>, String> {
    let v: serde_json::Value =
        serde_json::from_slice(body).map_err(|e| format!("invalid JSON: {e}"))?;
    if let Some(arr) = v.as_array() {
        return serde_json::from_value(serde_json::Value::Array(arr.clone()))
            .map_err(|e| format!("invalid health list: {e}"));
    }
    if let Some(obj) = v.as_object() {
        if let Some(sessions) = obj.get("sessions") {
            return serde_json::from_value(sessions.clone())
                .map_err(|e| format!("invalid health sessions: {e}"));
        }
        return Ok(vec![
            serde_json::from_value(v).map_err(|e| format!("invalid health input: {e}"))?,
        ]);
    }
    Err("expected health object or array".into())
}

fn parse_rsi(body: &[u8]) -> Result<Vec<crate::rsi::RsiEvent>, String> {
    let v: serde_json::Value =
        serde_json::from_slice(body).map_err(|e| format!("invalid JSON: {e}"))?;
    if let Some(arr) = v.as_array() {
        return serde_json::from_value(serde_json::Value::Array(arr.clone()))
            .map_err(|e| format!("invalid RSI list: {e}"));
    }
    if let Some(obj) = v.as_object() {
        if let Some(events) = obj.get("events") {
            return serde_json::from_value(events.clone())
                .map_err(|e| format!("invalid RSI events: {e}"));
        }
        return Ok(vec![
            serde_json::from_value(v).map_err(|e| format!("invalid RSI event: {e}"))?,
        ]);
    }
    Err("expected RSI object or array".into())
}

type WeeklyParsed = (
    Vec<crate::weekly::WeeklyEvent>,
    u64,
    u64,
    Option<Vec<crate::weekly::WeeklyEvent>>,
);

fn parse_weekly(body: &[u8]) -> Result<WeeklyParsed, String> {
    #[derive(serde::Deserialize, Default)]
    struct W {
        #[serde(default)]
        events: Vec<crate::weekly::WeeklyEvent>,
        #[serde(default)]
        previous: Option<Vec<crate::weekly::WeeklyEvent>>,
        #[serde(default)]
        expected_uploads: u64,
        #[serde(default)]
        received_uploads: u64,
    }
    let v: serde_json::Value =
        serde_json::from_slice(body).map_err(|e| format!("invalid JSON: {e}"))?;
    if v.is_array() {
        let events: Vec<crate::weekly::WeeklyEvent> =
            serde_json::from_value(v).map_err(|e| format!("invalid weekly events: {e}"))?;
        return Ok((events, 0, 0, None));
    }
    let w: W = serde_json::from_value(v).map_err(|e| format!("invalid weekly payload: {e}"))?;
    Ok((w.events, w.expected_uploads, w.received_uploads, w.previous))
}

fn read_history(root: &Path, cfg: &Config) -> Result<serde_json::Value, String> {
    let hist = root.join(&cfg.paths.history);
    if !hist.is_file() {
        return Ok(json!({"lines": [], "note": "history file missing"}));
    }
    let text = std::fs::read_to_string(&hist).map_err(|e| e.to_string())?;
    let mut lines = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<serde_json::Value>(line) {
            Ok(v) => lines.push(v),
            Err(_) => lines.push(json!({"raw": line})),
        }
    }
    Ok(json!({"lines": lines}))
}

/// Split a host[:port] authority into host and optional port text.
/// Returns None when the port part is malformed.
fn split_authority(v: &str) -> Option<(&str, Option<&str>)> {
    if let Some(rest) = v.strip_prefix('[') {
        let end = rest.find(']')?;
        let host = &v[..end + 2];
        let tail = &rest[end + 1..];
        if tail.is_empty() {
            return Some((host, None));
        }
        return tail.strip_prefix(':').map(|p| (host, Some(p)));
    }
    match v.split_once(':') {
        Some((h, p)) => {
            if p.contains(':') {
                None
            } else {
                Some((h, Some(p)))
            }
        }
        None => Some((v, None)),
    }
}

fn valid_port(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 5
        && p.bytes().all(|b| b.is_ascii_digit())
        && p.parse::<u32>().is_ok_and(|n| n <= 65535)
}

/// True when a Host header names this loopback server: 127.0.0.1,
/// localhost or [::1], with an optional numeric port, case-insensitive.
pub fn host_allowed(value: &str) -> bool {
    let v = value.trim();
    if v.is_empty() || !v.is_ascii() {
        return false;
    }
    let Some((host, port)) = split_authority(v) else {
        return false;
    };
    if let Some(p) = port {
        if !valid_port(p) {
            return false;
        }
    }
    let h = host.to_ascii_lowercase();
    h == "127.0.0.1" || h == "localhost" || h == "[::1]"
}

fn header_values<'a>(fields: &'a [(String, String)], name: &str) -> Vec<&'a str> {
    fields
        .iter()
        .filter(|(n, _)| n == name)
        .map(|(_, v)| v.as_str())
        .collect()
}

/// Normalise an authority for comparison: lower-case, drop a default port.
fn norm_authority(v: &str) -> Option<String> {
    let (h, p) = split_authority(v.trim())?;
    let h = h.to_ascii_lowercase();
    match p {
        Some("80") | None => Some(h),
        Some(p) => Some(format!("{h}:{p}")),
    }
}

/// Reject DNS-rebinding requests (foreign, missing or duplicate Host) and
/// cross-site POSTs (foreign Origin, or browser fetch metadata that is not
/// same-origin / direct navigation). Returns the 403 response, or None.
fn check_request_origin(method: &str, fields: &[(String, String)]) -> Option<Response> {
    let hosts = header_values(fields, "host");
    if hosts.len() != 1 || !host_allowed(hosts[0]) {
        return Some(error(
            403,
            "forbidden: Host must be 127.0.0.1, localhost or [::1] (exactly one Host header)",
        ));
    }
    if method.eq_ignore_ascii_case("POST") {
        let origins = header_values(fields, "origin");
        if origins.len() > 1 {
            return Some(error(403, "forbidden: duplicate Origin header"));
        }
        if let Some(o) = origins.first() {
            let ok = o
                .strip_prefix("http://")
                .and_then(norm_authority)
                .zip(norm_authority(hosts[0]))
                .is_some_and(|(a, b)| a == b);
            if !ok {
                return Some(error(403, "forbidden: cross-site POST"));
            }
        }
        let sites = header_values(fields, "sec-fetch-site");
        if sites.len() > 1
            || sites
                .iter()
                .any(|s| !matches!(s.to_ascii_lowercase().as_str(), "same-origin" | "none"))
        {
            return Some(error(403, "forbidden: cross-site POST"));
        }
    }
    None
}

/// Method, path, body and request headers (lower-cased names).
type ParsedRequest = (String, String, Vec<u8>, Vec<(String, String)>);

/// Like the request reader, also returning the request headers (lower-cased names).
fn read_request_with_headers(stream: &TcpStream) -> Result<ParsedRequest, Response> {
    let mut reader = BufReader::new(stream);
    let mut start = String::new();
    reader
        .read_line(&mut start)
        .map_err(|_| error(400, "bad request line"))?;
    let mut parts = start.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    if method.is_empty() {
        return Err(error(400, "empty request"));
    }
    let mut headers = 0usize;
    let mut content_length = 0usize;
    let mut fields: Vec<(String, String)> = Vec::new();
    loop {
        let mut line = String::new();
        reader
            .read_line(&mut line)
            .map_err(|_| error(400, "bad headers"))?;
        headers += line.len();
        if headers > MAX_HEADER_BYTES {
            return Err(error(431, "headers too large"));
        }
        if line == "\r\n" || line == "\n" || line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            fields.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
        let lower = line.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("content-length:") {
            content_length = rest.trim().parse().unwrap_or(0);
        }
    }
    if content_length > MAX_BODY {
        // Drain the declared body so the client can finish sending and still
        // read our 413, instead of hitting a connection reset mid-write.
        let mut left = content_length;
        let mut buf = [0u8; 8192];
        while left > 0 {
            let n = reader.read(&mut buf).unwrap_or(0);
            if n == 0 {
                break;
            }
            left = left.saturating_sub(n);
        }
        return Err(error(413, "body too large"));
    }
    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader
            .read_exact(&mut body)
            .map_err(|_| error(400, "truncated body"))?;
    }
    if let Some(resp) = check_request_origin(&method, &fields) {
        return Err(resp);
    }
    Ok((method, path, body, fields))
}

fn write_response(stream: &mut TcpStream, resp: &Response) -> std::io::Result<()> {
    let reason = match resp.status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        403 => "Forbidden",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        _ => "Error",
    };
    write!(
        stream,
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'; img-src data:; base-uri 'none'; form-action 'none'\r\nX-Content-Type-Options: nosniff\r\n\r\n",
        resp.status,
        reason,
        resp.content_type,
        resp.body.len()
    )?;
    stream.write_all(&resp.body)?;
    Ok(())
}

fn handle(state: Arc<State>, mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let resp = match read_request_with_headers(&stream) {
        Ok((m, p, b, _)) => route(&state, &m, &p, &b),
        Err(r) => r,
    };
    let _ = write_response(&mut stream, &resp);
}

/// Bind `bind:port` (loopback only) and serve until the process is stopped.
/// Prints the listening URL on stdout.
pub fn serve(root: &Path, cfg: &Config, bind: &str, port: u16) -> Result<(), String> {
    let ip: IpAddr = bind
        .parse()
        .map_err(|_| format!("--bind must be an IP address, got {bind:?}"))?;
    if !ip.is_loopback() {
        return Err(format!(
            "workbench only allows loopback binds (127.0.0.1 / ::1), refused {bind}"
        ));
    }
    let listener = TcpListener::bind((ip, port))
        .map_err(|e| format!("cannot listen on {bind}:{port}: {e}"))?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let host = if addr.is_ipv6() {
        format!("[{}]", addr.ip())
    } else {
        addr.ip().to_string()
    };
    println!(
        "Agent Dosimeter workbench listening on http://{}:{}/",
        host,
        addr.port()
    );
    let _ = std::io::stdout().flush();
    let state = Arc::new(State {
        root: root.to_path_buf(),
        cfg: cfg.clone(),
    });
    let pool = Arc::new(Pool::new(8));
    // Graceful stop: when AGENT_DOSIMETER_SERVE_STOP_FILE names a path and that
    // path appears, the accept loop returns normally so the process exits
    // cleanly (and coverage profiles, if instrumented, are written).
    let stop_file = std::env::var_os(STOP_FILE_ENV).map(PathBuf::from);
    if stop_file.is_some() {
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("cannot set non-blocking listener: {e}"))?;
    }
    loop {
        if stop_file.as_ref().is_some_and(|f| f.exists()) {
            println!("Agent Dosimeter workbench stopping (stop file present)");
            let _ = std::io::stdout().flush();
            return Ok(());
        }
        match listener.accept() {
            Ok((conn, _)) => {
                let _ = conn.set_nonblocking(false);
                let state = Arc::clone(&state);
                pool.run(move || handle(state, conn));
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => continue,
        }
    }
}

/// Environment variable naming a file whose existence stops `serve`.
pub const STOP_FILE_ENV: &str = "AGENT_DOSIMETER_SERVE_STOP_FILE";

/// Serve on an already bound loopback listener until `stop` is set.
/// Used by in-process tests; returns the bound address through `listener`.
pub fn serve_listener(
    listener: TcpListener,
    state: State,
    stop: Arc<AtomicBool>,
) -> Result<(), String> {
    if !listener
        .local_addr()
        .map(|a| a.ip().is_loopback())
        .unwrap_or(false)
    {
        return Err("workbench only allows loopback binds (127.0.0.1 / ::1)".into());
    }
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("cannot set non-blocking listener: {e}"))?;
    let state = Arc::new(state);
    let pool = Arc::new(Pool::new(8));
    while !stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((conn, _)) => {
                let _ = conn.set_nonblocking(false);
                let state = Arc::clone(&state);
                pool.run(move || handle(state, conn));
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => continue,
        }
    }
    Ok(())
}

struct Pool {
    tx: std::sync::mpsc::SyncSender<Box<dyn FnOnce() + Send>>,
}

impl Pool {
    fn new(n: usize) -> Self {
        let (tx, rx) = std::sync::mpsc::sync_channel::<Box<dyn FnOnce() + Send>>(64);
        let rx = Arc::new(std::sync::Mutex::new(rx));
        for _ in 0..n {
            let rx = Arc::clone(&rx);
            std::thread::spawn(move || {
                loop {
                    let job = {
                        let guard = match rx.lock() {
                            Ok(g) => g,
                            Err(p) => p.into_inner(),
                        };
                        guard.recv()
                    };
                    match job {
                        Ok(j) => j(),
                        Err(_) => break,
                    }
                }
            });
        }
        Pool { tx }
    }
    fn run(&self, job: impl FnOnce() + Send + 'static) {
        if let Err(e) = self.tx.try_send(Box::new(job)) {
            match e {
                std::sync::mpsc::TrySendError::Full(j)
                | std::sync::mpsc::TrySendError::Disconnected(j) => j(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Shutdown;

    fn demo_state() -> State {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("evidence/demo-outputs");
        let cfg = Config::load(&root, None).unwrap();
        State { root, cfg }
    }

    fn body(r: &Response) -> String {
        String::from_utf8(r.body.clone()).unwrap()
    }

    fn json(r: &Response) -> serde_json::Value {
        serde_json::from_slice(&r.body).unwrap()
    }

    fn snapshot(root: &Path) -> Vec<(String, u64)> {
        fn rec(dir: &Path, root: &Path, out: &mut Vec<(String, u64)>) {
            let Ok(rd) = std::fs::read_dir(dir) else {
                return;
            };
            for e in rd.filter_map(|e| e.ok()) {
                let p = e.path();
                if p.is_dir() {
                    rec(&p, root, out);
                } else if let Ok(m) = std::fs::metadata(&p) {
                    out.push((
                        p.strip_prefix(root).unwrap().to_string_lossy().to_string(),
                        m.len(),
                    ));
                }
            }
        }
        let mut out = Vec::new();
        rec(root, root, &mut out);
        out.sort();
        out
    }

    #[test]
    fn page_and_meta_are_served() {
        let s = demo_state();
        let p = route(&s, "GET", "/", b"");
        assert_eq!(p.status, 200);
        assert!(p.content_type.starts_with("text/html"));
        let h = body(&p);
        assert!(h.contains("<script>") && h.contains("</script>"));
        assert!(!h.contains("<\\/script>"));
        assert!(!h.contains("innerHTML"), "page must not assign innerHTML");
        assert_eq!(route(&s, "GET", "/index.html?x=1", b"").status, 200);
        let m = route(&s, "GET", "/api/meta", b"");
        assert_eq!(m.status, 200);
        let v = json(&m);
        assert_eq!(v["read_only"], true);
        assert_eq!(v["surfaces"].as_array().unwrap().len(), 11);
    }

    #[test]
    fn workspace_get_apis_match_library_results() {
        let s = demo_state();
        let today = chrono::Local::now()
            .date_naive()
            .format("%Y-%m-%d")
            .to_string();
        let d = route(&s, "GET", "/api/dashboard", b"");
        assert_eq!(d.status, 200);
        let want =
            crate::dashboard::dashboard(&s.root, &s.cfg, crate::util::now_unix(), &today).unwrap();
        let got = json(&d);
        assert_eq!(got["checks"].as_array().unwrap().len(), want.checks.len());

        let b = route(&s, "GET", "/api/budget", b"");
        assert_eq!(b.status, 200);
        let want = crate::budget::budget_audit(&s.root, &s.cfg).unwrap();
        assert_eq!(json(&b), serde_json::to_value(want).unwrap());

        let sl = route(&s, "GET", "/api/shift-left", b"");
        assert_eq!(sl.status, 200);
        assert!(json(&sl)["checks"].as_array().unwrap().len() >= 9);

        let u = route(&s, "GET", "/api/usage", b"");
        assert_eq!(u.status, 200);
        assert!(json(&u)["status"].is_string());

        let h = route(&s, "GET", "/api/history", b"");
        assert_eq!(h.status, 200);
        assert!(json(&h)["lines"].is_array());
    }

    #[test]
    fn history_reports_missing_malformed_and_blank_lines() {
        let td = tempfile_dir();
        let cfg = Config::default();
        let s = State {
            root: td.clone(),
            cfg,
        };
        let r = route(&s, "GET", "/api/history", b"");
        assert_eq!(json(&r)["note"], "history file missing");
        let hist = td.join(&s.cfg.paths.history);
        std::fs::create_dir_all(hist.parent().unwrap()).unwrap();
        std::fs::write(
            &hist,
            "{\"date\":\"2026-12-22\",\"diff_count\":3}\n\nnot json\n",
        )
        .unwrap();
        let r = route(&s, "GET", "/api/history", b"");
        let lines = json(&r)["lines"].as_array().unwrap().clone();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["diff_count"], 3);
        assert_eq!(lines[1]["raw"], "not json");
        std::fs::remove_dir_all(&td).ok();
    }

    fn tempfile_dir() -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "agent-dosimeter-wb-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn post_apis_match_library_results() {
        let s = demo_state();
        let score = br#"{"items":[{"kind":"user","text":"please check the evidence for this step"},{"kind":"assistant","text":"checked, here is the evidence and the next step"}]}"#;
        let r = route(&s, "POST", "/api/score", score);
        assert_eq!(r.status, 200, "{}", body(&r));
        let snap: crate::score::ContextSnapshot = serde_json::from_slice(score).unwrap();
        let want = crate::score::composition_score(&snap).unwrap();
        assert_eq!(json(&r)["score"].as_f64().unwrap(), want.score);
        assert_eq!(json(&r)["window_chars"], want.window_chars);

        for health in [
            &br#"[{"session":"a","mean_reply_len":500,"short_reply_share":0.1,"handoff_user_ratio":2,"tools_per_turn":1}]"#[..],
            &br#"{"sessions":[{"session":"a","mean_reply_len":500,"short_reply_share":0.1,"handoff_user_ratio":2,"tools_per_turn":1}]}"#[..],
            &br#"{"session":"a","mean_reply_len":100,"short_reply_share":0.8,"handoff_user_ratio":90,"tools_per_turn":1}"#[..],
        ] {
            let r = route(&s, "POST", "/api/health", health);
            assert_eq!(r.status, 200, "{}", body(&r));
            assert_eq!(json(&r).as_array().unwrap().len(), 1);
        }

        let gates = br#"{"turns":[{"id":"t1","claims":[{"text":"x","kind":"fact","evidence":{"type":"file","ref":"a"}}]}]}"#;
        let r = route(&s, "POST", "/api/gates", gates);
        assert_eq!(json(&r)["status"], "PASS");
        let r = route(&s, "POST", "/api/gates", b"{}");
        assert_eq!(json(&r)["status"], "WARN");
        let r = route(&s, "POST", "/api/gates", b"[]");
        assert_eq!(json(&r)["status"], "WARN");

        let ev = r#"{"id":"e1","stations":["output","verdict","attribution","encoding","verification"],"persisted":true,"attribution_correct":true}"#;
        for rsi in [
            format!("[{ev}]"),
            format!("{{\"events\":[{ev}]}}"),
            ev.to_string(),
        ] {
            let r = route(&s, "POST", "/api/rsi", rsi.as_bytes());
            assert_eq!(r.status, 200, "{} {}", rsi, body(&r));
            assert_eq!(json(&r)["events"], 1);
        }

        let weekly = br#"{"events":[{"surface":"dispatch","opportunities":10,"compliant":8}],"expected_uploads":5,"received_uploads":4,"previous":[{"surface":"dispatch","opportunities":10,"compliant":3}]}"#;
        let r = route(&s, "POST", "/api/weekly", weekly);
        assert_eq!(r.status, 200, "{}", body(&r));
        let r = route(
            &s,
            "POST",
            "/api/weekly",
            br#"[{"surface":"dispatch","opportunities":10,"compliant":8}]"#,
        );
        assert_eq!(r.status, 200, "{}", body(&r));

        let r = route(
            &s,
            "POST",
            "/api/halflife",
            br#"{"series":[{"t_hours":0,"value":80},{"t_hours":2,"value":60},{"t_hours":4,"value":45}],"threshold":40}"#,
        );
        assert_eq!(r.status, 200, "{}", body(&r));
        assert_eq!(json(&r)["trend"], "decaying");
    }

    #[test]
    fn error_paths_return_400_or_404() {
        let s = demo_state();
        for (m, p, b) in [
            ("POST", "/api/score", &b"not json"[..]),
            ("POST", "/api/score", &b"42"[..]),
            ("POST", "/api/score", &b"{\"items\":[]}"[..]),
            (
                "POST",
                "/api/score",
                &b"{\"items\":[{\"kind\":\"totally_unknown_xyz\",\"text\":\"x\"}]}"[..],
            ),
            ("POST", "/api/health", &b"not json"[..]),
            ("POST", "/api/health", &b"7"[..]),
            ("POST", "/api/health", &b"{\"sessions\":\"nope\"}"[..]),
            ("POST", "/api/health", &b"[{\"session\":\"a\"}]"[..]),
            ("POST", "/api/health", &b"{\"session\":\"a\"}"[..]),
            ("POST", "/api/gates", &b"{"[..]),
            ("POST", "/api/gates", &b"\"str\""[..]),
            ("POST", "/api/gates", &b"{\"turns\":5}"[..]),
            ("POST", "/api/rsi", &b"nope"[..]),
            ("POST", "/api/rsi", &b"3"[..]),
            ("POST", "/api/rsi", &b"[]"[..]),
            ("POST", "/api/rsi", &b"{\"events\":[]}"[..]),
            ("POST", "/api/rsi", &b"{\"events\":3}"[..]),
            ("POST", "/api/rsi", &b"{\"id\":[1]}"[..]),
            ("POST", "/api/weekly", &b"nope"[..]),
            ("POST", "/api/weekly", &b"[{\"surface\":5}]"[..]),
            ("POST", "/api/weekly", &b"{\"events\":\"x\"}"[..]),
            ("POST", "/api/weekly", &b"{}"[..]),
            ("POST", "/api/weekly", &b"[]"[..]),
            ("POST", "/api/halflife", &b"{}"[..]),
            ("POST", "/api/halflife", &b"[]"[..]),
            (
                "POST",
                "/api/halflife",
                &br#"{"series":[{"t_hours":0,"value":1}]}"#[..],
            ),
            ("GET", "/api/score", &b""[..]),
            ("POST", "/api/dashboard", &b""[..]),
            ("GET", "/missing", &b""[..]),
        ] {
            let r = route(&s, m, p, b);
            assert!(
                r.status == 400 || r.status == 404,
                "{m} {p} -> {} {}",
                r.status,
                body(&r)
            );
            assert!(json(&r)["error"].is_string());
        }
    }

    #[test]
    fn workspace_endpoints_report_errors_on_broken_workspace() {
        let td = tempfile_dir();
        // Invalid config: budget endpoint surfaces the error.
        std::fs::write(td.join("dosimeter.toml"), "this is = = not toml").unwrap();
        let cfg = Config::default();
        let s = State {
            root: td.clone(),
            cfg,
        };
        // Config is supplied by the caller, so break the budget input instead:
        // a slot path that is a directory cannot be read as a file.
        let mut cfg2 = Config::default();
        cfg2.slots[0].path = "asdir".into();
        std::fs::create_dir_all(td.join("asdir")).unwrap();
        let s2 = State {
            root: td.clone(),
            cfg: cfg2,
        };
        let _ = &s;
        let r = route(&s2, "GET", "/api/budget", b"");
        assert!(r.status == 200 || r.status == 500, "{}", body(&r));
        std::fs::remove_dir_all(&td).ok();
    }

    #[test]
    fn router_and_server_are_read_only_and_escape_json() {
        let s = demo_state();
        let before = snapshot(&s.root);
        for (m, p, b) in [
            ("GET", "/", &b""[..]),
            ("GET", "/api/dashboard", &b""[..]),
            ("GET", "/api/history", &b""[..]),
            ("GET", "/api/budget", &b""[..]),
            ("GET", "/api/shift-left", &b""[..]),
            ("GET", "/api/usage", &b""[..]),
            (
                "POST",
                "/api/gates",
                &br#"{"turns":[{"id":"t1","claims":[{"text":"<script>alert(1)</script>","kind":"fact"}]}]}"#[..],
            ),
        ] {
            let r = route(&s, m, p, b);
            if p == "/api/gates" {
                // JSON output keeps the text as data; it is never HTML.
                let v = json(&r);
                assert!(v.to_string().contains("<script>alert(1)</script>"));
            }
        }
        assert_eq!(before, snapshot(&s.root));
    }

    // ---------- in-process HTTP server ----------

    struct Running {
        addr: std::net::SocketAddr,
        stop: Arc<AtomicBool>,
        handle: Option<std::thread::JoinHandle<()>>,
    }

    impl Drop for Running {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
        }
    }

    fn start(state: State) -> Running {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let st = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            serve_listener(listener, state, st).unwrap();
        });
        Running {
            addr,
            stop,
            handle: Some(handle),
        }
    }

    fn raw(addr: std::net::SocketAddr, req: &[u8]) -> String {
        let mut c = TcpStream::connect(addr).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        c.write_all(req).unwrap();
        let _ = c.shutdown(Shutdown::Write);
        let mut out = Vec::new();
        let _ = c.read_to_end(&mut out);
        String::from_utf8_lossy(&out).to_string()
    }

    fn req(method: &str, path: &str, body: &str) -> Vec<u8> {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .into_bytes()
    }

    fn status(resp: &str) -> u16 {
        resp.split_whitespace()
            .nth(1)
            .and_then(|c| c.parse().ok())
            .unwrap_or(0)
    }

    #[test]
    fn http_server_handles_requests_errors_limits_and_concurrency() {
        let s = demo_state();
        let root = s.root.clone();
        let before = snapshot(&root);
        let srv = start(s);
        let r = raw(srv.addr, &req("GET", "/", ""));
        assert_eq!(status(&r), 200);
        assert!(r.contains("Content-Security-Policy"));
        assert!(r.contains("</script>"));
        assert_eq!(status(&raw(srv.addr, &req("GET", "/api/meta", ""))), 200);
        assert_eq!(
            status(&raw(
                srv.addr,
                &req("POST", "/api/gates", "{\"turns\":[{\"id\":\"t\"}]}")
            )),
            200
        );
        assert_eq!(status(&raw(srv.addr, &req("GET", "/nope", ""))), 404);
        assert_eq!(status(&raw(srv.addr, b"\r\n\r\n")), 400);
        // A request line without a path addresses "/", but a request without
        // a Host header is refused.
        assert_eq!(status(&raw(srv.addr, b"GET\r\n\r\n")), 403);
        assert_eq!(
            status(&raw(srv.addr, b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")),
            200
        );

        // Oversized declared body -> 413.
        let big = format!(
            "POST /api/score HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n",
            MAX_BODY + 1
        );
        let mut c = TcpStream::connect(srv.addr).unwrap();
        c.write_all(big.as_bytes()).unwrap();
        c.write_all(&vec![b'x'; 1024]).unwrap();
        let _ = c.shutdown(Shutdown::Write);
        let mut out = String::new();
        let _ = c.read_to_string(&mut out);
        assert_eq!(status(&out), 413, "{out}");

        // Truncated body -> 400.
        let mut c = TcpStream::connect(srv.addr).unwrap();
        c.write_all(b"POST /api/score HTTP/1.1\r\nHost: localhost\r\nContent-Length: 50\r\n\r\n{}")
            .unwrap();
        let _ = c.shutdown(Shutdown::Write);
        let mut out = String::new();
        let _ = c.read_to_string(&mut out);
        assert_eq!(status(&out), 400, "{out}");

        // Oversized headers -> 431.
        let hdr = format!(
            "GET / HTTP/1.1\r\nX-Pad: {}\r\n\r\n",
            "a".repeat(MAX_HEADER_BYTES + 10)
        );
        assert_eq!(status(&raw(srv.addr, hdr.as_bytes())), 431);

        // Concurrent clients.
        let hs: Vec<_> = (0..24)
            .map(|i| {
                let addr = srv.addr;
                std::thread::spawn(move || {
                    let path = if i % 2 == 0 {
                        "/api/budget"
                    } else {
                        "/api/history"
                    };
                    status(&raw(addr, &req("GET", path, "")))
                })
            })
            .collect();
        for h in hs {
            assert_eq!(h.join().unwrap(), 200);
        }
        assert_eq!(before, snapshot(&root), "server must not write workspace");
    }

    #[test]
    fn serve_listener_refuses_non_loopback_and_serve_validates_bind() {
        let s = demo_state();
        if let Ok(l) = TcpListener::bind("0.0.0.0:0") {
            let e = serve_listener(l, s.clone(), Arc::new(AtomicBool::new(true))).unwrap_err();
            assert!(e.contains("loopback"));
        }
        let root = s.root.clone();
        assert!(serve(&root, &s.cfg, "not-an-ip", 0).is_err());
        assert!(
            serve(&root, &s.cfg, "0.0.0.0", 0)
                .unwrap_err()
                .contains("loopback")
        );
        // Busy port.
        let taken = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = taken.local_addr().unwrap().port();
        assert!(serve(&root, &s.cfg, "127.0.0.1", port).is_err());
    }
}
