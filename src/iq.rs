//! One-click session IQ / sharpness readout.
//!
//! Accepts a native composition snapshot, native defensive-health aggregates,
//! JSON / JSONL message transcripts from common agent runtimes, or a plain
//! Markdown / text transcript, derives composition items and health
//! aggregates, and feeds them into the existing composition score and
//! defensive-health engines. Everything is local and read-only.

use serde::Serialize;
use serde_json::Value;

use crate::health::{HealthInput, HealthReport, HealthVerdict, defensive_health};
use crate::score::{Band, ContextItem, ContextSnapshot, ScoreReport, composition_score};
use crate::util::round_to;

pub const DEFAULT_WINDOW_CHARS: usize = 200_000;
const SHORT_ACK_CHARS: usize = 150;

pub const DEMO_CLEAN: &str = include_str!("../evidence/demo-outputs/inputs/context-clean.json");
pub const DEMO_DEGRADED: &str = include_str!("../evidence/demo-outputs/inputs/context-noisy.json");

#[derive(Debug, Clone)]
struct Parsed {
    format: &'static str,
    snapshot: Option<ContextSnapshot>,
    health: Option<HealthInput>,
    turns: usize,
    tool_calls: usize,
    notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Deduction {
    pub dimension: String,
    pub points_lost: f64,
    pub max_points: f64,
    pub value: f64,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct IqMetrics {
    pub window_limit_chars: usize,
    pub window_chars: usize,
    pub live_chars: usize,
    pub window_occupancy: f64,
    pub signal_share: f64,
    pub process_noise_share: f64,
    pub tool_share: f64,
    pub short_ack_rate: f64,
    pub duplicate_share: f64,
    pub compactions: u64,
    pub turns: usize,
    pub items: usize,
    pub tool_calls: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct IqReport {
    pub source: String,
    pub session: Option<String>,
    pub input_format: &'static str,
    pub score_basis: &'static str,
    pub iq_percent: f64,
    pub score: f64,
    pub band: &'static str,
    pub verdict: String,
    pub composition_band: Option<Band>,
    pub health: Option<HealthReport>,
    pub deductions: Vec<Deduction>,
    pub suggestions: Vec<String>,
    pub metrics: IqMetrics,
    pub notes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub demo: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub composition: Option<ScoreReport>,
}

fn band_name(b: Band) -> &'static str {
    match b {
        Band::Clean => "healthy",
        Band::Usable => "watch",
        Band::Dirty => "degraded",
        Band::DefensiveRisk => "defensive_risk",
        Band::Dumb => "critical",
    }
}

fn band_rank(b: &str) -> u8 {
    match b {
        "healthy" => 0,
        "watch" => 1,
        "degraded" => 2,
        "defensive_risk" => 3,
        _ => 4,
    }
}

pub fn band_label(b: &str) -> &'static str {
    match b {
        "healthy" => "Healthy",
        "watch" => "Watch",
        "degraded" => "Degraded",
        "defensive_risk" => "Defensive Risk",
        _ => "Critical",
    }
}

/// True when the band counts as healthy for the strict exit code.
pub fn is_healthy(band: &str) -> bool {
    band == "healthy"
}

fn chars(s: &str) -> usize {
    s.chars().count()
}

fn is_compaction_marker(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    [
        "compact_boundary",
        "conversation compacted",
        "context compacted",
        "[compaction]",
        "[compacted]",
        "continued from a previous conversation",
        "session compacted",
    ]
    .iter()
    .any(|m| l.contains(m))
}

fn is_handoff_text(s: &str) -> bool {
    let l = s.trim_start().to_ascii_lowercase();
    l.starts_with("[handoff")
        || l.starts_with("[交接")
        || l.starts_with("handoff:")
        || l.starts_with("[worker")
        || l.starts_with("[subagent")
}

fn role_kind(role: &str) -> Option<&'static str> {
    match role.trim().to_ascii_lowercase().as_str() {
        "user" | "human" => Some("user"),
        "assistant" | "model" | "ai" => Some("assistant"),
        "tool" | "function" | "tool_result" => Some("tool"),
        "system" | "developer" => Some("developer"),
        "handoff" | "worker" | "subagent" => Some("handoff"),
        "injection" | "context_update" => Some("injection"),
        _ => None,
    }
}

/// Flatten message content (string, block arrays, nested objects) to text.
fn flatten_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .map(flatten_text)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Object(o) => {
            for k in ["text", "content", "output", "message", "summary"] {
                if let Some(x) = o.get(k) {
                    let t = flatten_text(x);
                    if !t.is_empty() {
                        return t;
                    }
                }
            }
            String::new()
        }
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[derive(Default)]
struct Acc {
    items: Vec<ContextItem>,
    compactions: u64,
    summary_chars: usize,
    turns: usize,
    tool_calls: usize,
    session: Option<String>,
}

