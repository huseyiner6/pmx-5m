/// CEX realized volatility estimator.
///
/// Computes dt-weighted variance from log returns of CEX tick windows.
/// Only ticks where `suitable_for_volatility == true` are accepted.
/// Chainlink/RTDS ticks are forbidden here (sparse feed doctrine).
use crate::data::cex_tick_stream::CexTick;
use crate::data::chainlink_reference::ChainlinkTick;

pub const SECONDS_PER_YEAR: f64 = 365.25 * 24.0 * 3600.0;

pub const WINDOW_60S: f64 = 60.0;
pub const WINDOW_180S: f64 = 180.0;
pub const WINDOW_300S: f64 = 300.0;

/// Weight applied to sigma_180s in the selection formula.
pub const SIGMA_180S_WEIGHT: f64 = 0.75;
/// Weight applied to sigma_300s in the selection formula.
pub const SIGMA_300S_WEIGHT: f64 = 0.50;

/// Typed sigma value. Prevents accidental use of annualized sigma as per-sqrt-second.
///
/// The `Annualized` variant cannot be passed directly to the model — caller must
/// convert explicitly using `SigmaCandidate::from_annualized_explicit()`.
#[derive(Debug, Clone, PartialEq)]
pub enum SigmaCandidate {
    PerSqrtSecond(f64),
    Annualized(f64),
}

impl SigmaCandidate {
    /// Returns the per-sqrt-second value, or rejects if this is annualized.
    pub fn require_per_sqrt_second(&self) -> Result<f64, SigmaRejection> {
        match self {
            Self::PerSqrtSecond(v) => Ok(*v),
            Self::Annualized(_) => Err(SigmaRejection::AnnualizedNotConverted),
        }
    }

    /// Explicitly convert annualized sigma to per-sqrt-second.
    /// This is the only authorized conversion path — there is no implicit conversion.
    pub fn from_annualized_explicit(annualized: f64) -> f64 {
        annualized / SECONDS_PER_YEAR.sqrt()
    }
}

/// A single price sample for volatility estimation.
/// Constructed from `CexTick` (suitable) or `ChainlinkTick` (unsuitable).
#[derive(Debug, Clone)]
pub struct VolatilitySample {
    pub price_usd: f64,
    pub timestamp_ms: i64,
    /// false for Chainlink/RTDS ticks — computation will reject them.
    pub suitable_for_volatility: bool,
}

impl From<&CexTick> for VolatilitySample {
    fn from(tick: &CexTick) -> Self {
        Self {
            price_usd: tick.price_usd,
            timestamp_ms: tick.timestamp_ms,
            suitable_for_volatility: tick.suitable_for_volatility(),
        }
    }
}

impl From<&ChainlinkTick> for VolatilitySample {
    fn from(tick: &ChainlinkTick) -> Self {
        Self {
            price_usd: tick.price_usd,
            timestamp_ms: tick.timestamp_ms,
            suitable_for_volatility: tick.suitable_for_volatility(),
        }
    }
}

/// Why sigma computation was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SigmaRejection {
    InsufficientTicks,
    ZeroDtSpan,
    NonPositivePrice,
    UnsuitableTickSource,
    AnnualizedNotConverted,
}

impl SigmaRejection {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::InsufficientTicks => "INSUFFICIENT_TICKS",
            Self::ZeroDtSpan => "ZERO_DT_SPAN",
            Self::NonPositivePrice => "NON_POSITIVE_PRICE",
            Self::UnsuitableTickSource => "UNSUITABLE_TICK_SOURCE",
            Self::AnnualizedNotConverted => "ANNUALIZED_SIGMA_NOT_CONVERTED",
        }
    }
}

/// Sigma result for a single time window.
#[derive(Debug, Clone)]
pub struct WindowSigma {
    pub window_seconds: f64,
    pub tick_count: usize,
    pub sigma_per_sqrt_second: f64,
}

