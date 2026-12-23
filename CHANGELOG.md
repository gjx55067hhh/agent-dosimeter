# Changelog

## 0.1.0 (local audit-fix candidate)

### Fixed (independent audit must-fix)

- `gates`: missing turn evidence is WARN "unreviewed" with exit 1, never PASS.
- `nightly`: history is appended only with `--fix`; default mode writes nothing.
- Python parity test is `#[ignore]` by default (no longer counts as passed when skipped).
- Config path validation covers `sink_archive`, all `paths.*`, and
  `nightly_injection`; writes refuse symlink escapes outside the workspace root.
- New `serve` command: loopback-only interactive workbench covering score,
  health, gates, RSI, weekly, half-life, dashboard, history, budget, shift-left
  and usage. Workspace remains read-only from the UI.

### Changed (audit suggestions)

- Empty weekly / RSI inputs exit nonzero as unreviewed.
- `inject --check --fix` together is a usage error.
- Injection guard normalizes CRLF to LF (matches the Python source).
- Unknown composition-score entry kinds are rejected.
- `dashboard --only a,b` is implemented.
- Clap help text added on subcommand arguments.
- README / README.zh-CN disclose reconstructed score, missing stronger-model
  rows, no Python bindings, and the unported nightly watchdog.
- Removed unused `libc_geteuid` helper from tests.
- `Cargo.toml` still omits `repository` / `homepage` until a public URL is set.

## 0.1.0 (follow-up before re-audit)

- Removed the literal scan terms from the desensitization section of
  `FINAL_RELEASE_SPEC.md`; it now reports the result without naming them.
- Added in-process tests for the workbench router, HTTP error paths, request
  limits, concurrency and read-only behaviour. Spawned `serve` processes stop
  normally when the file named by `AGENT_DOSIMETER_SERVE_STOP_FILE` appears,
  so instrumented builds write their coverage profile. Line coverage is
  90.85% (4368/4808); `src/workbench.rs` is 96.62%.
- The workbench page no longer writes the workspace root into the page with
  `innerHTML`; the meta line is built with `textContent`.
- A workspace that still uses the previous default key-skill name keeps the
  same `skill-reads` verdict: when the key list contains `model-catalog`,
  the previous name is treated as a key skill too.
- Regenerated `evidence/demo-outputs` with the current binary. Default
  `nightly` no longer writes history, so the stale
  `metrics/dosimeter-history.jsonl` is gone. Added a test that compares the
  committed demo outputs with a fresh demo run.
- Fixed a broken image tag in `README.md` and added the workbench preview to
  both READMEs.
- Updated the verification numbers in `FINAL_RELEASE_SPEC.md`; pre-fix
  measurements are labelled as such.

## 0.1.0 (Host-header follow-up)

- `serve` now requires exactly one `Host` header naming `127.0.0.1`, `localhost`
  or `[::1]` (optional port, case-insensitive). Other, missing or duplicate Host
  headers get 403, which closes DNS rebinding.
- Cross-site POST requests (foreign `Origin`, or `Sec-Fetch-Site` other than
  `same-origin` / `none`) get 403. POST routes analyse the body in memory only.
- Added `tests/host_guard.rs`.
- Replaced local checkout paths in committed evidence logs with relative paths.

## 0.1.0 (package follow-up)

- `Cargo.toml` `include` now ships `evidence/demo-outputs/**`, `FINAL_RELEASE_SPEC.md`,
  `CHANGELOG.md` and `assets/**`, so `cargo test --locked` passes inside the packaged crate.
  Added `tests/package_include.rs`, which fails when these are missing.
- Documented that the CLI `halflife` input format differs from the workbench
  `POST /api/halflife` body.
- `repository` / `homepage` stay unset: no public URL is stated in the repo docs.
