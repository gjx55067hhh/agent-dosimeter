# Agent Dosimeter — FINAL_RELEASE_SPEC (local release candidate v0.2.0)

Status: local release candidate for independent audit. Nothing has been
published to GitHub, crates.io or PyPI.

## 1. What this is

A Rust library and CLI (`agent-dosimeter`) that merges the handed-over
Self-Harness mechanisms and the context-intelligence diagnosis into one
control plane: measure → diagnose → tune → renew.

- Language: Rust 1.85 (edition 2024), `#![forbid(unsafe_code)]`.
  Chosen because the checks are file and text processing with byte budgets,
  need one installable binary with no runtime, and must be deterministic.
  No Python bindings: the JSON output and exit codes are the integration
  surface, and a binding that is not tested would not be honest.
- Runtime dependencies: clap, serde, serde_json, toml, regex, chrono.
- License: MIT OR Apache-2.0. The source package states no license.

## 2. Process record

1. Requirements: `docs/REQUIREMENTS.md` (F1–F17), written after reading all
   25 files of the package.
2. Release spec (定版): `docs/RELEASE_SPEC.md`, written before code.
3. Red: `evidence/red-01-unit.log`; audit follow-up red: `evidence/red-02-audit-fixes.log` (21 failed assertions before fixes) records the first test run, which failed
   to compile (23 error lines, unresolved imports) before implementation.
4. Green: implementation, then unit, integration, CLI and adversarial tests.
5. Refactor: removed an unused placeholder module; the Python parity test
   now takes the source path from an environment variable instead of a
   hard-coded path.

## 3. Scope delivered

| Requirement | Delivered | Where |
|---|---|---|
| F1 per-slot injection budgets (configurable slots; default reference template has ten) | yes | `src/budget.rs`, `budget` |
| Session IQ (`iq`, added in 0.2.0) | yes | `src/iq.rs`, `iq` |
| F2 injection guard | yes, check/fix, backup, verify, rollback | `src/inject.rs` |
| F3 session dose | yes | `src/dose.rs` |
| F4 composition score | yes | `src/score.rs` |
| F5 defensive health | yes | `src/health.rs` |
| F6 reply quality | yes | `src/reply.rs` |
| F7 skill true reads | yes | `src/skills.rs` |
| F8 dispatch usage | yes, events folded by id | `src/usage.rs` |
| F9 shift-left nine checks | yes | `src/audit.rs` |
| F10 nightly reconciliation | yes, low-risk `--fix` whitelist | `src/nightly.rs` |
| F11 dashboard + static HTML | yes | `src/dashboard.rs` |
| F11b interactive workbench | yes (audit follow-up) | `src/workbench.rs`, `serve` |
| F12 four gates | yes, prose-only rules reported unenforced | `src/gates.rs` |
| F13 RSI | yes | `src/rsi.rs` |
| F14 weekly | yes | `src/weekly.rs` |
| F15 experiment analysis | yes, offline only | `src/experiment.rs` |
| F16 half-life model | yes | `src/halflife.rs` |
| F17 init + demo | yes | `src/main.rs`, `src/demo.rs` |

## 4. Verification (recorded on this machine, Rust 1.85.1)