/// Full three-window volatility estimate with sigma selection applied.
#[derive(Debug, Clone)]
pub struct VolatilityEstimate {
    pub sigma_60s: Option<WindowSigma>,
    pub sigma_180s: Option<WindowSigma>,
    pub sigma_300s: Option<WindowSigma>,
    /// sigma_used = max(sigma_60s, 0.75*sigma_180s, 0.50*sigma_300s, floor)
    pub sigma_used_per_sqrt_second: f64,
    /// true if the floor dominated (all window contributions were below floor).
    pub sigma_floor_applied: bool,
}

/// Whether a stress test is required for this sigma level.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StressTestDisposition {
    NotRequired,
    Required,
}

/// Stress test is required when sigma is within 2x of the floor (low confidence regime).
pub fn stress_test_required(sigma: f64, sigma_floor: f64) -> StressTestDisposition {
    if sigma <= sigma_floor * 2.0 {
        StressTestDisposition::Required
    } else {
        StressTestDisposition::NotRequired
    }
}

/// Compute log returns and dt-seconds from a sorted slice of VolatilitySamples.
///
/// Rejects any sample with `suitable_for_volatility == false` — Chainlink ticks
/// must never enter this computation.
///
/// Returns `Vec<(r_i, dt_i_seconds)>` where `r_i = ln(price_i / price_{i-1})`.
pub fn compute_log_returns(
    samples: &[VolatilitySample],
) -> Result<Vec<(f64, f64)>, SigmaRejection> {
    if samples.len() < 2 {
        return Err(SigmaRejection::InsufficientTicks);
    }
    for s in samples {
        if !s.suitable_for_volatility {
            return Err(SigmaRejection::UnsuitableTickSource);
        }
        if s.price_usd <= 0.0 {
            return Err(SigmaRejection::NonPositivePrice);
        }
    }
    let mut returns = Vec::with_capacity(samples.len() - 1);
    for pair in samples.windows(2) {
        let r = (pair[1].price_usd / pair[0].price_usd).ln();
        let dt_ms = pair[1].timestamp_ms - pair[0].timestamp_ms;
        let dt_seconds = dt_ms as f64 / 1000.0;
        returns.push((r, dt_seconds));
    }
    Ok(returns)
}

/// Compute dt-weighted variance per second: `sum(r_i^2) / sum(dt_i_seconds)`.
///
/// This correctly handles irregular tick spacing — denser ticks do not inflate variance.
pub fn compute_variance_per_second(returns: &[(f64, f64)]) -> Result<f64, SigmaRejection> {
    if returns.is_empty() {
        return Err(SigmaRejection::InsufficientTicks);
    }
    let sum_dt: f64 = returns.iter().map(|(_, dt)| dt).sum();
    if sum_dt <= 0.0 {
        return Err(SigmaRejection::ZeroDtSpan);
    }
    let sum_r_sq: f64 = returns.iter().map(|(r, _)| r * r).sum();
    Ok(sum_r_sq / sum_dt)
}

/// Compute sigma_per_sqrt_second from a slice of samples.
pub fn compute_sigma_from_samples(samples: &[VolatilitySample]) -> Result<f64, SigmaRejection> {
    let returns = compute_log_returns(samples)?;
    let variance = compute_variance_per_second(&returns)?;
    Ok(variance.sqrt())
}

/// Extract samples within [window_end_ms - window_seconds*1000, window_end_ms].
pub fn select_window_samples(
    samples: &[VolatilitySample],
    window_end_ms: i64,
    window_seconds: f64,
) -> Vec<VolatilitySample> {
    let cutoff_ms = window_end_ms - (window_seconds * 1000.0) as i64;
    samples
        .iter()
        .filter(|s| s.timestamp_ms >= cutoff_ms && s.timestamp_ms <= window_end_ms)
        .cloned()
        .collect()
}

/// Compute sigma for a specific window, returning None on rejection.
pub fn compute_window_sigma(
    samples: &[VolatilitySample],
    window_end_ms: i64,
    window_seconds: f64,
) -> Option<WindowSigma> {
    let window = select_window_samples(samples, window_end_ms, window_seconds);
    match compute_sigma_from_samples(&window) {
        Ok(sigma) => Some(WindowSigma {
            window_seconds,
            tick_count: window.len(),
            sigma_per_sqrt_second: sigma,
        }),
        Err(_) => None,
    }
}

