//! Agent Dosimeter: a context-health control plane for long-running agents.
//!
//! Measure, diagnose, tune and renew the context supply chain:
//! injection budgets, session dose, composition score, defensive health,
//! reply quality, skill true-reads, dispatch usage, shift-left audits,
//! nightly reconciliation, four-gate ledgers, RSI and weekly metrics,
//! experiment analysis and a dose half-life model.

#![forbid(unsafe_code)]

pub mod audit;
pub mod budget;
pub mod config;
pub mod dashboard;
pub mod demo;
pub mod dose;
pub mod experiment;
pub mod gates;
pub mod halflife;
pub mod health;
pub mod inject;
pub mod iq;
pub mod nightly;
pub mod reply;
pub mod rsi;
pub mod score;
pub mod skills;
pub mod usage;
pub mod util;
pub mod weekly;
pub mod workbench;
