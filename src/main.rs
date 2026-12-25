//! `agent-dosimeter` command line.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use agent_dosimeter::config::Config;
use agent_dosimeter::inject::GuardMode;

#[derive(Parser)]
#[command(
    name = "agent-dosimeter",
    version,
    about = "Context-health control plane for long-running agents: measure, diagnose, tune, renew."
)]
struct Cli {
    /// Workspace root (default: current directory).
    #[arg(long, global = true, default_value = ".")]
    root: PathBuf,
    /// Explicit config file (default: <root>/dosimeter.toml if present).
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    /// Emit JSON.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Write a default dosimeter.toml into the root.
    Init {
        #[arg(long)]
        force: bool,
    },
    /// Injection slot budget audit over the slots configured in dosimeter.toml
    /// (any number of slots; the built-in 10-slot layout is only the default template).
    Budget,
    /// Injection guard: check (default) or fix by sinking long entries.
    Inject {
        /// Plan only; do not write (default when --fix is absent).
        #[arg(long)]
        check: bool,
        /// Apply sinking writes (conflicts with --check).
        #[arg(long)]
        fix: bool,
        /// Date stamp for archives and backups (YYYY-MM-DD).
        #[arg(long)]
        today: Option<String>,
        /// Extra bytes kept under budget when planning sinks.
        #[arg(long)]
        margin: Option<usize>,
    },
    /// Session dose score for an open-items file.
    Dose {
        /// Open-items / session export file.
        file: PathBuf,
        /// Orchestration-round marker substring.
        #[arg(long)]
        marker: Option<String>,
    },
    /// Context composition score (0-100) from a snapshot JSON.
    Score {
        /// Context snapshot JSON.
        file: PathBuf,
    },
    /// Defensive-health verdicts from a JSON file of session aggregates.
    Health {
        /// Session aggregates JSON.
        file: PathBuf,
    },
    /// Reply-quality sample.
    ReplyQuality {
        #[arg(long)]
        export: PathBuf,
    },
    /// Skill true-read audit.
    SkillReads {
        #[arg(long)]
        export: Option<PathBuf>,
        #[arg(long)]
        skills_dir: Option<PathBuf>,
        #[arg(long)]
        strict: bool,
    },
    /// Dispatch usage metrics.
    Usage {
        #[arg(long)]
        ledger: Option<PathBuf>,
        #[arg(long, default_value_t = 50)]
        last: usize,
        #[arg(long)]
        inflight: bool,
        #[arg(long)]
        now: Option<String>,
    },
    /// Shift-left aggregate audit (nine checks).
    ShiftLeft {
        #[arg(long)]
        now: Option<String>,
    },
    /// Nightly reconciliation (read-only unless --fix).
    Nightly {
        /// Apply low-risk whitelist fixes and append history.
        #[arg(long)]
        fix: bool,
        /// Reconciliation date (YYYY-MM-DD).
        #[arg(long)]
        today: Option<String>,
        /// Comma-separated active session labels.
        #[arg(long, default_value = "")]
        active: String,
        /// Soft fuse in seconds; overrun is reported, not killed.
        #[arg(long, default_value_t = 120)]
        max_seconds: u64,
    },
    /// Unified read-only dashboard.
    Dashboard {
        /// Optional path for a static HTML report.
        #[arg(long)]
        html: Option<PathBuf>,
        /// Restrict output to these check names (comma-separated).
        #[arg(long, value_name = "a,b")]
        only: Option<String>,
        /// Date used for slim-candidate ages (YYYY-MM-DD).
        #[arg(long)]
        today: Option<String>,
    },
    /// Four-gate ledger check.
    Gates {
        /// Gate ledger JSON (rules + turns).
        file: PathBuf,
    },
    /// RSI ledger metrics.
    Rsi {
        /// RSI events JSON or JSONL.
        file: PathBuf,
        /// As-of date for the 30-day closure rule (YYYY-MM-DD).
        #[arg(long)]
        today: Option<String>,
    },
    /// Weekly optimization metrics.
    Weekly {
        /// Weekly events JSON ({events, expected_uploads, ...}).
        file: PathBuf,
    },
    /// Context-dumbness experiment tools.
    Experiment {
        #[command(subcommand)]
        cmd: ExpCmd,
    },
    /// Dose-rate / half-life fit of a health series.
    Halflife {
        /// Health series JSON.
        file: PathBuf,
        /// Relapse threshold for interval detection.
        #[arg(long)]
        threshold: Option<f64>,
    },
    /// Local interactive workbench (loopback only, read-only, zero network).
    Serve {
        /// Bind address; must be a loopback address.
        #[arg(long, default_value = "127.0.0.1")]
        bind: String,
        /// TCP port; 0 asks the OS for an ephemeral port.
        #[arg(long, default_value_t = 8765)]
        port: u16,
    },
    /// One-click session IQ: 0-100 context-health score, band, deductions and fixes.
    ///
    /// Reads a native snapshot / health JSON, a JSON or JSONL message transcript
    /// (Claude Code, Codex, OpenCode, OpenClaw, OpenAI/Anthropic chat), or a
    /// Markdown/text transcript. Use FILE, - for stdin, or --demo. Read-only.
    Iq {
        /// Session file, or - for stdin. Omit when using --demo.
        file: Option<PathBuf>,
        /// Built-in synthetic sample: degraded (default) or clean.
        #[arg(long, value_name = "SAMPLE", num_args = 0..=1, default_missing_value = "degraded", conflicts_with = "file")]
        demo: Option<String>,
        /// Reference context window size in characters.
        #[arg(long, default_value_t = agent_dosimeter::iq::DEFAULT_WINDOW_CHARS)]
        window_chars: usize,
        /// Exit 1 unless the band is healthy (without --strict a readout exits 0).
        #[arg(long)]
        strict: bool,
    },
    /// Build a synthetic demo workspace and run the pipeline.
    Demo {
        /// Output directory for the synthetic workspace.
        #[arg(long, default_value = "dosimeter-demo")]
        out: PathBuf,
    },
}