impl Acc {
    fn push(&mut self, kind: &str, text: String) {
        if kind == "user" || kind == "assistant" {
            self.turns += 1;
        }
        self.items.push(ContextItem {
            kind: kind.into(),
            text,
            chars: None,
        });
    }
}

fn block_type(b: &Value) -> &str {
    b.get("type").and_then(Value::as_str).unwrap_or("")
}

fn push_role_text(kind: &str, text: String, acc: &mut Acc) {
    if is_compaction_marker(&text) && chars(&text) < 200 {
        acc.compactions += 1;
        return;
    }
    let kind = if kind == "user" && is_handoff_text(&text) {
        "handoff"
    } else {
        kind
    };
    acc.push(kind, text);
}

/// Handle one chat message object with a role.
fn handle_message(role: &str, msg: &Value, acc: &mut Acc) {
    let Some(kind) = role_kind(role) else {
        return;
    };
    let content = msg.get("content").unwrap_or(&Value::Null);
    if let Some(calls) = msg.get("tool_calls").and_then(Value::as_array) {
        for c in calls {
            acc.tool_calls += 1;
            let args = c
                .get("function")
                .and_then(|f| f.get("arguments"))
                .map(flatten_text)
                .unwrap_or_default();
            acc.push("tool", args);
        }
    }
    if let Value::Array(blocks) = content {
        let mut text_parts = Vec::new();
        let mut tool_parts = Vec::new();
        let mut saw_text_block = false;
        for b in blocks {
            match block_type(b) {
                "tool_result" | "function_call_output" => {
                    tool_parts.push(flatten_text(b));
                }
                "tool_use" | "function_call" | "server_tool_use" => {
                    acc.tool_calls += 1;
                    saw_text_block = true;
                    tool_parts.push(b.get("input").map(|v| v.to_string()).unwrap_or_default());
                }
                "tool" | "tool-invocation" | "tool_invocation" => {
                    // OpenCode-style tool part: state.output holds the receipt.
                    acc.tool_calls += 1;
                    let out = b
                        .get("state")
                        .and_then(|s| s.get("output"))
                        .map(flatten_text)
                        .unwrap_or_default();
                    tool_parts.push(out);
                }
                "compaction" => {
                    acc.compactions += 1;
                    acc.summary_chars += chars(&flatten_text(b));
                }
                _ => {
                    saw_text_block = true;
                    let t = flatten_text(b);
                    if !t.is_empty() {
                        text_parts.push(t);
                    }
                }
            }
        }
        for t in tool_parts {
            acc.push("tool", t);
        }
        let text = text_parts.join("\n");
        if !text.is_empty() || (saw_text_block && blocks.is_empty()) {
            push_role_text(kind, text, acc);
        }
        return;
    }
    let text = flatten_text(content);
    if kind == "tool" {
        acc.push("tool", text);
    } else {
        push_role_text(kind, text, acc);
    }
}

fn handle_payload(p: &Value, acc: &mut Acc) {
    let typ = p.get("type").and_then(Value::as_str).unwrap_or("");
    match typ {
        "message" => {
            let role = p.get("role").and_then(Value::as_str).unwrap_or("");
            handle_message(role, p, acc);
        }
        "function_call" | "custom_tool_call" | "local_shell_call" => {
            acc.tool_calls += 1;
            let a = p
                .get("arguments")
                .or_else(|| p.get("input"))
                .map(flatten_text)
                .unwrap_or_default();
            acc.push("tool", a);
        }
        "function_call_output" | "custom_tool_call_output" => {
            acc.push(
                "tool",
                p.get("output").map(flatten_text).unwrap_or_default(),
            );
        }
        "user_message" => {
            push_role_text(
                "user",
                p.get("message").map(flatten_text).unwrap_or_default(),
                acc,
            );
        }
        "agent_message" => {
            push_role_text(
                "assistant",
                p.get("message").map(flatten_text).unwrap_or_default(),
                acc,
            );
        }
        _ => {}
    }
}