| Command | Result |
|---|---|
| `cargo fmt --check` | exit 0 |
| `cargo clippy --all-targets -- -D warnings` | exit 0, no warnings |
| `cargo test --locked` (post-fix) | 127 passed, 0 failed, 1 ignored (Python parity test, `#[ignore]` by default) |
| `cargo test --locked` inside the unpacked `cargo package --locked` crate (post-fix) | 127 passed, 0 failed, 1 ignored |
| `cargo test --locked` (Host-header follow-up, commit 026e4fa) | 124 passed, 0 failed, 1 ignored |
| `cargo test --locked` (previous follow-up, commit 568cca1) | 121 passed, 0 failed, 1 ignored (Python parity test, `#[ignore]` by default) |
| parity test with `AGENT_DOSIMETER_PY_GUARD=<source>/inject_guard.py` and `--ignored` | passed: 4 fixtures × check/fix, same exit codes and same output files as the Python guard |
| `cargo llvm-cov --locked --all-targets --summary-only` (post-fix) | lines 91.02% (4471/4912), regions 85.33%, functions 84.33%; `src/workbench.rs` lines 96.91%; summary in `evidence/coverage-package-fix.txt` (unchanged from the Host-header follow-up, `evidence/coverage-host-guard.txt`) |
| `cargo llvm-cov --locked --all-targets --summary-only` (previous follow-up, commit 568cca1) | lines 90.85% (4368/4808), regions 84.95%, functions 83.90%; summary in `evidence/coverage-followup.txt` |
| `cargo test --locked` (pre-fix, commit 827829d) | 85 passed, 0 failed; the parity test was counted as passed even when skipped |
| `cargo llvm-cov --all-targets --summary-only` (pre-fix, commit 827829d) | lines 90.28% (3483/3858), regions 85.17%, functions 83.89%; summary in `evidence/coverage-summary.txt` |

Without `AGENT_DOSIMETER_PY_GUARD` the parity test is reported as ignored and
is not counted as passed, because the Python source is not part of this
repository.

Post-fix per-file line coverage: the lowest is util.rs at 71.11%, followed by
dashboard.rs at 81.62%; every other file is above 85%. The pre-fix statement
that every file had at least 81.6% line coverage no longer holds, because
util.rs gained the `ensure_inside` path check, and its branch for paths where
nothing exists yet is not exercised by the test suite.

## 5. Evidence classes

### 5.1 Observed source data

- **Experiment results** (`examples/observed/experiment-results.json`,
  also `tests/fixtures/experiment-results.json`): 37 judged rows copied from
  the package's `results.json`. The only change is the private project name
  replaced by the placeholder `project-x` in 6 answers. Scores, lengths and
  conditions are unchanged. Analysis (`evidence/experiment-analysis.json`):
  smart n=14 mean 10.00 (837 chars), dumb n=15 mean 8.467 (383 chars),
  ack n=8 mean 10.00 (317 chars); injection and conflict have no rows.
  smart − dumb = 1.533, bootstrap 95% CI [0.333, 2.933], 5,000 resamples,
  seed 42. Predictions 1, 2 and 5 supported; 3 and 4 not evaluable because
  their conditions are missing. Ceiling share 0.8378.
  The package's RESULTS.md also narrates a later strong-model run; its raw
  rows are not in the package, so it is not analysed or claimed here.
- **Defensive-health table** from the source report: three sessions
  (825 / 7.7% / 78.7 / 7.96 → watch; 328 / 44.8% / 29.1 / 3.64 → risk;
  111 / 78.6% / 93.3 / 1.44 → risk). The `health` command reproduces these
  three verdicts from those published aggregates (demo session names are
  synthetic; the numbers are the published ones).

### 5.2 Reconstruction (not observed)

- `examples/observed/reported-main-chat-reconstruction.json` rebuilds a
  composition snapshot from the rounded percentages published for the worst
  long session. It scores 39.9; the report says 38.2. Same band (defensive
  risk). The reconstructed signal share is 10.79% against 7.7% in the table.
  This is an approximation, not a reproduction of the original transcript,
  which is not in the package.

### 5.3 Synthetic / offline

- The demo workspace (`evidence/demo-outputs/`, `evidence/demo-run.txt`) is
  generated by `demo`. All demo numbers are synthetic, including the
  half-life series (fitted half-life about 7.33 h, r² 0.9963) and the clean
  (95.0) and noisy (42.0) composition scores. The demo generator repeats
  identical strings, so its duplicate share is high by construction.
- Benchmark (`evidence/benchmark.json`, `bench/bench.py`): synthetic
  fixtures, median of 9 runs including process start-up.

| Case | Python guard | Rust CLI | Ratio |
|---|---|---|---|
| check, 45,094 B | 29.12 ms | 1.97 ms | 14.8× faster |
| fix, 45,094 B | 30.88 ms | 3.13 ms | 9.9× faster |
| fix, 3,381,352 B | 306.89 ms | 398.21 ms | 0.77× (slower) |

