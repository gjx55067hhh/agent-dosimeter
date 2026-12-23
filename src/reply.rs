//! Reply-quality sample (F6).

use serde::{Deserialize, Serialize};

pub const SHORT_ACK_MAX: usize = 30;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub ts: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ReplyExport {
    #[serde(default)]
    pub replies: Vec<Reply>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReplyQuality {
    pub sample: usize,
    pub short_ack: usize,
    pub short_ack_rate: f64,
    pub median_len: f64,
    pub mean_len: f64,
    pub failures: Vec<String>,
    pub verdict: &'static str,
}

pub fn reply_quality(replies: &[Reply]) -> Result<ReplyQuality, String> {
    reply_quality_with(replies, 0.15, 80.0)
}

pub fn reply_quality_with(
    replies: &[Reply],
    rate_max: f64,
    median_min: f64,
) -> Result<ReplyQuality, String> {
    let lens: Vec<f64> = replies
        .iter()
        .map(|r| r.text.trim())
        .filter(|t| !t.is_empty())
        .map(|t| t.chars().count() as f64)
        .collect();
    if lens.is_empty() {
        return Err("sample is empty; not reporting green".into());
    }
    let short = lens.iter().filter(|&&n| n <= SHORT_ACK_MAX as f64).count();
    let rate = short as f64 / lens.len() as f64;
    let median = crate::util::median(&lens).unwrap_or(0.0);
    let mean = lens.iter().sum::<f64>() / lens.len() as f64;
    let mut failures = Vec::new();
    if rate > rate_max {
        failures.push(format!(
            "short-ack rate {} > {rate_max}",
            crate::util::round_to(rate, 4)
        ));
    }
    if median < median_min {
        failures.push(format!("median length {median} < {median_min}"));
    }
    let verdict = if failures.is_empty() { "PASS" } else { "FAIL" };
    Ok(ReplyQuality {
        sample: lens.len(),
        short_ack: short,
        short_ack_rate: crate::util::round_to(rate, 4),
        median_len: median,
        mean_len: crate::util::round_to(mean, 1),
        failures,
        verdict,
    })
}