/// Handle one transcript record (JSONL line or array element).
fn handle_record(rec: &Value, acc: &mut Acc) {
    let Some(o) = rec.as_object() else {
        return;
    };
    let typ = o.get("type").and_then(Value::as_str).unwrap_or("");
    let subtype = o.get("subtype").and_then(Value::as_str).unwrap_or("");
    if typ.contains("compact") || subtype.contains("compact") {
        acc.compactions += 1;
        if let Some(p) = o.get("payload") {
            acc.summary_chars += chars(&flatten_text(p));
        }
        return;
    }
    if typ == "summary" {
        acc.summary_chars += chars(&o.get("summary").map(flatten_text).unwrap_or_default());
        acc.compactions += 1;
        return;
    }
    if let Some(p) = o.get("payload") {
        if typ == "response_item" || typ == "event_msg" {
            handle_payload(p, acc);
            return;
        }
        if typ == "session_meta" || typ == "turn_context" {
            return;
        }
    }
    if let Some(m) = o.get("message") {
        if m.is_object() {
            let role = m
                .get("role")
                .and_then(Value::as_str)
                .or_else(|| o.get("role").and_then(Value::as_str))
                .unwrap_or(typ);
            if m.get("content").is_some() {
                handle_message(role, m, acc);
                return;
            }
        }
    }
    if let Some(role) = o.get("role").and_then(Value::as_str) {
        handle_message(role, rec, acc);
        return;
    }
    // OpenCode-style export: {"info": {"role": ...}, "parts": [...]}
    if let Some(info) = o.get("info") {
        if let Some(role) = info.get("role").and_then(Value::as_str) {
            let mut m = info.clone();
            if let Some(parts) = o.get("parts") {
                m["content"] = parts.clone();
            }
            handle_message(role, &m, acc);
            return;
        }
    }
    if let Some(parts) = o.get("parts") {
        if let Some(kind) = role_kind(typ) {
            handle_message(kind, &serde_json::json!({"content": parts}), acc);
            return;
        }
    }
    if let Some(kind) = role_kind(typ) {
        if o.get("content").is_some() || o.get("text").is_some() {
            let mut m = rec.clone();
            if m.get("content").is_none() {
                m["content"] = o.get("text").cloned().unwrap_or(Value::Null);
            }
            handle_message(kind, &m, acc);
        }
    }
}

fn transcript_from_records(records: &[Value]) -> Acc {
    let mut acc = Acc::default();
    for r in records {
        handle_record(r, &mut acc);
    }
    acc
}

// ------------------------------------------------------------------ markdown

fn header_kind(line: &str) -> Option<&'static str> {
    let mut l = line.trim();
    if l.starts_with('>') {
        l = l.trim_start_matches('>').trim();
    }
    let hashed = l.starts_with('#');
    l = l.trim_start_matches('#').trim();
    let bold = l.starts_with("**") || l.starts_with("__");
    l = l.trim_start_matches(['*', '_']).trim();
    let lower = l.to_lowercase();
    for (word, kind) in [
        ("user", "user"),
        ("human", "user"),
        ("assistant", "assistant"),
        ("agent", "assistant"),
        ("system", "developer"),
        ("developer", "developer"),
        ("tool result", "tool"),
        ("tool output", "tool"),
        ("tool", "tool"),
        ("handoff", "handoff"),
        ("用户", "user"),
        ("助手", "assistant"),
    ] {
        let Some(rest) = lower.strip_prefix(word) else {
            continue;
        };
        let rest = rest.trim_start_matches(['*', '_', ' ']);
        let colon = rest.starts_with(':') || rest.starts_with('：');
        if !(rest.is_empty() || colon) {
            continue;
        }
        // A bare word is a header only when marked up as a heading or bold.
        if (hashed || bold || colon) && chars(l) <= 60 {
            return Some(kind);
        }
    }
    None
}

fn parse_markdown(text: &str) -> Acc {
    let mut acc = Acc::default();
    let mut current: Option<&'static str> = None;
    let mut buf: Vec<String> = Vec::new();
    let mut in_fence = false;
    let mut fence_buf: Vec<String> = Vec::new();

    let flush = |current: Option<&'static str>, buf: &mut Vec<String>, acc: &mut Acc| {
        let body = buf.join("\n").trim().to_string();
        buf.clear();
        if body.is_empty() {
            return;
        }
        match current {
            Some("tool") => acc.push("tool", body),
            Some(k) => push_role_text(k, body, acc),
            None => acc.push("other", body),
        }
    };

    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with("`") || t.starts_with("~~~") {
            if in_fence {
                in_fence = false;
                acc.push("tool", fence_buf.join("\n"));
                fence_buf.clear();
            } else {
                flush(current, &mut buf, &mut acc);
                in_fence = true;
            }
            continue;
        }
        if in_fence {
            fence_buf.push(line.to_string());
            continue;
        }
        if is_compaction_marker(line) {
            acc.compactions += 1;
            continue;
        }
        if let Some(k) = header_kind(line) {
            flush(current, &mut buf, &mut acc);
            current = Some(k);
            if let Some(idx) = line.find([':', '：']) {
                let rest = line[idx + 1..].trim().trim_matches('*').trim();
                if !rest.is_empty() {
                    buf.push(rest.to_string());
                }
            }
            continue;
        }
        buf.push(line.to_string());
    }
    if in_fence {
        acc.push("tool", fence_buf.join("\n"));
    }
    flush(current, &mut buf, &mut acc);
    acc
}