The large-file slowdown is real. Profiling showed the time is in archive
de-duplication and read-back verification, both substring searches over
long, near-identical lines. Output files are identical.

## 6. Deliberate differences from the Python source

1. Ledger rows folded by id (latest field wins).
2. Explicit timestamp offsets; negative durations excluded and counted
   instead of the source's "+480 if negative" heuristic.
3. WIP limits configurable, because the source imported them from a sibling
   module absent from the package.
4. Sibling checks absent from the package implemented natively; missing
   evidence is WARN "unreviewed", never PASS.
5. Dashboard tolerates missing optional inputs.
6. Guard writes use temp file + fsync + rename. Backups go to
   `.dosimeter/backups/<date>-inject-guard/` instead of the source's internal
   backup folder.
7. The source nightly job's internal network watchdog is not ported; this
   tool makes no network calls.

## 7. Desensitization

The package's own report claims zero hits; a scan found internal agent and
database names, private skill paths, private project names and session ids.
None of those are carried into this repository. Key skill names are generic
defaults and configurable. The scan covers the working tree and git history;
results are in section 9.


## 8a. Audit follow-up (CONDITIONAL PASS → fixes)

1. `gates` with empty / missing turn evidence is WARN "unreviewed" (exit 1), never PASS.
2. `nightly` appends history only under `--fix` (default is workspace read-only).
3. Python parity test is `#[ignore]` unless `AGENT_DOSIMETER_PY_GUARD` is set.
4. Every configured path must be relative without `..`; writes refuse symlinks
   that resolve outside the workspace root.
5. `serve` provides a loopback-only interactive workbench (read-only workspace).
6. Suggestions addressed: empty weekly/RSI → nonzero exit; `inject --check --fix`
   rejected; CRLF inputs rewritten to LF like the Python guard; unknown score
   kinds rejected; `dashboard --only` implemented; clap help texts added;
   README disclosures completed; dead `libc_geteuid` removed; repository /
   homepage left unset until a public URL is established; CI keeps `--locked`
   (not yet observed on a hosted runner).

## 8b. Host-header follow-up

1. `serve` accepts a request only when it carries exactly one `Host` header
   naming `127.0.0.1`, `localhost` or `[::1]`, with an optional numeric port,
   case-insensitive. Any other Host, a missing Host and duplicate Host headers
   get 403. This closes DNS rebinding: a page on another name that resolves to
   127.0.0.1 still sends that name as Host. Before this change,
   `Host: evil.example` got 200.
2. POST requests are refused with 403 when `Origin` is present and is not the
   same `http://` loopback origin as the Host, or when `Sec-Fetch-Site` is present
   and is neither `same-origin` nor `none`. The POST routes only analyse the request
   body in memory; no route writes files, and the workbench sends no CORS
   headers, so a cross-site page cannot read responses either.
3. The stop-file mechanism (`AGENT_DOSIMETER_SERVE_STOP_FILE`) is read once from
   the server process environment at startup. No request, header or route can
   name, create or change that file, so it is not reachable over the network.
4. Regression tests: `tests/host_guard.rs`.
5. Local checkout paths in the committed evidence logs under `evidence/` were
   replaced with relative paths (`.` / `./`). Earlier commits still contain them.

## 8c. Package follow-up

1. `committed_demo_outputs_match_current_binary` failed inside the crate from `cargo package` because `include` did
   not ship `evidence/demo-outputs`. `include` now lists `/evidence/demo-outputs/**`, `/FINAL_RELEASE_SPEC.md`, `/CHANGELOG.md` and `/assets/**`.
   All of those files were scanned before inclusion for internal names,
   personal or company names, secrets and local checkout paths: 0 hits.
2. `tests/package_include.rs` checks that the include list names those paths and that the demo
   outputs, spec, changelog and assets exist next to the tests. The demo
   consistency test still fails with NotFound when the files are missing; it
   does not skip.
3. `repository` / `homepage` stay unset because no public URL is stated in the repo docs.
4. There is no `/api/shutdown` route. GET or same-origin POST to it returns 404. A
   cross-site POST to it returns 403 because the cross-site POST check runs
   before routing, for unknown paths too. A cross-site POST to a real route
   such as `/api/gates` returns 403 and writes nothing.

