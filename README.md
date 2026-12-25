# Agent Dosimeter

<p align="center"><img src="assets/banner.png" alt="Agent Dosimeter" width="100%"></p>

**A context-health control plane for long-running agents: measure, diagnose, tune, renew.**

[中文说明](README.zh-CN.md)

Long agent sessions drift. Injected rule files grow until the rules in the
middle stop being read. Handoffs, tool receipts and summaries crowd out the
user's own words, and replies get short and defensive. Agent Dosimeter turns
those failure modes into measurements with fixed thresholds and stable exit
codes, and it fixes the one thing that can be fixed mechanically: oversized
injection files, by sinking long entries into a dated archive and leaving a
short pointer behind.

It is a single Rust binary. It reads plain files that you export from any
agent runtime, makes no network calls, and writes only when you pass `--fix`.

## What it checks

| Area | Command | What you get |
|---|---|---|
| Session IQ | `iq [FILE \| -] [--demo [clean]] [--json] [--strict]` | One-click 0–100 context-health score for a single session, with band, signal/noise breakdown, top deductions and fix suggestions. |
| Injection budgets | `budget` | Every injection slot configured in `dosimeter.toml` (any number of slots), each with its own byte budget, plus a total cap. A slot over budget fails even if the total is fine. |
| Injection guard | `inject --check` / `inject --fix` | Plans, and with `--fix` performs, sinking of long memory/alignment entries. Backup first, read-back verification, rollback on failure. |
| Session dose | `dose FILE` | Size + commit-hash generations + orchestration rounds → normal / warning / propose renewal. It never renews a session by itself. |
| Composition score | `score FILE` | 0–100 score over seven dimensions (occupancy, signal share, process noise, tool share, short acks, duplicates, compactions) and five bands. |
| Defensive health | `health FILE` | healthy / watch / defensive_risk per session. |
| Reply quality | `reply-quality --export FILE` | Short-ack rate and median reply length. A missing or empty export fails. |
| Skill true reads | `skill-reads` | Key skills with zero reads fail; a stale or missing export is WARN. |
| Dispatch usage | `usage` | Pool distribution, non-subagent share, in-flight ages, cycle medians. Ledger events are folded by id. |
| Shift-left audit | `shift-left` | Nine checks in one pass. |
| Nightly reconciliation | `nightly [--fix]` | Injection, expiry queue, drift register, ledger silence, pointers, stale topics. Read-only by default; `--fix` applies the low-risk whitelist and appends history. |
| Dashboard | `dashboard [--html FILE] [--only a,b]` | One read-only view, optional static HTML with no scripts and no network. |
| Local workbench | `serve [--bind 127.0.0.1] [--port 8765]` | Interactive offline UI (loopback only): score, health, gates, RSI, weekly, half-life, dashboard, history trend, budget/shift-left/usage. Workspace stays read-only. Requests are accepted only with a single `Host` of `127.0.0.1`, `localhost` or `[::1]` (optional port); other, missing or duplicate `Host` headers get 403, and cross-site POSTs (foreign `Origin`) get 403. |
| Four gates | `gates FILE` | Audit / intent / knowledge / output gate ledger. Rules enforced only by prose are reported as unenforced. |
| RSI | `rsi FILE` | Five-station loop metrics, recurrences, 30-day closure rule. |
| Weekly | `weekly FILE` | Compliance, recurrence, closure, week-over-week deltas. |
| Experiment | `experiment analyze FILE` | Per condition × probe means and a seeded bootstrap CI for the observed context-dumbness experiment. `experiment prompts` rebuilds the prompts offline. |
| Half-life | `halflife FILE` | Exponential fit of a health series: half-life, trend, relapse intervals. |

Half-life input formats differ. The CLI `halflife FILE` reads either a JSON array of `{"t_hours": .., "value": ..}` samples, or an object `{"samples": [...], "flags": [[hours, flag], ...]}`; the threshold comes from `--threshold`. The workbench `POST /api/halflife` expects `{"series": [...], "threshold": ..}` instead, so a CLI input file is not a valid workbench body and the other way round.

## Honest boundaries

- Reconstructed composition score from the source report is approximate, not a
  bit-exact replay of every original session.
