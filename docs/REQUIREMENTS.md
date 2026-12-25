# Agent Dosimeter — Requirements (REQUIREMENTS.md)

Status: written before implementation. Source: sanitized handover package
`agent-dosimeter.tar.gz` (sha256 5013148f…c51570a, 25 files), read in full.

## 1. Problem

Long-running LLM agent sessions degrade: replies get short and defensive,
rules buried in the middle of large injected files stop being recalled,
handoffs and tool receipts crowd out the user's own words. The source
package is a set of Python scripts and operating documents ("Self-Harness"
plus context-intelligence diagnosis) that measure, diagnose, tune and renew
the context supply chain of one agent runtime. They depend on private
paths, private databases and sibling scripts that are not in the package,
so a stranger cannot install and run them.

Agent Dosimeter turns that into one installable control plane:

**measure → diagnose → tune → renew**, with machine-checkable gates.

## 2. Users

- Operators of long-running agents (any runtime) who export transcripts,
  injection files and ledgers as plain files.
- CI / cron jobs that need stable exit codes.
- The original operator, who should get every mechanism of the Python
  source, with fewer failure modes (missing sibling modules, silent
  timezone heuristics, substring bugs) and one binary.

## 3. Functional requirements

| ID | Requirement | Source mechanism |
|---|---|---|
| F1 | Per-slot injection budgets: configurable slots (the default reference template has ten slots) with individual byte budgets and a 105 KiB total; per-slot over-budget is FAIL (the old six-file total WARN hid per-slot overflow). | shift_left_audit SLOTS |
| F2 | Injection guard for the two growable slots (memory 35 KiB, alignment 12 KiB): check-only by default; `--fix` sinks the longest eligible entries into a dated archive, leaves a stub with title + pointer, protects rule lines / headings / already-sunk lines, backs up first, verifies after write, rolls back on failure, reports "unfixable" instead of hard-cutting, isolates per-slot errors. | inject_guard.py |
| F3 | Session dose check: bytes/10 KiB + distinct 7-hex commit generations/5 + orchestration-round markers/3 → normal / warning (≥5) / propose renewal (≥8, exit 2). Never performs renewal itself. | dose_check.py |
| F4 | Context composition score (0–100) over seven dimensions with linear interpolation between full-score and zero-score lines, and five bands. | context-intelligence report |
| F5 | Defensive-health verdict per session from reply length, short-reply share, handoff/user ratio and tool calls per turn. | defensive-health first run |
| F6 | Reply-quality sample: short-ack rate (>15% fails) and median length (<80 chars fails); missing or empty export fails, never fake-green. | reply_quality_sample.py |
| F7 | Skill true-read audit: export missing/older than 8 days → WARN unreviewed; key skill with zero reads → FAIL; non-key zero reads only listed; unknown names listed. | skill_true_read_audit.py |
| F8 | Dispatch usage metrics: pool distribution over last N ledger rows and all rows, non-subagent share ≥50% pass line, horizontal-capability keyword counts (lower bound), in-flight list with ages, cycle-time medians. Ledger events are folded by id. | usage_metrics.py |
| F9 | Shift-left aggregate audit: nine checks, any FAIL → exit 2, missing evidence → WARN "unreviewed". | shift_left_audit.py |
| F10 | Nightly reconciliation: injection bytes + guard, expiry queue, drift register, ledger silence / naked dispatch, true-read audit freshness, broken memory pointers, stale topics; low-risk whitelist auto-fix only with `--fix`; history of diff counts; single round; exit 2 on high risk. | nightly_dreaming.py |
| F11 | Dashboard: one read-only entry aggregating F1–F10 plus slim-down candidates (list only, never deletes). Optional static HTML report, no network, no scripts. | system_dashboard.py |
| F12 | Four gates (audit / intent / knowledge / output) as a machine-checkable gate ledger: each gate rule declares its enforcement level; rules enforced only by prose are reported as "unenforced". Checks: acceptance verdict line, evidence pointers, declared-vs-actual file actions, re-confirmation of settled decisions. | SKILL.md, gate1–gate4 |
| F13 | RSI ledger: five stations (output → verdict → attribution → encoding → verification), attribution layer, status; persisted rate × correct-layer rate; repeated instruction = mechanism failure; failure counters close only after 30 days without a new instance; escalation ladder on recurrence. | rsi-and-iteration.md |
| F14 | Weekly optimization metrics: compliance, RSI rate, recurrence rate, attribution-layer distribution, fix closure, data completeness, same-definition week-over-week comparison, root-cause dedupe. | system-weekly-optimization.md |
| F15 | Context-dumbness experiment analysis: per condition × probe means, mean answer length, preregistered prediction checks, bootstrap confidence interval of the smart−dumb difference; offline prompt builder that regenerates the five conditions. No network calls. | PREREGISTRATION, RESULTS, run_experiment.py, results.json |
| F16 | Dose-rate / half-life model: exponential decay fit of a health series, half-life, time-to-threshold projection, relapse intervals between risk episodes. New capability derived from the source's "session half-life" weekly item. | defensive-health, weekly SOP |
| F17 | `init` writes a default config; `demo` builds a synthetic workspace and runs the whole pipeline locally with zero secrets. | — |

## 4. Non-functional requirements

- Single static binary, no runtime, no network, no telemetry.
- Stable exit codes: 0 ok, 1 usage/config error, 2 gate failure / alarm, 3 internal error or rollback.
- JSON output (`--json`) for every command, stable field names.
- UTF-8 safe everywhere (Chinese text, byte budgets measured in UTF-8 bytes).
- Deterministic output ordering.
- Configurable paths and thresholds via `dosimeter.toml`; defaults reproduce the source thresholds.
- Read-only by default; writes only on explicit `--fix`, always with backup and verification.
- Missing evidence is reported as unreviewed (WARN), never as PASS.

## 5. Desensitization requirements

No personal names, internal agent names, internal database names, company
names or domains, internal IPs, tokens, home-directory paths, private
project names, chat ids or private business identifiers in code, docs,
tests, fixtures, examples or git history. Behaviour is kept; private
identifiers become generic, configurable names.

## 6. Out of scope

- Connecting to any agent runtime database. Inputs are exported files.
- Calling LLM APIs. The experiment runner's live calls are replaced by
  offline analysis and prompt generation.
- Publishing. This work stops at a local release candidate for audit.