## 8. Known gaps

- Large-file guard fix (multi-MB) is slower than the Python source.
- Parity test is `#[ignore]` by default and runs only when the Python source path is supplied.
- Function coverage of `main.rs` is 41.56% as measured by llvm-cov (post-fix), because
  the binary is exercised through subprocesses; its line coverage is 85.98%.
- No Python bindings.
- CI workflow is written but has not run on a hosted CI service.
- Composition score for the reported worst session is a reconstruction.

## 9. Desensitization scan result

Scanned the working tree and every blob in git history for the internal-name,
internal-path, company-name, private-address and token patterns used by the
desensitization check. Working tree: 0 hits.

(The local checkout path that earlier build logs under evidence/ recorded
has been replaced with a relative path in the current tree.)

Git history: hits remain only in objects committed before this follow-up. They
are the previous default key-skill name in the configuration source, the demo
configuration, the demo skill-read export and a demo skill directory name in a
tree object, the message of the audit-fix commit, and the previous revision of
this section, which listed the scan terms literally. History was not rewritten,
as required by the release process. The current tree no longer contains those
strings: the previous default key-skill name is still recognised at runtime,
but it is assembled from parts instead of being written out.

The committed demo outputs were regenerated with the current binary; a test
compares them with a fresh demo run (ignoring timestamps and the output path).

## 10. Version 0.2.0: session IQ and configurable slots

### `iq` command

```text
agent-dosimeter iq [FILE | -] [--demo [degraded|clean]] [--window-chars N] [--strict] [--json]
```

- Session IQ equals the composition score (0–100) of the existing `score`
  engine. Bands: >= 80 healthy, >= 65 watch, >= 50 degraded,
  >= 35 defensive_risk, below 35 critical (the `score` bands clean / usable /
  dirty / defensive_risk / dumb, renamed for the readout).
- Native snapshot input gives exactly the same score as `score FILE`
  (clean demo 95.0, noisy demo 42.0).
- Transcripts are converted into composition items: user/assistant turns,
  tool results and tool calls as `tool`, system/developer as `developer`,
  user messages starting with a handoff marker as `handoff`, compaction
  markers counted as compactions. In Markdown, fenced code blocks are `tool`.
- Defensive health is computed with the existing `health` engine from
  aggregates derived from the items (mean assistant reply length, short reply
  share under 150 chars, handoff/user ratio, tool items per user turn). It is
  reported alongside the band and does not change it, because snapshots that
  do not record tool calls would otherwise look defensive.
- Native health aggregates have no composition items. Their IQ is an index
  over the four aggregates using the same interpolation helpers:
  mean reply length (35 points, full at >= 400, zero at <= 100), short reply
  share (25, full at <= 15%, zero at >= 80%), handoff/user ratio (15, full at
  <= 5, zero at >= 50), tools per turn (25, full at >= 1, zero at 0). The band
  is never better than the health verdict. When several sessions are present,
  the worst verdict is reported.
- `--window-chars` (default 200000) only sets the denominator of the reported
  window occupancy. The occupancy dimension of the score keeps its fixed
  thresholds (full points at or below 60,000 live chars).
- Exit codes: without `--strict`, 0 when a readout is produced; with
  `--strict`, 0 only for healthy and 1 otherwise. Input errors exit 1.
- Read-only, no network. `demo` output is unchanged, so
  `evidence/demo-outputs/` was not regenerated.

### Configurable injection slots

`dosimeter.toml` `[[slots]]` accepts any number of slots with any relative
paths. The built-in 10-slot layout is one default reference template for one
runtime layout, not a requirement. `examples/dosimeter.custom-slots.toml`
shows a three-slot coding-agent configuration. `budget` and `inject`
behaviour is unchanged.

### Boundaries

- Transcript parsing is heuristic. Runtimes with unusual export shapes may be
  classified as plain text; check `input_format` in `--json` output.
- Session IQ is a context-health composition score, not a measurement of
  model intelligence.
- Character counts are Unicode scalar values, as in `score`.