// ------------------------------------------------------------------ detection

fn looks_like_json(t: &str) -> bool {
    let s = t.trim_start_matches('\u{feff}').trim_start();
    s.starts_with('{') || s.starts_with('[')
}

fn snapshot_from_acc(acc: Acc) -> ContextSnapshot {
    ContextSnapshot {
        session: acc.session,
        summary_chars: acc.summary_chars,
        compactions: acc.compactions,
        items: acc.items,
    }
}

fn health_from_snapshot(s: &ContextSnapshot) -> HealthInput {
    let mut reply_lens = Vec::new();
    let mut handoffs = 0usize;
    let mut users = 0usize;
    let mut tools = 0usize;
    for it in &s.items {
        let n = it.chars.unwrap_or_else(|| chars(&it.text));
        match it.kind.trim().to_ascii_lowercase().as_str() {
            "assistant" | "model" | "ai" => reply_lens.push(n),
            "handoff" | "worker" | "subagent" => handoffs += 1,
            "user" | "human" => users += 1,
            "tool" | "tool_result" | "tool_receipt" | "function" => tools += 1,
            _ => {}
        }
    }
    let n = reply_lens.len();
    let mean = if n == 0 {
        0.0
    } else {
        reply_lens.iter().sum::<usize>() as f64 / n as f64
    };
    let short = if n == 0 {
        0.0
    } else {
        reply_lens.iter().filter(|&&l| l < SHORT_ACK_CHARS).count() as f64 / n as f64
    };
    HealthInput {
        session: s.session.clone().unwrap_or_default(),
        mean_reply_len: round_to(mean, 1),
        short_reply_share: round_to(short, 4),
        handoff_user_ratio: round_to(handoffs as f64 / users.max(1) as f64, 2),
        tools_per_turn: round_to(tools as f64 / users.max(1) as f64, 2),
        mean_latency_s: None,
        fast_reply_share: None,
    }
}

fn is_health_obj(x: &Value) -> bool {
    x.get("mean_reply_len").is_some() && x.get("tools_per_turn").is_some()
}

fn health_inputs(v: &Value) -> Option<Result<Vec<HealthInput>, String>> {
    let target = if let Some(arr) = v.get("sessions").and_then(Value::as_array) {
        if !arr.is_empty() && arr.iter().all(is_health_obj) {
            Value::Array(arr.clone())
        } else {
            return None;
        }
    } else if let Some(arr) = v.as_array() {
        if !arr.is_empty() && arr.iter().all(is_health_obj) {
            v.clone()
        } else {
            return None;
        }
    } else if is_health_obj(v) {
        Value::Array(vec![v.clone()])
    } else {
        return None;
    };
    Some(serde_json::from_value(target).map_err(|e| format!("invalid health aggregates JSON: {e}")))
}

fn verdict_rank(v: HealthVerdict) -> u8 {
    match v {
        HealthVerdict::Healthy => 0,
        HealthVerdict::Watch => 1,
        HealthVerdict::DefensiveRisk => 2,
    }
}