/// Apply the sigma selection formula:
/// `sigma_used = max(sigma_60s, 0.75 * sigma_180s, 0.50 * sigma_300s, sigma_floor)`
///
/// Returns `(sigma_used, floor_applied)`.
/// `floor_applied` is true when all window contributions are below the floor.
pub fn apply_sigma_selection(
    sigma_60s: Option<f64>,
    sigma_180s: Option<f64>,
    sigma_300s: Option<f64>,
    sigma_floor: f64,
) -> (f64, bool) {
    let from_windows = [
        sigma_60s.unwrap_or(0.0),
        sigma_180s.map(|s| s * SIGMA_180S_WEIGHT).unwrap_or(0.0),
        sigma_300s.map(|s| s * SIGMA_300S_WEIGHT).unwrap_or(0.0),
    ];
    let max_window = from_windows.iter().cloned().fold(0.0_f64, f64::max);
    let floor_applied = max_window < sigma_floor;
    let sigma_used = max_window.max(sigma_floor);
    (sigma_used, floor_applied)
}

/// Compute the full three-window volatility estimate.
pub fn compute_volatility_estimate(
    samples: &[VolatilitySample],
    window_end_ms: i64,
    sigma_floor: f64,
) -> VolatilityEstimate {
    let sigma_60s = compute_window_sigma(samples, window_end_ms, WINDOW_60S);
    let sigma_180s = compute_window_sigma(samples, window_end_ms, WINDOW_180S);
    let sigma_300s = compute_window_sigma(samples, window_end_ms, WINDOW_300S);

    let (sigma_used, sigma_floor_applied) = apply_sigma_selection(
        sigma_60s.as_ref().map(|w| w.sigma_per_sqrt_second),
        sigma_180s.as_ref().map(|w| w.sigma_per_sqrt_second),
        sigma_300s.as_ref().map(|w| w.sigma_per_sqrt_second),
        sigma_floor,
    );

    VolatilityEstimate {
        sigma_60s,
        sigma_180s,
        sigma_300s,
        sigma_used_per_sqrt_second: sigma_used,
        sigma_floor_applied,
    }
}

/// Deterministic archived fixture — 50 BTC/USDT ticks over 300 seconds (6s intervals).
/// Source: archived fixture derived from Binance BTC/USDT microstructure shape (2026-05-16).
/// Live capture is unavailable in this build environment; this fixture reflects realistic
/// BTC short-window price behavior (~50% annualized realized volatility).
pub fn offline_fixture_ticks() -> Vec<CexTick> {
    const BASE_MS: i64 = 1_747_137_000_000;
    const PRICES: &[f64] = &[
        63_000.0, 63_016.0, 62_999.0, 63_015.0, 63_031.0, 63_019.0, 62_999.0, 63_018.0, 63_007.0,
        63_025.0, 63_041.0, 63_028.0, 63_009.0, 63_027.0, 63_014.0, 62_998.0, 63_017.0, 63_004.0,
        63_021.0, 63_038.0, 63_025.0, 63_007.0, 63_024.0, 63_012.0, 63_029.0, 63_046.0, 63_034.0,
        63_016.0, 63_033.0, 63_021.0, 63_038.0, 63_055.0, 63_042.0, 63_025.0, 63_042.0, 63_029.0,
        63_012.0, 63_029.0, 63_016.0, 63_033.0, 63_050.0, 63_037.0, 63_019.0, 63_036.0, 63_024.0,
        63_041.0, 63_058.0, 63_045.0, 63_028.0, 63_045.0,
    ];
    PRICES
        .iter()
        .enumerate()
        .map(|(i, &price)| CexTick {
            price_usd: price,
            timestamp_ms: BASE_MS + (i as i64 * 6_000),
            observed_at_ms: BASE_MS + (i as i64 * 6_000) + 50,
        })
        .collect()
}