- The stronger-model experiment is missing raw per-row exports; analyses that
  need those rows are not claimed.
- No Python bindings: JSON output and exit codes are the integration surface.
- The source nightly job's internal network watchdog is not ported; this tool
  makes no network calls.
- Configured paths must be relative and stay inside the workspace root; writes
  refuse symlinks that resolve outside the root.
- `gates` with no turn evidence is WARN "unreviewed" (exit 1), never PASS.
- The Python parity test is `#[ignore]` by default; run it with
  `AGENT_DOSIMETER_PY_GUARD=/path/to/inject_guard.py cargo test -- --ignored`.

## Install

Requires Rust 1.85 or newer.

```bash
cargo install --path .        # from a checkout
# cargo install agent-dosimeter   # once published to crates.io
agent-dosimeter --version
```

## Quick start: the offline demo

The demo writes a synthetic workspace (no real data, no secrets) and runs
every command against it.

```bash
agent-dosimeter demo --out ./demo-out
cat demo-out/demo-output.txt
```

Open `demo-out/report.html` in a browser for the dashboard.

<p align="center"><img src="assets/dashboard-preview.png" alt="Dashboard of the synthetic demo" width="90%"></p>

Interactive workbench (`agent-dosimeter --root demo-out serve`, loopback only):

<p align="center"><img src="assets/workbench-preview.png" alt="Local interactive workbench" width="90%"></p>

On the synthetic demo the injection guard takes MEMORY from 45,650 B to
23,201 B and the injection slot budget (default 10-slot reference template) goes from FAIL to PASS:

<p align="center"><img src="assets/chart-injection-budgets.png" alt="Injection slot sizes before and after the guard, synthetic demo" width="90%"></p>

## Use it on your own workspace

```bash
cd my-agent-workspace
agent-dosimeter init                 # writes dosimeter.toml with the default reference slots and thresholds
agent-dosimeter budget
agent-dosimeter inject --check       # read-only plan
agent-dosimeter inject --fix         # backs up, sinks, verifies, rolls back on failure
agent-dosimeter dashboard --html report.html
```

Paths and thresholds live in `dosimeter.toml`. Slot paths must be relative
and may not contain `..`. Transcript-derived commands take exported JSON;
the shapes are shown by the files the demo writes under `demo-out/inputs/`.

### Injection slots are yours to define

`dosimeter.toml` is a framework-agnostic, user-defined slot budget schema.
Different agent frameworks inject a different number of files in different
ways, so you can declare any number of injection slots (1, 3, 5, 10, N) and
any relative paths for your own runtime: Claude Code (`CLAUDE.md`, rules and
memory files), Codex (`AGENTS.md`), OpenCode, OpenClaw, or a custom agent.
The built-in 10-slot layout written by `init` is only one default reference
template, not a fixed requirement. `budget`, `inject`, `nightly`,
`shift-left` and `dashboard` all work over whatever slots you configure.

A three-slot coding-agent example (also in `examples/dosimeter.custom-slots.toml`):

```toml
nightly_injection = ["CLAUDE.md", "AGENTS.md", "MEMORY.md"]

[thresholds]
total_budget_bytes = 49152

[[slots]]
name = "instructions"
path = "CLAUDE.md"
budget_bytes = 16384

[[slots]]
name = "agent-rules"
path = "AGENTS.md"
budget_bytes = 16384

[[slots]]
name = "memory"
path = "MEMORY.md"
budget_bytes = 16384
sink_archive = "memory/topics"
```

The default reference template has ten slots: AGENTS, SOUL, TOOLS, IDENTITY,
USER, MEMORY, PROACTIVE, people index, groups index and ALIGNMENT
(105 KiB total). See `evidence/demo-outputs/dosimeter.toml` for the full file.

## Session IQ: one command per session

```bash
agent-dosimeter iq --demo                 # built-in degraded sample, no setup
agent-dosimeter iq --demo clean           # built-in clean sample
agent-dosimeter iq session.jsonl          # auto-detects the input format
agent-dosimeter iq session.md
cat session.jsonl | agent-dosimeter iq -  # stdin
agent-dosimeter iq session.jsonl --json   # structured output
agent-dosimeter iq session.jsonl --strict # exit 1 unless the band is healthy
```