fn parse_json_value(v: Value, jsonl: bool) -> Result<Parsed, String> {
    if let Some(items) = v.get("items") {
        if !items.is_array() {
            return Err("native snapshot: `items` must be an array".into());
        }
        let snap: ContextSnapshot =
            serde_json::from_value(v).map_err(|e| format!("invalid native snapshot JSON: {e}"))?;
        if snap.items.is_empty() {
            return Err("native snapshot has no items (empty session)".into());
        }
        let turns = snap
            .items
            .iter()
            .filter(|i| matches!(i.kind.as_str(), "user" | "assistant"))
            .count();
        return Ok(Parsed {
            format: "native_snapshot",
            snapshot: Some(snap),
            health: None,
            turns,
            tool_calls: 0,
            notes: Vec::new(),
        });
    }
    if let Some(hs) = health_inputs(&v) {
        let hs = hs?;
        // Report the worst session when several are present: highest verdict
        // rank first, then the lowest health index.
        let key = |h: &HealthInput| {
            (
                verdict_rank(defensive_health(h).verdict),
                -health_index(h).0,
            )
        };
        let mut worst = hs[0].clone();
        for h in &hs[1..] {
            let (r, i) = key(h);
            let (wr, wi) = key(&worst);
            if r > wr || (r == wr && i > wi) {
                worst = h.clone();
            }
        }
        let mut notes = Vec::new();
        if hs.len() > 1 {
            notes.push(format!(
                "{} sessions in health input; reporting the worst one ({})",
                hs.len(),
                worst.session
            ));
        }
        notes.push(
            "health aggregates carry no composition items; the IQ score is an index over the four health aggregates"
                .into(),
        );
        return Ok(Parsed {
            format: "native_health",
            snapshot: None,
            health: Some(worst),
            turns: 0,
            tool_calls: 0,
            notes,
        });
    }
    let records: Vec<Value> = if let Some(a) = v.as_array() {
        a.clone()
    } else if let Some(a) = [
        "messages",
        "transcript",
        "history",
        "conversation",
        "events",
    ]
    .iter()
    .find_map(|k| v.get(*k).and_then(Value::as_array))
    {
        a.clone()
    } else if v.get("role").is_some() || v.get("message").is_some() || v.get("payload").is_some() {
        vec![v.clone()]
    } else {
        return Err(
            "unrecognised JSON: expected a composition snapshot (`items`), health aggregates (`mean_reply_len`), or a message transcript (`messages` or an array of messages)"
                .into(),
        );
    };
    let mut acc = transcript_from_records(&records);
    if let Some(s) = v.get("session").and_then(Value::as_str) {
        acc.session = Some(s.to_string());
    }
    if acc.items.is_empty() {
        return Err(
            "transcript contains no user, assistant or tool messages (empty session)".into(),
        );
    }
    let turns = acc.turns;
    let tool_calls = acc.tool_calls;
    Ok(Parsed {
        format: if jsonl {
            "jsonl_transcript"
        } else {
            "json_transcript"
        },
        snapshot: Some(snapshot_from_acc(acc)),
        health: None,
        turns,
        tool_calls,
        notes: Vec::new(),
    })
}

fn parse_input(text: &str) -> Result<Parsed, String> {
    let body = text.trim_start_matches('\u{feff}');
    if body.trim().is_empty() {
        return Err("input is empty".into());
    }
    if looks_like_json(body) {
        match serde_json::from_str::<Value>(body) {
            Ok(v) => return parse_json_value(v, false),
            Err(whole_err) => {
                let mut records = Vec::new();
                let mut jsonl_err = None;
                for (i, line) in body.lines().enumerate() {
                    if line.trim().is_empty() {
                        continue;
                    }
                    match serde_json::from_str::<Value>(line) {
                        Ok(v) => records.push(v),
                        Err(e) => {
                            jsonl_err = Some(format!("line {}: {e}", i + 1));
                            break;
                        }
                    }
                }
                let nonempty = body.lines().filter(|l| !l.trim().is_empty()).count();
                if let Some(e) = jsonl_err {
                    if nonempty <= 1 || body.trim_start().starts_with('[') {
                        return Err(format!("malformed JSON: {whole_err}"));
                    }
                    return Err(format!("malformed JSONL at {e}"));
                }
                if records.is_empty() {
                    return Err(format!("malformed JSON: {whole_err}"));
                }
                return parse_json_value(Value::Array(records), true);
            }
        }
    }
    let acc = parse_markdown(body);
    if acc.items.is_empty() {
        return Err("input is empty".into());
    }
    let turns = acc.turns;
    Ok(Parsed {
        format: "text_transcript",
        snapshot: Some(snapshot_from_acc(acc)),
        health: None,
        turns,
        tool_calls: 0,
        notes: Vec::new(),
    })
}

// ------------------------------------------------------------------ scoring

fn pct01(v: f64) -> f64 {
    if v > 1.0 { v / 100.0 } else { v }
}

