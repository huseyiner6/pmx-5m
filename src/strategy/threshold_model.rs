/// Threshold probability model for BTC 5-minute Up/Down markets.
///
/// p_up_raw = N(z)  where  z = ln(S / K) / sigma_horizon
///                  and    sigma_horizon = sigma_per_sqrt_second * sqrt(tau_seconds)
///
/// Invariants:
/// - Only per-sqrt-second sigma is accepted; annualized sigma must be converted explicitly.
/// - Model never uses `1 - ask` as probability.
/// - Stress test is triggered when sigma is within 2x of the floor.
use crate::data::cex_volatility::{stress_test_required, StressTestDisposition};
use crate::strategy::normal_cdf::normal_cdf;

/// Reasons the model cannot compute p_up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelInputError {
    NonPositiveSpotPrice,
    NonPositiveStrikePrice,
    NonPositiveTau,
    ZeroOrNegativeSigma,
    MissingThreshold,
}

impl ModelInputError {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NonPositiveSpotPrice => "NON_POSITIVE_SPOT_PRICE",
            Self::NonPositiveStrikePrice => "NON_POSITIVE_STRIKE_PRICE",
            Self::NonPositiveTau => "NON_POSITIVE_TAU",
            Self::ZeroOrNegativeSigma => "ZERO_OR_NEGATIVE_SIGMA",
            Self::MissingThreshold => "MISSING_THRESHOLD",
        }
    }
}

/// Input to the threshold model.
#[derive(Debug, Clone)]
pub struct ThresholdModelInput {
    /// Chainlink reference price (S) — settlement reference, not from CEX.
    pub spot_price_usd: f64,
    /// Market resolution / strike price (K).
    pub strike_price_usd: f64,
    /// Time horizon in seconds (tau).
    pub tau_seconds: f64,
    /// Sigma per sqrt(second) from CEX realized volatility. Must NOT be annualized.
    pub sigma_per_sqrt_second: f64,
    /// Floor for sigma — used to determine if stress test is required.
    pub sigma_floor_per_sqrt_second: f64,
    /// Minimum p_up to consider the "UP" side above threshold.
    pub threshold: f64,
}

/// Output from the threshold model.
#[derive(Debug, Clone)]
pub struct ThresholdModelOutput {
    /// sigma_per_sqrt_second * sqrt(tau_seconds)
    pub sigma_horizon: f64,
    /// ln(S / K) / sigma_horizon
    pub z_score: f64,
    /// N(z_score) — probability of settling above strike.
    /// This is derived from the log-normal z-score, never from `1 - ask`.
    pub p_up_raw: f64,
    /// Whether a stress test was triggered (sigma near floor).
    pub stress_required: bool,
}

/// Compute p_up from Chainlink reference price, strike, horizon, and CEX sigma.
///
/// Returns an error if any required input is missing or non-positive.
/// Never returns `1 - ask_price` — the probability comes exclusively from the z-score model.
pub fn compute_p_up(input: &ThresholdModelInput) -> Result<ThresholdModelOutput, ModelInputError> {
    if input.spot_price_usd <= 0.0 {
        return Err(ModelInputError::NonPositiveSpotPrice);
    }
    if input.strike_price_usd <= 0.0 {
        return Err(ModelInputError::NonPositiveStrikePrice);
    }
    if input.tau_seconds <= 0.0 {
        return Err(ModelInputError::NonPositiveTau);
    }
    if input.sigma_per_sqrt_second <= 0.0 {
        return Err(ModelInputError::ZeroOrNegativeSigma);
    }
    if input.threshold <= 0.0 {
        return Err(ModelInputError::MissingThreshold);
    }

    let sigma_horizon = input.sigma_per_sqrt_second * input.tau_seconds.sqrt();
    let z = (input.spot_price_usd / input.strike_price_usd).ln() / sigma_horizon;
    let p_up_raw = normal_cdf(z);

    let stress = stress_test_required(
        input.sigma_per_sqrt_second,
        input.sigma_floor_per_sqrt_second,
    );

    Ok(ThresholdModelOutput {
        sigma_horizon,
        z_score: z,
        p_up_raw,
        stress_required: stress == StressTestDisposition::Required,
    })
}

/// Run a stress test by applying `stress_sigma_multiplier` to sigma and checking
/// that p_up stays above threshold.
///
/// Returns `Ok(true)` if edge survives stress, `Ok(false)` if it collapses.
pub fn stress_test_p_up(
    input: &ThresholdModelInput,
    stress_sigma_multiplier: f64,
) -> Result<bool, ModelInputError> {
    let stressed = ThresholdModelInput {
        sigma_per_sqrt_second: input.sigma_per_sqrt_second * stress_sigma_multiplier,
        ..input.clone()
    };
    let out = compute_p_up(&stressed)?;
    Ok(out.p_up_raw > input.threshold)
}