#[derive(Subcommand)]
enum ExpCmd {
    /// Analyze exported experiment results.
    Analyze {
        file: PathBuf,
        #[arg(long, default_value_t = 5000)]
        bootstrap: usize,
        #[arg(long, default_value_t = 42)]
        seed: u64,
    },
    /// Build the prompt messages for one condition offline.
    Prompts {
        #[arg(long)]
        condition: String,
        #[arg(long)]
        probe: Option<String>,
    },
}

fn today_str() -> String {
    chrono::Local::now()
        .date_naive()
        .format("%Y-%m-%d")
        .to_string()
}

/// Relative input paths resolve against the workspace root unless they exist
/// relative to the current directory.
fn resolve(root: &Path, p: &Path) -> PathBuf {
    if p.is_absolute() || p.exists() {
        p.to_path_buf()
    } else {
        root.join(p)
    }
}

fn read_json<T: serde::de::DeserializeOwned>(p: &Path) -> Result<T, String> {
    let t = fs::read_to_string(p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
    serde_json::from_str(&t).map_err(|e| format!("invalid JSON in {}: {e}", p.display()))
}

fn print_json<T: serde::Serialize>(v: &T) {
    println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
}

fn now_arg(s: &Option<String>, off: i32) -> Result<i64, String> {
    match s {
        Some(v) => {
            agent_dosimeter::util::parse_ts(v, off).ok_or_else(|| format!("invalid --now {v:?}"))
        }
        None => Ok(agent_dosimeter::util::now_unix()),
    }
}

fn run(cli: Cli) -> Result<i32, String> {
    let root = cli.root.clone();
    let json = cli.json;
    if let Cmd::Init { force } = &cli.cmd {
        let p = root.join("dosimeter.toml");
        if p.exists() && !force {
            return Err(format!("{} exists (use --force to overwrite)", p.display()));
        }
        fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        fs::write(&p, Config::default().to_toml()).map_err(|e| e.to_string())?;
        println!("wrote {}", p.display());
        return Ok(0);
    }
    if let Cmd::Demo { out } = &cli.cmd {
        return demo(out);
    }
    let cfg = Config::load(&root, cli.config.as_deref())?;
    let off = cfg.thresholds.naive_utc_offset_minutes;
    if let Cmd::Serve { bind, port } = &cli.cmd {
        agent_dosimeter::workbench::serve(&root, &cfg, bind, *port)?;
        return Ok(0);
    }
    if let Cmd::Iq {
        file,
        demo,
        window_chars,
        strict,
    } = &cli.cmd
    {
        return run_iq(
            &root,
            file.as_deref(),
            demo.as_deref(),
            *window_chars,
            *strict,
            json,
        );
    }
    match cli.cmd {
        Cmd::Init { .. } | Cmd::Demo { .. } | Cmd::Serve { .. } | Cmd::Iq { .. } => unreachable!(),
        Cmd::Budget => {
            let r =
                agent_dosimeter::budget::budget_audit(&root, &cfg).map_err(|e| e.to_string())?;
            if json {
                print_json(&r);
            } else {
                for s in &r.slots {
                    println!(
                        "{:<8} {:<10} {:>8} / {} B",
                        s.status,
                        s.name,
                        s.bytes.map(|b| b.to_string()).unwrap_or_else(|| "-".into()),
                        s.budget_bytes
                    );
                }
                println!(
                    "{} total={}B budget={}B {}",
                    r.status,
                    r.total_bytes,
                    r.total_budget_bytes,
                    r.problems.join("; ")
                );
            }
            Ok(if r.status == "FAIL" { 2 } else { 0 })
        }
        Cmd::Inject {
            check,
            fix,
            today,
            margin,
        } => {
            if check && fix {
                return Err("inject: --check and --fix conflict; pass only one".into());
            }
            let mode = if fix {
                GuardMode::Fix
            } else {
                GuardMode::Check
            };
            let today = today.unwrap_or_else(today_str);
            let r = agent_dosimeter::inject::guard(
                &root,
                &cfg,
                mode,
                &today,
                margin.unwrap_or(cfg.thresholds.inject_margin_bytes),
            )?;
            if json {
                print_json(&r);
            } else {
                for s in &r.slots {
                    let mut extra = String::new();
                    if let Some(p) = s.projected {
                        extra.push_str(&format!(
                            " projected={p} sink={}",
                            s.sink_count.unwrap_or(0)
                        ));
                    }
                    if let Some(a) = s.bytes_after {
                        extra.push_str(&format!(" ->{a}B"));
                    }
                    if let Some(e) = &s.error {
                        extra.push_str(&format!(" {e}"));
                    }
                    println!(
                        "{:<14} {:<10} bytes={} budget={}{}",
                        s.status.to_uppercase(),
                        s.slot,
                        s.bytes,
                        s.budget,
                        extra
                    );
                }
            }
            Ok(r.exit_code())
        }
        Cmd::Dose { file, marker } => {
            let file = resolve(&root, &file);
            let text = fs::read_to_string(&file)
                .map_err(|e| format!("cannot read {}: {e}", file.display()))?;
            let m = marker.unwrap_or_else(|| cfg.thresholds.dose_marker.clone());
            let r = agent_dosimeter::dose::dose_check_with(
                &text,
                &m,
                cfg.thresholds.dose_warn,
                cfg.thresholds.dose_renew,
            );
            if json {
                print_json(&r);
            } else {
                println!(
                    "bytes={} lines={} hash_generations={} orchestration_entries={} dose_score={} verdict={:?}",
                    r.bytes,
                    r.lines,
                    r.hash_generations,
                    r.orchestration_entries,
                    r.dose_score,
                    r.verdict
                );
            }
            Ok(
                if r.verdict == agent_dosimeter::dose::DoseVerdict::ProposeRenewal {
                    2
                } else {
                    0
                },
            )
        }
        Cmd::Score { file } => {
            let file = resolve(&root, &file);
            let snap: agent_dosimeter::score::ContextSnapshot = read_json(&file)?;
            let r = agent_dosimeter::score::composition_score(&snap)?;
            if json {
                print_json(&r);
            } else {
                println!(
                    "session={} score={} band={:?} window_chars={} live_chars={}",
                    r.session.clone().unwrap_or_default(),
                    r.score,
                    r.band,
                    r.window_chars,
                    r.live_chars
                );
                for d in &r.dimensions {
                    println!(
                        "  {:<24} value={:<12.4} points={:.2}/{}",
                        d.name, d.value, d.points, d.max_points
                    );
                }
            }
            Ok(0)
        }
        Cmd::Health { file } => {
            let file = resolve(&root, &file);
            #[derive(serde::Deserialize)]
            #[serde(untagged)]
            enum In {
                Many {
                    sessions: Vec<agent_dosimeter::health::HealthInput>,
                },
                List(Vec<agent_dosimeter::health::HealthInput>),
                One(agent_dosimeter::health::HealthInput),
            }
            let input: In = read_json(&file)?;
            let list = match input {
                In::Many { sessions } => sessions,
                In::List(v) => v,
                In::One(o) => vec![o],
            };
            if list.is_empty() {
                return Err("no sessions in input".into());
            }
            let reports: Vec<_> = list
                .iter()
                .map(agent_dosimeter::health::defensive_health)
                .collect();
            if json {
                print_json(&reports);
            } else {
                for r in &reports {
                    println!(
                        "{:<16} {:<14} {}",
                        r.session,
                        format!("{:?}", r.verdict),
                        r.signals.join("; ")
                    );
                }
            }
            Ok(
                if reports
                    .iter()
                    .any(|r| r.verdict == agent_dosimeter::health::HealthVerdict::DefensiveRisk)
                {
                    2
                } else {
                    0
                },
            )
        }
        Cmd::ReplyQuality { export } => {
            let export = resolve(&root, &export);
            if !export.is_file() {
                eprintln!("FAIL: export {} missing", export.display());
                return Ok(2);
            }
            let data: agent_dosimeter::reply::ReplyExport = read_json(&export)?;
            match agent_dosimeter::reply::reply_quality_with(
                &data.replies,
                cfg.thresholds.short_ack_rate_max,
                cfg.thresholds.median_len_min,
            ) {
                Ok(r) => {
                    if json {
                        print_json(&r);
                    } else {
                        println!(
                            "sample={} short_ack={} short_ack_rate={} median_len={} mean_len={} verdict={}{}",
                            r.sample,
                            r.short_ack,
                            r.short_ack_rate,
                            r.median_len,
                            r.mean_len,
                            r.verdict,
                            if r.failures.is_empty() {
                                String::new()
                            } else {
                                format!(": {}", r.failures.join("; "))
                            }
                        );
                    }
                    Ok(if r.failures.is_empty() { 0 } else { 2 })
                }
                Err(e) => {
                    eprintln!("FAIL: {e}");
                    Ok(2)
                }
            }
        }
        Cmd::SkillReads {
            export,
            skills_dir,
            strict,
        } => {
            let export = export
                .map(|p| resolve(&root, &p))
                .unwrap_or_else(|| root.join(&cfg.paths.skill_reads_export));
            let skills_dir = skills_dir
                .map(|p| resolve(&root, &p))
                .unwrap_or_else(|| root.join(&cfg.paths.skills_dir));
            let o = agent_dosimeter::skills::SkillReadOptions {
                key_skills: cfg.key_skills.clone(),
                max_age_days: cfg.thresholds.export_stale_days,
                now: None,
            };
            let r = agent_dosimeter::skills::skill_true_read(&export, &skills_dir, &o)
                .map_err(|e| e.to_string())?;
            if json {
                print_json(&r);
            } else if r.status == "WARN" {
                println!(
                    "[WARN] skill true-read: {} (skills={})",
                    r.reason.clone().unwrap_or_default(),
                    r.total_skills
                );
            } else {
                println!(
                    "[{}] skill true-read: total={} zero={} key_zero={:?}",
                    r.status, r.total_skills, r.zero_count, r.key_zero
                );
                if !r.zero.is_empty() {
                    println!("zero-read: {}", r.zero.join(", "));
                }
                if !r.unknown_in_export.is_empty() {
                    println!("unknown in export: {}", r.unknown_in_export.join(", "));
                }
            }
            Ok(if r.status == "FAIL" || (r.status == "WARN" && strict) {
                2
            } else {
                0
            })
        }
        Cmd::Usage {
            ledger,
            last,
            inflight,
            now,
        } => {
            let p = ledger
                .map(|p| resolve(&root, &p))
                .unwrap_or_else(|| root.join(&cfg.paths.ledger));
            let rows = match agent_dosimeter::audit::load_ledger(&p) {
                Some((r, bad)) => {
                    if bad > 0 {
                        eprintln!("warning: {bad} malformed ledger lines skipped");
                    }
                    r
                }
                None => Vec::new(),
            };
            let now = now_arg(&now, off)?;
            let r = agent_dosimeter::usage::usage_metrics_tz(
                &rows,
                last,
                &cfg.wip,
                Some(now),
                off,
                cfg.thresholds.non_subagent_pass_pct,
            );
            if json {
                if inflight {
                    print_json(
                        &serde_json::json!({"inflight": r.inflight, "wip": r.wip, "cycle": r.cycle}),
                    );
                } else {
                    print_json(&r);
                }
            } else {
                println!(
                    "{} items={} recent_non_subagent={}/{} ({}) pools={:?} inflight={} cycle_median_min={}",
                    r.status,
                    r.ledger_items,
                    r.recent.non_subagent,
                    r.recent.n,
                    r.recent
                        .non_subagent_pct
                        .map(|p| format!("{p}%"))
                        .unwrap_or_else(|| "n/a".into()),
                    r.recent.pools,
                    r.inflight.len(),
                    r.cycle
                        .median_min
                        .map(|m| m.to_string())
                        .unwrap_or_else(|| "n/a".into())
                );
                for f in &r.inflight {
                    println!(
                        "  inflight {} [{}] age_min={} {}",
                        f.id.clone().unwrap_or_default(),
                        f.pool.clone().unwrap_or_default(),
                        f.age_min
                            .map(|a| a.to_string())
                            .unwrap_or_else(|| "?".into()),
                        f.title.clone().unwrap_or_default()
                    );
                }
            }
            Ok(0)
        }
        Cmd::ShiftLeft { now } => {
            let now = now_arg(&now, off)?;
            let r = agent_dosimeter::audit::shift_left(&root, &cfg, now);
            if json {
                print_json(&r);
            } else {
                for c in &r.checks {
                    println!("[{}] {}: {}", c.status, c.check, c.detail);
                }
                println!(
                    "SHIFT-LEFT {}",
                    if r.failed.is_empty() {
                        "OK".to_string()
                    } else {
                        format!("FAIL {}", r.failed.join(","))
                    }
                );
            }
            Ok(if r.failed.is_empty() { 0 } else { 2 })
        }
        Cmd::Nightly {
            fix,
            today,
            active,
            max_seconds,
        } => {
            let o = agent_dosimeter::nightly::NightlyOptions {
                today: today.unwrap_or_else(today_str),
                fix,
                active: active
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect(),
                max_seconds: max_seconds as f64,
                now: None,
            };
            let r = agent_dosimeter::nightly::nightly(&root, &cfg, &o)?;
            if json {
                print_json(&r);
            } else {
                println!(
                    "nightly {} diffs {} (prev {:?}) high {} low {} fixed {}",
                    r.date,
                    r.diff_count,
                    r.prev_diff_count,
                    r.high.len(),
                    r.low.len(),
                    r.fixed.len()
                );
                for x in &r.high {
                    println!("HIGH {x}");
                }
                for x in &r.low {
                    println!("LOW  {x}");
                }
                for x in &r.fixed {
                    println!("FIX  {x}");
                }
            }
            Ok(r.exit_code)
        }
        Cmd::Dashboard { html, only, today } => {
            let today = today.unwrap_or_else(today_str);
            let mut r = agent_dosimeter::dashboard::dashboard(
                &root,
                &cfg,
                agent_dosimeter::util::now_unix(),
                &today,
            )?;
            if let Some(only) = only {
                let want: std::collections::BTreeSet<String> = only
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                if !want.is_empty() {
                    r.checks.retain(|c| want.contains(&c.check));
                    r.counts = Default::default();
                    for c in &r.checks {
                        *r.counts
                            .entry(match c.status.as_str() {
                                "PASS" => "PASS",
                                "WARN" => "WARN",
                                "FAIL" => "FAIL",
                                _ => "OTHER",
                            })
                            .or_default() += 1;
                    }
                    r.exit_code = if r.checks.iter().any(|c| c.status == "FAIL") {
                        2
                    } else {
                        0
                    };
                }
            }
            if let Some(p) = html {
                let p = if p.is_absolute() { p } else { root.join(&p) };
                let p = p.as_path();
                agent_dosimeter::util::ensure_inside(&root, p).map_err(|e| e.to_string())?;
                agent_dosimeter::util::atomic_write(
                    p,
                    agent_dosimeter::dashboard::render_html(&r, "Agent Dosimeter").as_bytes(),
                )
                .map_err(|e| e.to_string())?;
                eprintln!("wrote {}", p.display());
            }
            if json {
                print_json(&r);
            } else {
                for c in &r.checks {
                    println!(
                        "{:<8} {}: {}",
                        c.status,
                        c.check,
                        c.detail.chars().take(160).collect::<String>()
                    );
                }
                println!(
                    "summary {:?}; slim candidates {} {:?}",
                    r.counts,
                    r.slim_candidates.len(),
                    r.slim_by_kind
                );
            }
            Ok(r.exit_code)
        }
        Cmd::Gates { file } => {
            let file = resolve(&root, &file);
            let l: agent_dosimeter::gates::GateLedger = read_json(&file)?;
            let r = agent_dosimeter::gates::check_gates(&l);
            if json {
                print_json(&r);
            } else {
                for v in &r.violations {
                    println!(
                        "FAIL turn={} gate={} rule={} {}",
                        v.turn, v.gate, v.rule, v.detail
                    );
                }
                if !r.unenforced_rules.is_empty() {
                    println!(
                        "unenforced (prose-only) rules: {}",
                        r.unenforced_rules.join(", ")
                    );
                }
                if let Some(u) = r.unreviewed {
                    println!("unreviewed: {u}");
                }
                println!(
                    "GATES {} turns={} violations={}",
                    r.status,
                    r.turns,
                    r.violations.len()
                );
            }
            Ok(match r.status {
                "FAIL" => 2,
                "WARN" => 1,
                _ => 0,
            })
        }
        Cmd::Rsi { file, today } => {
            let file = resolve(&root, &file);
            let (events, bad) = if file.extension().map(|e| e == "jsonl").unwrap_or(false) {
                agent_dosimeter::util::read_jsonl::<agent_dosimeter::rsi::RsiEvent>(&file)
                    .map_err(|e| e.to_string())?
            } else {
                (read_json::<Vec<agent_dosimeter::rsi::RsiEvent>>(&file)?, 0)
            };
            if bad > 0 {
                eprintln!("warning: {bad} malformed lines skipped");
            }
            if events.is_empty() {
                if json {
                    println!("{{\"status\":\"WARN\",\"unreviewed\":\"no RSI evidence\"}}");
                } else {
                    println!("unreviewed: no RSI evidence (empty or all-malformed input)");
                }
                return Ok(1);
            }
            let r = agent_dosimeter::rsi::rsi_metrics(&events, &today.unwrap_or_else(today_str));
            if json {
                print_json(&r);
            } else {
                println!(
                    "events={} complete_loops={} persisted_rate={} correct_layer_rate={} growth={} recurrences={} repeated_instructions={}",
                    r.events,
                    r.complete_loops,
                    r.persisted_rate,
                    r.correct_layer_rate,
                    r.growth,
                    r.recurrences.len(),
                    r.repeated_instructions
                );
                for c in &r.counters {
                    println!(
                        "  class {} instances={} last_seen={} quiet={}d closable={}",
                        c.class, c.instances, c.last_seen, c.days_quiet, c.closable
                    );
                }
            }
            Ok(if r.recurrences.is_empty() { 0 } else { 2 })
        }
        Cmd::Weekly { file } => {
            let file = resolve(&root, &file);
            #[derive(serde::Deserialize)]
            struct W {
                #[serde(default)]
                events: Vec<agent_dosimeter::weekly::WeeklyEvent>,
                #[serde(default)]
                previous: Option<Vec<agent_dosimeter::weekly::WeeklyEvent>>,
                #[serde(default)]
                expected_uploads: u64,
                #[serde(default)]
                received_uploads: u64,
            }
            let w: W = read_json(&file)?;
            let r = agent_dosimeter::weekly::weekly_metrics(
                &w.events,
                w.expected_uploads,
                w.received_uploads,
                w.previous.as_deref(),
            );
            let incomplete = w.events.is_empty()
                && w.expected_uploads == 0
                && w.received_uploads == 0
                && w.previous.as_ref().map(|p| p.is_empty()).unwrap_or(true);
            if json {
                print_json(&r);
            } else {
                for s in &r.surfaces {
                    println!(
                        "{:<12} opp={} compliance={:?} rsi={} causes={} closure={:?} delta={:?} sample_ok={}",
                        s.surface,
                        s.opportunities,
                        s.compliance_rate,
                        s.rsi_instances,
                        s.distinct_root_causes,
                        s.fix_closure_rate,
                        s.compliance_delta,
                        s.sample_sufficient
                    );
                }
                if incomplete {
                    println!("unreviewed: no weekly evidence (empty input)");
                }
                println!(
                    "data_completeness={:?} unreviewed={:?}",
                    r.data_completeness, r.unreviewed_surfaces
                );
            }
            Ok(if incomplete { 1 } else { 0 })
        }
        Cmd::Experiment { cmd } => match cmd {
            ExpCmd::Analyze {
                file,
                bootstrap,
                seed,
            } => {
                let file = resolve(&root, &file);
                let rows: Vec<agent_dosimeter::experiment::ResultRow> = read_json(&file)?;
                let r = agent_dosimeter::experiment::analyze(&rows, bootstrap, seed);
                if json {
                    print_json(&r);
                } else {
                    println!("rows={} scored={}", r.rows, r.scored_rows);
                    for c in &r.conditions {
                        println!(
                            "{:<10} n={:<3} mean={:?} answer_chars={:?} context_chars={:?}",
                            c.condition,
                            c.n,
                            c.overall_mean,
                            c.mean_answer_chars,
                            c.mean_context_chars
                        );
                    }
                    if let Some(ci) = &r.smart_minus_dumb {
                        println!(
                            "smart-dumb = {} (95% bootstrap CI {}..{}, n={})",
                            ci.diff, ci.ci_low, ci.ci_high, ci.iterations
                        );
                    }
                    for p in &r.predictions {
                        println!(
                            "prediction {} evaluable={} supported={:?}: {}",
                            p.id, p.evaluable, p.supported, p.observed
                        );
                    }
                }
                Ok(0)
            }
            ExpCmd::Prompts { condition, probe } => {
                let m = agent_dosimeter::experiment::build_condition(&condition, probe.as_deref())?;
                print_json(&m);
                Ok(0)
            }
        },
        Cmd::Halflife { file, threshold } => {
            let file = resolve(&root, &file);
            #[derive(serde::Deserialize)]
            #[serde(untagged)]
            enum H {
                Obj {
                    samples: Vec<agent_dosimeter::halflife::Sample>,
                    #[serde(default)]
                    flags: Vec<(f64, bool)>,
                },
                List(Vec<agent_dosimeter::halflife::Sample>),
            }
            let h: H = read_json(&file)?;
            let (samples, flags) = match h {
                H::Obj { samples, flags } => (samples, flags),
                H::List(s) => (s, vec![]),
            };
            let fit = agent_dosimeter::halflife::fit_half_life(&samples, threshold)?;
            let rel = agent_dosimeter::halflife::relapse_intervals(&flags);
            let out = serde_json::json!({"fit": fit, "relapse_intervals_hours": rel, "median_relapse_hours": agent_dosimeter::util::median(&rel)});
            if json {
                print_json(&out);
            } else {
                println!(
                    "n={} trend={} half_life_hours={:?} doubling_hours={:?} r2={:.4} hours_to_threshold={:?}",
                    fit.n,
                    fit.trend,
                    fit.half_life_hours,
                    fit.doubling_hours,
                    fit.r_squared,
                    fit.hours_to_threshold
                );
            }
            Ok(0)
        }
    }
}

fn demo(out: &Path) -> Result<i32, String> {
    agent_dosimeter::demo::build_workspace(out).map_err(|e| format!("cannot build demo: {e}"))?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let root = out.to_string_lossy().to_string();
    let steps: Vec<Vec<String>> = vec![
        vec!["budget".into()],
        vec![
            "inject".into(),
            "--check".into(),
            "--today".into(),
            "2026-12-22".into(),
        ],
        vec!["dose".into(), "inputs/open-items.md".into()],
        vec!["score".into(), "inputs/context-clean.json".into()],
        vec!["score".into(), "inputs/context-noisy.json".into()],
        vec!["health".into(), "inputs/health.json".into()],
        vec![
            "reply-quality".into(),
            "--export".into(),
            "inputs/replies.json".into(),
        ],
        vec!["skill-reads".into()],
        vec!["usage".into()],
        vec!["shift-left".into()],
        vec!["nightly".into(), "--today".into(), "2026-12-22".into()],
        vec!["gates".into(), "inputs/gates.json".into()],
        vec![
            "rsi".into(),
            "inputs/rsi.jsonl".into(),
            "--today".into(),
            "2026-12-22".into(),
        ],
        vec!["weekly".into(), "inputs/weekly.json".into()],
        vec!["halflife".into(), "inputs/halflife.json".into()],
        vec![
            "inject".into(),
            "--fix".into(),
            "--today".into(),
            "2026-12-22".into(),
        ],
        vec!["budget".into()],
        vec![
            "dashboard".into(),
            "--html".into(),
            "report.html".into(),
            "--today".into(),
            "2026-12-22".into(),
        ],
    ];
    let mut log = String::new();
    for s in steps {
        let o = std::process::Command::new(&exe)
            .arg("--root")
            .arg(&root)
            .args(&s)
            .output()
            .map_err(|e| e.to_string())?;
        let block = format!(
            "$ agent-dosimeter --root <demo> {}\n{}{}[exit {}]\n\n",
            s.join(" "),
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr),
            o.status.code().unwrap_or(-1)
        );
        print!("{block}");
        log.push_str(&block);
    }
    fs::write(out.join("demo-output.txt"), log).map_err(|e| e.to_string())?;
    println!("demo workspace: {} (report: report.html)", out.display());
    Ok(0)
}