/// Index for health-only inputs: four aggregates mapped onto 100 points with
/// the same interpolation helpers as the composition score.
fn health_index(h: &HealthInput) -> (f64, Vec<Deduction>) {
    use crate::score::{interp_higher_better, interp_lower_better};
    let short = pct01(h.short_reply_share);
    let dims = [
        (
            "mean_reply_len",
            h.mean_reply_len,
            35.0,
            interp_higher_better(h.mean_reply_len, 400.0, 100.0, 35.0),
            format!("mean reply length {:.0} chars", h.mean_reply_len),
        ),
        (
            "short_reply_share",
            short,
            25.0,
            interp_lower_better(short, 0.15, 0.80, 25.0),
            format!("short reply share {:.1}%", short * 100.0),
        ),
        (
            "handoff_user_ratio",
            h.handoff_user_ratio,
            15.0,
            interp_lower_better(h.handoff_user_ratio, 5.0, 50.0, 15.0),
            format!("handoff/user ratio {:.1}", h.handoff_user_ratio),
        ),
        (
            "tools_per_turn",
            h.tools_per_turn,
            25.0,
            interp_higher_better(h.tools_per_turn, 1.0, 0.0, 25.0),
            format!("tool calls per turn {:.2}", h.tools_per_turn),
        ),
    ];
    let total: f64 = dims.iter().map(|d| d.3).sum();
    let mut deds: Vec<Deduction> = dims
        .iter()
        .filter(|d| d.2 - d.3 > 0.05)
        .map(|d| Deduction {
            dimension: d.0.to_string(),
            points_lost: round_to(d.2 - d.3, 2),
            max_points: d.2,
            value: round_to(d.1, 4),
            reason: d.4.clone(),
        })
        .collect();
    deds.sort_by(|a, b| b.points_lost.total_cmp(&a.points_lost));
    (round_to(total, 1), deds)
}

fn dim_reason(name: &str, value: f64) -> String {
    match name {
        "occupancy" => format!("{value:.0} live chars in the window"),
        "signal_share" => format!(
            "user/substantive signal is {:.1}% of the window",
            value * 100.0
        ),
        "process_noise" => format!(
            "handoff/injection/system process noise is {:.1}% of the window",
            value * 100.0
        ),
        "tool_share" => format!("tool output is {:.1}% of the window", value * 100.0),
        "short_ack_rate" => format!("{:.1}% of assistant replies are short acks", value * 100.0),
        "exact_duplicate_share" => {
            format!("{:.1}% of the window is exact duplicates", value * 100.0)
        }
        "compactions" => format!("{value:.0} compactions"),
        other => other.to_string(),
    }
}

fn suggestion_for(dim: &str) -> &'static str {
    match dim {
        "occupancy" => {
            "Start a fresh session with a short handoff note: the live window is large enough to crowd out instructions."
        }
        "signal_share" => {
            "Restate the user's goal and acceptance criteria near the end of the context, and cut orchestration chatter that is not about the task."
        }
        "process_noise" => {
            "Reduce handoff/status chatter and sink oversized injection files with `agent-dosimeter inject --fix` (plan first with `inject --check`)."
        }
        "tool_share" => {
            "Trim tool receipts: keep only the relevant lines of large outputs, or summarise them before they re-enter the context."
        }
        "short_ack_rate" => {
            "Break acknowledgement loops: ask for a substantive answer with evidence instead of repeated short acks."
        }
        "exact_duplicate_share" => {
            "Remove repeated blocks (duplicated receipts, repeated status lines) before continuing the session."
        }
        "compactions" => {
            "Repeated compaction loses detail: start a fresh session with an explicit handoff instead of compacting again."
        }
        "mean_reply_len" => {
            "Replies are short: ask for reasoning and evidence, and check whether the session is stuck in defensive mode."
        }
        "short_reply_share" => {
            "Many replies are short: re-anchor the session on the task with a concrete request."
        }
        "handoff_user_ratio" => {
            "Handoff traffic dwarfs user turns: batch worker updates and surface only decisions to the main session."
        }
        "tools_per_turn" => {
            "Few tool calls per turn: verify the agent is actually inspecting files and running checks."
        }
        _ => "Review the session transcript for this driver.",
    }
}

fn deductions_from(report: &ScoreReport) -> Vec<Deduction> {
    let mut d: Vec<Deduction> = report
        .dimensions
        .iter()
        .filter(|x| x.max_points - x.points > 0.05)
        .map(|x| Deduction {
            dimension: x.name.to_string(),
            points_lost: round_to(x.max_points - x.points, 2),
            max_points: x.max_points,
            value: round_to(x.value, 4),
            reason: dim_reason(x.name, x.value),
        })
        .collect();
    d.sort_by(|a, b| b.points_lost.total_cmp(&a.points_lost));
    d
}

fn suggestions_from(
    deds: &[Deduction],
    health: Option<&HealthReport>,
    band_is_bad: bool,
) -> Vec<String> {
    let mut out: Vec<String> = deds
        .iter()
        .take(4)
        .map(|d| suggestion_for(&d.dimension).to_string())
        .collect();
    if let Some(h) = health {
        if h.verdict == HealthVerdict::DefensiveRisk && band_is_bad {
            out.push("Defensive-health check flags defensive risk: open a fresh session with a handoff summary rather than pushing the current one further.".into());
        }
    }
    if out.is_empty() {
        out.push("No significant deductions: keep the session as is and re-check after large tool outputs or compactions.".into());
    }
    out
}

