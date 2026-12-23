//! Regression tests for Host-header validation (DNS rebinding) and
//! cross-site POST rejection in the workbench server.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agent_dosimeter::config::Config;
use agent_dosimeter::workbench::{State, serve_listener};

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

fn demo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("evidence/demo-outputs")
}

fn start() -> Running {
    let root = demo_root();
    let cfg = Config::load(&root, None).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let st = Arc::clone(&stop);
    let handle = std::thread::spawn(move || {
        serve_listener(listener, State { root, cfg }, st).unwrap();
    });
    Running {
        addr,
        stop,
        handle: Some(handle),
    }
}

fn raw(addr: std::net::SocketAddr, req: &str) -> String {
    let mut c = TcpStream::connect(addr).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    c.write_all(req.as_bytes()).unwrap();
    let _ = c.shutdown(Shutdown::Write);
    let mut out = Vec::new();
    let _ = c.read_to_end(&mut out);
    String::from_utf8_lossy(&out).to_string()
}

fn status(resp: &str) -> u16 {
    resp.split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0)
}

fn get(headers: &str) -> String {
    format!("GET /api/meta HTTP/1.1\r\n{headers}\r\n")
}

#[test]
fn allowed_hosts_are_accepted() {
    let srv = start();
    for h in [
        "127.0.0.1",
        "127.0.0.1:8765",
        "localhost",
        "localhost:1",
        "LOCALHOST:80",
        "LocalHost",
        "[::1]",
        "[::1]:8765",
        "[::1]:65535",
    ] {
        let r = raw(srv.addr, &get(&format!("Host: {h}\r\n")));
        assert_eq!(status(&r), 200, "Host {h:?}: {r}");
        let r = raw(srv.addr, &format!("GET / HTTP/1.1\r\nhost: {h}\r\n\r\n"));
        assert_eq!(status(&r), 200, "page Host {h:?}");
    }
}

#[test]
fn foreign_missing_or_duplicate_hosts_are_rejected_with_403() {
    let srv = start();
    for headers in [
        "",
        "Host: evil.example\r\n",
        "Host: evil.example:8765\r\n",
        "Host: 127.0.0.1.evil.example\r\n",
        "Host: localhost.evil.example\r\n",
        "Host: 0.0.0.0\r\n",
        "Host: 127.0.0.2\r\n",
        "Host: ::1\r\n",
        "Host: [::1\r\n",
        "Host: [::1]x\r\n",
        "Host: localhost:\r\n",
        "Host: localhost:abc\r\n",
        "Host: localhost:123456\r\n",
        "Host: localhost:80:80\r\n",
        "Host:\r\n",
        "Host: localhost\r\nHost: localhost\r\n",
        "Host: localhost\r\nHost: evil.example\r\n",
        "Host: localhost, evil.example\r\n",
    ] {
        let r = raw(srv.addr, &get(headers));
        assert_eq!(status(&r), 403, "headers {headers:?}: {r}");
        let post = format!("POST /api/gates HTTP/1.1\r\n{headers}Content-Length: 2\r\n\r\n{{}}");
        let r = raw(srv.addr, &post);
        assert_eq!(status(&r), 403, "POST headers {headers:?}: {r}");
    }
}

type Entry = (PathBuf, u64, std::time::SystemTime);

fn listing(root: &std::path::Path) -> Vec<Entry> {
    fn rec(dir: &std::path::Path, out: &mut Vec<Entry>) {
        for e in std::fs::read_dir(dir).unwrap().filter_map(|e| e.ok()) {
            let p = e.path();
            let m = std::fs::symlink_metadata(&p).unwrap();
            out.push((p.clone(), m.len(), m.modified().unwrap()));
            if m.is_dir() {
                rec(&p, out);
            }
        }
    }
    let mut out = Vec::new();
    rec(root, &mut out);
    out.sort();
    out
}

#[test]
fn cross_site_posts_are_rejected_and_nothing_is_written() {
    let srv = start();
    let root = demo_root();
    let before = listing(&root);
    let body = "{}";
    for extra in [
        "Origin: https://evil.example\r\n",
        "Origin: http://evil.example\r\n",
        "Origin: null\r\n",
        "Origin: http://localhost:9999\r\n",
        "Sec-Fetch-Site: cross-site\r\n",
        "Sec-Fetch-Site: same-site\r\n",
    ] {
        let req = format!(
            "POST /api/gates HTTP/1.1\r\nHost: localhost\r\n{extra}Content-Type: text/plain\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let r = raw(srv.addr, &req);
        assert_eq!(status(&r), 403, "{extra:?}: {r}");
    }
    for extra in [
        "",
        "Origin: http://localhost\r\n",
        "Sec-Fetch-Site: same-origin\r\n",
        "Sec-Fetch-Site: none\r\n",
    ] {
        let req = format!(
            "POST /api/gates HTTP/1.1\r\nHost: localhost\r\n{extra}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let r = raw(srv.addr, &req);
        assert_eq!(status(&r), 200, "{extra:?}: {r}");
    }
    let r = raw(
        srv.addr,
        "GET /api/meta HTTP/1.1\r\nHost: localhost\r\nOrigin: http://localhost\r\n\r\n",
    );
    assert_eq!(status(&r), 200);
    assert!(
        !r.to_ascii_lowercase()
            .contains("access-control-allow-origin")
    );
    assert_eq!(before, listing(&root), "workbench must not write");
}