`iq` prints `Session IQ: XX% (XX.X / 100)` with a band (Healthy, Watch,
Degraded, Defensive Risk, Critical), the signal/noise breakdown (window
occupancy against `--window-chars`, default 200,000; user signal share;
process noise; tool output share; short-ack rate; duplicates; compactions),
the top deductions ordered by points lost, and concrete suggestions.

Accepted inputs, detected automatically, all read locally and read-only:

- Native composition snapshot JSON (`score` input, with `items`). The IQ
  score is exactly the `score` result.
- Native defensive-health aggregates (`health` input). These carry no
  composition items, so the IQ score is an index over the four health
  aggregates, and the band is never better than the health verdict.
- JSON or JSONL message transcripts from common agent runtimes: Claude Code
  JSONL, Codex rollout JSONL, OpenCode-style `info`/`parts` records, and
  OpenAI/Anthropic chat arrays or `{"messages": [...]}` objects, including
  `tool_use` / `tool_result` blocks and compaction markers.
- Plain Markdown or text transcripts with turn headers such as `## User`,
  `**Assistant:**` or `User:`; fenced code blocks count as tool output.

Exit codes: without `--strict`, `iq` exits 0 whenever a readout was
produced, whatever the band. With `--strict`, it exits 0 only for the
Healthy band and 1 for Watch, Degraded, Defensive Risk or Critical. Input
errors (missing file, empty input, malformed JSON/JSONL, `--window-chars 0`)
exit 1. Session IQ measures context health, not model intelligence.

Add `--json` to any command for machine-readable output.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | OK (`iq --strict`: band is healthy) |
| 1 | Usage or configuration error (`iq --strict`: band is not healthy) |
| 2 | A gate failed or an alarm was raised (also clap's usage-error code) |
| 3 | Write error or rollback |

## Performance

Measured on this machine, median of 9 runs, including process start-up,
identical synthetic fixtures (details in `evidence/benchmark.json`):

| Case | Python source guard | Rust CLI |
|---|---|---|
| check, 45 KB memory file | 29.1 ms | 2.0 ms |
| fix, 45 KB memory file | 30.9 ms | 3.1 ms |
| fix, 3.4 MB memory file | 306.9 ms | 398.2 ms |

On realistic slot sizes the Rust CLI is about 10–15× faster. On a 3.4 MB
file it is slower than Python: both implementations spend most of the time
in the archive de-duplication and read-back verification, which search for
each original line as a substring, and that search is slower in Rust for
these long, similar lines. The output is identical.

<p align="center"><img src="assets/chart-benchmark.png" alt="Injection guard timing" width="85%"></p>

## Observed experiment data

The handed-over results file has 37 judged rows from one weak-subject run.
smart n=14 mean 10.00, dumb n=15 mean 8.47, ack n=8 mean 10.00; the
injection and conflict conditions are missing. smart − dumb = 1.533,
bootstrap 95% CI [0.333, 2.933] (5,000 resamples, seed 42). This is a small,
ceiling-heavy sample (84% of scores are 10) and is not a general claim about
models.

```bash
agent-dosimeter experiment analyze examples/observed/experiment-results.json
```

<p align="center"><img src="assets/chart-experiment-observed.png" alt="Observed experiment scores" width="85%"></p>

## Differences from the Python source

- Ledger rows are folded by id, so an open/close pair counts once.
- Timestamps need an explicit offset or use a configured naive offset.
  Negative durations are excluded and counted instead of being shifted by a heuristic.
- Checks that depended on sibling scripts missing from the source package
  are implemented natively. Missing evidence is WARN "unreviewed", never PASS.
- The dashboard does not crash when an optional input is absent.
- Writes go through a temp file, fsync and rename.

## Development

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo llvm-cov --all-targets --summary-only
```

Design documents: [docs/REQUIREMENTS.md](docs/REQUIREMENTS.md),
[docs/RELEASE_SPEC.md](docs/RELEASE_SPEC.md), [FINAL_RELEASE_SPEC.md](FINAL_RELEASE_SPEC.md).

## License

Licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