/// Analyse input text and produce the IQ report.
pub fn analyze(text: &str, source: &str, window_limit: usize) -> Result<IqReport, String> {
    if window_limit == 0 {
        return Err("--window-chars must be greater than 0".into());
    }
    let p = parse_input(text)?;
    let mut notes = p.notes.clone();
    let (score, comp_band, deductions, health, metrics, composition, basis, session) =
        if let Some(snap) = &p.snapshot {
            let report = composition_score(snap)?;
            let hrep = defensive_health(&health_from_snapshot(snap));
            let share = |k: &str| report.shares.get(k).copied().unwrap_or(0.0);
            let dim = |k: &str| {
                report
                    .dimensions
                    .iter()
                    .find(|d| d.name == k)
                    .map(|d| d.value)
                    .unwrap_or(0.0)
            };
            let metrics = IqMetrics {
                window_limit_chars: window_limit,
                window_chars: report.window_chars,
                live_chars: report.live_chars,
                window_occupancy: round_to(report.live_chars as f64 / window_limit as f64, 4),
                signal_share: share("signal"),
                process_noise_share: share("process_noise"),
                tool_share: share("tool"),
                short_ack_rate: share("short_ack"),
                duplicate_share: share("exact_duplicate"),
                compactions: dim("compactions") as u64,
                turns: p.turns,
                items: snap.items.len(),
                tool_calls: p.tool_calls,
            };
            let deds = deductions_from(&report);
            (
                report.score,
                Some(report.band),
                deds,
                Some(hrep),
                metrics,
                Some(report.clone()),
                "composition_score",
                report.session.clone(),
            )
        } else {
            let h = p.health.clone().expect("health input");
            let hrep = defensive_health(&h);
            let (idx, deds) = health_index(&h);
            let metrics = IqMetrics {
                window_limit_chars: window_limit,
                window_chars: 0,
                live_chars: 0,
                window_occupancy: 0.0,
                signal_share: 0.0,
                process_noise_share: 0.0,
                tool_share: 0.0,
                short_ack_rate: round_to(pct01(h.short_reply_share), 4),
                duplicate_share: 0.0,
                compactions: 0,
                turns: 0,
                items: 0,
                tool_calls: 0,
            };
            (
                idx,
                None,
                deds,
                Some(hrep),
                metrics,
                None,
                "health_index",
                Some(h.session.clone()),
            )
        };

    let mut band = match comp_band {
        Some(b) => band_name(b),
        None => band_name(crate::score::band(score)),
    };
    if let Some(h) = &health {
        let hb = match h.verdict {
            HealthVerdict::Healthy => "healthy",
            HealthVerdict::Watch => "watch",
            HealthVerdict::DefensiveRisk => "defensive_risk",
        };
        if basis == "health_index" {
            if band_rank(hb) > band_rank(band) {
                band = hb;
            }
        } else if h.verdict != HealthVerdict::Healthy {
            notes.push(format!(
                "derived defensive-health verdict is {}; the band follows the composition score",
                match h.verdict {
                    HealthVerdict::Watch => "watch",
                    _ => "defensive_risk",
                }
            ));
        }
    }
    let hv = |v: HealthVerdict| match v {
        HealthVerdict::DefensiveRisk => "defensive_risk",
        HealthVerdict::Watch => "watch",
        HealthVerdict::Healthy => "healthy",
    };
    let verdict = format!(
        "{}{}",
        band_label(band),
        match health.as_ref().map(|h| h.verdict) {
            Some(v) if basis == "health_index" => format!(" (defensive-health: {})", hv(v)),
            Some(v) => format!(" (derived defensive-health, informational: {})", hv(v)),
            None => String::new(),
        }
    );
    let suggestions = suggestions_from(&deductions, health.as_ref(), band != "healthy");
    Ok(IqReport {
        source: source.to_string(),
        session,
        input_format: p.format,
        score_basis: basis,
        iq_percent: score,
        score,
        band,
        verdict,
        composition_band: comp_band,
        health,
        deductions,
        suggestions,
        metrics,
        notes,
        demo: None,
        composition,
    })
}

