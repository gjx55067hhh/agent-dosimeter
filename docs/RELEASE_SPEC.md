# Agent Dosimeter — Release spec (定版), v0.1.0-rc

Written after REQUIREMENTS.md and before code. Changes to this spec are
recorded in the changelog at the bottom.

## Language

Rust 1.85 (edition 2024), library + CLI binary `agent-dosimeter`.
Runtime dependencies: clap, serde, serde_json, toml, regex, chrono.
No Python bindings in this release: the CLI's JSON output and exit codes
are the integration surface, and an untested binding would not be honest.

## Configuration (`dosimeter.toml`)

```toml
[paths]            # all relative to the workspace root (--root, default ".")
memory = "MEMORY.md"
alignment = "dreams/alignment/derived/ALIGNMENT_SYNTHESIS.md"
ledger = "metrics/dispatch-ledger.jsonl"
skill_reads_export = "metrics/skill-true-read-export.json"
skills_dir = "skills"
rsi_inbox = "metrics/rsi-inbox"
drift_register = "metrics/drift-register.jsonl"
expiry_queue = "queues/expiry.md"
topics_dir = "memory/topics"
history = "metrics/dosimeter-history.jsonl"
state_dir = ".dosimeter"      # backups and archives

[thresholds] ...              # every source threshold, overridable
[[slots]] name, path, budget_bytes, sink_archive, sink_kind
```

Default slots (source values): AGENTS 18 KiB, SOUL 2.5 KiB, TOOLS 6 KiB,
IDENTITY 1.5 KiB, USER 4 KiB, MEMORY 35 KiB, PROACTIVE 10 KiB,
people index 8 KiB, groups index 3 KiB, ALIGNMENT 12 KiB; total 105 KiB.
Sinkable: MEMORY (bullet entries) and ALIGNMENT (paragraph entries).

## CLI

| Command | Purpose | Exit |
|---|---|---|
| `init [--root DIR]` | write default dosimeter.toml | 0 / 1 |
| `budget [--json]` | injection slot budget audit (configured slots; default template has ten) | 0, 2 over/missing |
| `inject [--check\|--fix] [--today D] [--margin N]` | injection guard | 0, 2 over/unfixable/missing, 3 rollback/error |
| `dose FILE [--marker M]` | session dose score | 0, 2 propose renewal |
| `score FILE` | context composition score | 0, 1 |
| `health FILE` | defensive-health verdicts | 0, 2 any defensive_risk |
| `reply-quality --export FILE` | reply-quality sample | 0, 2 degraded/missing/empty |
| `skill-reads [--export F] [--skills-dir D] [--strict]` | true-read audit | 0, 2 key zero-read (or WARN with --strict) |
| `usage [--ledger F] [--last N] [--inflight]` | dispatch usage metrics | 0 |
| `shift-left` | nine-check aggregate audit | 0, 2 any FAIL |
| `nightly [--fix] [--today D] [--active ids]` | nightly reconciliation | 0, 2 high risk |
| `dashboard [--html FILE] [--only a,b]` | unified read-only view; `--only` filters checks | 0, 2 any FAIL |
| `serve [--bind] [--port]` | interactive loopback workbench (read-only workspace) | 0, 1 bind error |
| `gates FILE` | four-gate ledger check | 0, 2 violation |
| `rsi FILE` | RSI ledger metrics | 0, 2 open recurrence |
| `weekly FILE` | weekly optimization metrics | 0 |
| `experiment analyze FILE` | observed experiment analysis | 0 |
| `experiment prompts --condition C` | offline prompt builder | 0 |
| `halflife FILE [--threshold X]` | dose decay / half-life fit | 0 |
| `demo --out DIR` | synthetic end-to-end demo | 0 |

## Semantics fixed from the source

- **Byte budgets** are UTF-8 bytes of the file on disk, as `st_size`.
- **Injection guard**: MIN_LINE 420 B, MIN_SAVING 200 B, STUB_CAP 300 B,
  default margin 512 B. Candidates: ≥ MIN_LINE, not a heading, not
  protected (first-line rule, routing rule, already sunk), bullet lines for
  bullet slots, not table/code/quote lines for paragraph slots; longest
  first; stop once projected ≤ budget − margin. Stub keeps the bold title
  and first sentence, cut on clause boundaries, plus a pointer
  `~/<archive>/inject-sink-YYYYMMDD.md`. Archive keeps whole original
  lines, de-duplicated. Target after fix: ≤ budget (margin is only the
  planning target, as in the source).
- **Dose**: `bytes//10240 + distinct_hashes//5 + rounds//3`; ≥8 propose
  renewal, ≥5 warning. Hash = word-bounded 7 lowercase hex chars.
- **Composition score**: occupancy (live chars incl. summary) 20 pts
  (≤60k full, ≥300k zero); signal share 25 (≥45% full, 0 zero); process
  noise 20 (≤10%, ≥60%); tool share 15 (≤20%, ≥70%); short-ack rate 10
  (≤20%, ≥85%); exact duplicate share 5 (0, ≥30%); compactions 5 (≤2,
  ≥200). Bands ≥80 clean, 65–79 usable, 50–64 dirty, 35–49 defensive
  risk, <35 dumb.
- **Defensive health**: risk if mean reply < 250, or (mean < 400 and
  short share > 35% and handoff/user ratio > 10), or tools/turn < 0.3;
  watch if tools/turn < 1.0 or handoff/user ratio > 10; else healthy.
- **Reply quality**: short ack = ≤ 30 chars; fail if short-ack rate > 0.15
  or median < 80.
- **Skill reads**: stale after 8 days; key skills configurable (defaults:
  generic names).

## Deliberate improvements over the Python source

1. Ledger rows are events folded by id (latest field wins). The source
   iterated raw rows, so an open+close pair counted twice.
2. Timestamps accept RFC 3339 with offset and naive
   `YYYY-MM-DD HH:MM:SS` with a configurable naive offset. The source's
   "+480 min if negative" heuristic is not reproduced; negative durations
   are excluded and counted.
3. WIP limits are configuration (`[wip]`), because the source imported
   them from a sibling module that is not in the package.
4. Checks whose sibling scripts are absent from the package (dispatch
   silence, output-gate, failure-ledger, spawn, pool manifest) are
   implemented natively against documented file formats; absent evidence
   is WARN "unreviewed", never PASS.
5. Missing sibling import can no longer crash the dashboard.

## Acceptance criteria

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo test` all clean.
- Line coverage ≥ 80% (cargo-llvm-cov).
- Every source mechanism F1–F16 has unit tests; CLI integration tests
  cover exit codes and JSON; adversarial tests cover malformed input,
  UTF-8 boundaries, huge inputs, concurrent writers, symlink/permission
  failures and rollback.
- Desensitization scan: zero hits.
- Demo runs offline with no secrets.

## Changelog

- v0.1.0-rc: initial spec.
