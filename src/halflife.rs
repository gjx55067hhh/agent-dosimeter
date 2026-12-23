//! Dose-rate / half-life model (F16).
//!
//! Fits ln(value) = a + b t by least squares. b < 0 means decay with
//! half-life ln 2 / -b; b > 0 means growth with doubling time ln 2 / b.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub t_hours: f64,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Fit {
    pub n: usize,
    pub slope_per_hour: f64,
    pub intercept: f64,
    pub r_squared: f64,
    pub half_life_hours: Option<f64>,
    pub doubling_hours: Option<f64>,
    pub trend: &'static str,
    pub hours_to_threshold: Option<f64>,
    pub threshold: Option<f64>,
}

pub fn fit_half_life(samples: &[Sample], threshold: Option<f64>) -> Result<Fit, String> {
    if samples.len() < 3 {
        return Err("need at least 3 samples".into());
    }
    for s in samples {
        if s.value <= 0.0 || s.value.is_nan() || !s.value.is_finite() || !s.t_hours.is_finite() {
            return Err(format!(
                "values must be positive and finite (got {} at t={})",
                s.value, s.t_hours
            ));
        }
    }
    let n = samples.len() as f64;
    let xs: Vec<f64> = samples.iter().map(|s| s.t_hours).collect();
    let ys: Vec<f64> = samples.iter().map(|s| s.value.ln()).collect();
    let mx = xs.iter().sum::<f64>() / n;
    let my = ys.iter().sum::<f64>() / n;
    let sxx: f64 = xs.iter().map(|x| (x - mx).powi(2)).sum();
    if sxx == 0.0 {
        return Err("all samples share the same time".into());
    }
    let sxy: f64 = xs.iter().zip(&ys).map(|(x, y)| (x - mx) * (y - my)).sum();
    let b = sxy / sxx;
    let a = my - b * mx;
    let ss_tot: f64 = ys.iter().map(|y| (y - my).powi(2)).sum();
    let ss_res: f64 = xs
        .iter()
        .zip(&ys)
        .map(|(x, y)| (y - (a + b * x)).powi(2))
        .sum();
    let r2 = if ss_tot == 0.0 {
        1.0
    } else {
        1.0 - ss_res / ss_tot
    };
    let ln2 = std::f64::consts::LN_2;
    let (half, dbl, trend) = if b < -1e-12 {
        (Some(ln2 / -b), None, "decaying")
    } else if b > 1e-12 {
        (None, Some(ln2 / b), "growing")
    } else {
        (None, None, "flat")
    };
    let mut hours_to = None;
    if let Some(th) = threshold {
        if th > 0.0 && b.abs() > 1e-12 {
            let t_cross = (th.ln() - a) / b;
            let t_last = xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            let last_val = (a + b * t_last).exp();
            let approaching = (b > 0.0 && th > last_val) || (b < 0.0 && th < last_val);
            if approaching {
                hours_to = Some(crate::util::round_to(t_cross - t_last, 4));
            }
        }
    }
    Ok(Fit {
        n: samples.len(),
        slope_per_hour: b,
        intercept: a,
        r_squared: r2,
        half_life_hours: half,
        doubling_hours: dbl,
        trend,
        hours_to_threshold: hours_to,
        threshold,
    })
}

/// Intervals between the starts of consecutive risk episodes.
pub fn relapse_intervals(flags: &[(f64, bool)]) -> Vec<f64> {
    let mut starts = Vec::new();
    let mut prev = false;
    for (t, risk) in flags {
        if *risk && !prev {
            starts.push(*t);
        }
        prev = *risk;
    }
    starts.windows(2).map(|w| w[1] - w[0]).collect()
}