/// Built-in demo: degraded sample by default, clean sample on request.
pub fn demo(which: &str, window_limit: usize) -> Result<IqReport, String> {
    let clean = analyze(DEMO_CLEAN, "demo:clean", window_limit)?;
    let bad = analyze(DEMO_DEGRADED, "demo:degraded", window_limit)?;
    let reference = serde_json::json!({
        "clean": {"iq_percent": clean.iq_percent, "band": clean.band, "session": clean.session},
        "degraded": {"iq_percent": bad.iq_percent, "band": bad.band, "session": bad.session},
    });
    let mut r = match which {
        "degraded" | "" => {
            let mut r = bad;
            r.input_format = "demo_degraded";
            r
        }
        "clean" => {
            let mut r = clean;
            r.input_format = "demo_clean";
            r
        }
        other => {
            return Err(format!(
                "unknown --demo sample {other:?} (expected degraded or clean)"
            ));
        }
    };
    r.demo = Some(reference);
    Ok(r)
}

fn bar(share: f64) -> String {
    let n = (share.clamp(0.0, 1.0) * 20.0).round() as usize;
    format!("[{}{}]", "#".repeat(n), ".".repeat(20 - n))
}

/// Human-readable readout.
pub fn render(r: &IqReport) -> String {
    use std::fmt::Write;
    let mut o = String::new();
    let _ = writeln!(
        o,
        "Session IQ: {:.0}% ({:.1} / 100)  [{}]",
        r.iq_percent,
        r.iq_percent,
        band_label(r.band)
    );
    let _ = writeln!(o, "Verdict: {}", r.verdict);
    let _ = writeln!(
        o,
        "Source: {}  format: {}  basis: {}{}",
        r.source,
        r.input_format,
        r.score_basis,
        r.session
            .as_ref()
            .filter(|s| !s.is_empty())
            .map(|s| format!("  session: {s}"))
            .unwrap_or_default()
    );
    if let Some(h) = &r.health {
        let sig = if h.signals.is_empty() {
            "no defensive signals".to_string()
        } else {
            h.signals.join("; ")
        };
        let kind = if r.score_basis == "health_index" {
            "Health"
        } else {
            "Health (derived from items)"
        };
        let _ = writeln!(o, "{kind}: {:?} - {}", h.verdict, sig);
    }
    let m = &r.metrics;
    let _ = writeln!(o, "\nSignal / noise");
    if r.score_basis == "health_index" {
        let _ = writeln!(o, "  short-reply share  {:>6.1}%", m.short_ack_rate * 100.0);
    } else {
        let _ = writeln!(
            o,
            "  window occupancy   {:>6.1}%  {}  ({} live / {} window chars)",
            m.window_occupancy * 100.0,
            bar(m.window_occupancy),
            m.live_chars,
            m.window_limit_chars
        );
        for (label, v) in [
            ("user signal share ", m.signal_share),
            ("process noise     ", m.process_noise_share),
            ("tool output share ", m.tool_share),
            ("short-ack rate    ", m.short_ack_rate),
            ("duplicate share   ", m.duplicate_share),
        ] {
            let _ = writeln!(o, "  {label}  {:>6.1}%  {}", v * 100.0, bar(v));
        }
        let _ = writeln!(
            o,
            "  compactions        {:>6}    items={}  turns={}",
            m.compactions, m.items, m.turns
        );
    }
    let _ = writeln!(o, "\nTop deductions");
    if r.deductions.is_empty() {
        let _ = writeln!(o, "  none");
    }
    for d in &r.deductions {
        let _ = writeln!(
            o,
            "  -{:<5.1} {:<22} {}",
            d.points_lost, d.dimension, d.reason
        );
    }
    let _ = writeln!(o, "\nSuggestions");
    for (i, s) in r.suggestions.iter().enumerate() {
        let _ = writeln!(o, "  {}. {}", i + 1, s);
    }
    if let Some(d) = &r.demo {
        let _ = writeln!(
            o,
            "\nDemo reference: clean sample {:.1} ({}) vs degraded sample {:.1} ({})",
            d["clean"]["iq_percent"].as_f64().unwrap_or(0.0),
            d["clean"]["band"].as_str().unwrap_or(""),
            d["degraded"]["iq_percent"].as_f64().unwrap_or(0.0),
            d["degraded"]["band"].as_str().unwrap_or("")
        );
        let _ = writeln!(
            o,
            "Try your own session: agent-dosimeter iq <session-file>   (or: ... | agent-dosimeter iq -)"
        );
    }
    for n in &r.notes {
        let _ = writeln!(o, "note: {n}");
    }
    let _ = writeln!(
        o,
        "\nNote: Session IQ is a context-health composition score, not a measurement of model intelligence."
    );
    o
}