fn run_iq(
    root: &Path,
    file: Option<&Path>,
    demo: Option<&str>,
    window_chars: usize,
    strict: bool,
    json: bool,
) -> Result<i32, String> {
    use std::io::Read;
    if window_chars == 0 {
        return Err("--window-chars must be greater than 0".into());
    }
    let report = if let Some(sample) = demo {
        agent_dosimeter::iq::demo(sample, window_chars)?
    } else {
        let Some(file) = file else {
            return Err("iq needs a session FILE, - for stdin, or --demo".into());
        };
        let (text, source) = if file.as_os_str() == "-" {
            let mut buf = Vec::new();
            std::io::stdin()
                .read_to_end(&mut buf)
                .map_err(|e| format!("cannot read stdin: {e}"))?;
            (
                String::from_utf8(buf).map_err(|_| "stdin is not valid UTF-8".to_string())?,
                "stdin".to_string(),
            )
        } else {
            let p = resolve(root, file);
            let bytes = fs::read(&p).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
            (
                String::from_utf8(bytes)
                    .map_err(|_| format!("{} is not valid UTF-8", file.display()))?,
                file.display().to_string(),
            )
        };
        agent_dosimeter::iq::analyze(&text, &source, window_chars)
            .map_err(|e| format!("{}: {e}", source))?
    };
    if json {
        print_json(&report);
    } else {
        print!("{}", agent_dosimeter::iq::render(&report));
    }
    Ok(if strict && !agent_dosimeter::iq::is_healthy(report.band) {
        1
    } else {
        0
    })
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => ExitCode::from(code as u8),
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}
