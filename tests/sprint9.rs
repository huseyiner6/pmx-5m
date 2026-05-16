use pmx5m::data::cex_tick_stream::CexTick;
use pmx5m::data::cex_volatility::{
    apply_sigma_selection, compute_log_returns, compute_sigma_from_samples,
    compute_volatility_estimate, offline_fixture_ticks, select_window_samples,
    stress_test_required, SigmaCandidate, SigmaRejection, StressTestDisposition, VolatilitySample,
    SECONDS_PER_YEAR, SIGMA_180S_WEIGHT, SIGMA_300S_WEIGHT,
};
use pmx5m::data::chainlink_reference::ChainlinkTick;
use pmx5m::strategy::normal_cdf::normal_cdf;
use pmx5m::strategy::threshold_model::{
    compute_p_up, stress_test_p_up, ModelInputError, ThresholdModelInput,
};

// Fixture: sigma_floor from config.example.toml
const SIGMA_FLOOR: f64 = 0.000_005;

// ── Log return computation ─────────────────────────────────────────────────────

#[test]
fn log_return_computation_correct() {
    // r = ln(p1/p0) with known exact values
    let samples = vec![
        VolatilitySample {
            price_usd: 63_000.0,
            timestamp_ms: 0,
            suitable_for_volatility: true,
        },
        VolatilitySample {
            price_usd: 63_063.0,
            timestamp_ms: 6_000,
            suitable_for_volatility: true,
        },
        VolatilitySample {
            price_usd: 63_000.0,
            timestamp_ms: 12_000,
            suitable_for_volatility: true,
        },
    ];

    let returns = compute_log_returns(&samples).expect("returns must compute");
    assert_eq!(returns.len(), 2);

    let (r0, dt0) = returns[0];
    let expected_r0 = (63_063.0_f64 / 63_000.0_f64).ln();
    assert!(
        (r0 - expected_r0).abs() < 1e-12,
        "log return mismatch: got {r0}, expected {expected_r0}"
    );
    assert!((dt0 - 6.0).abs() < 1e-9, "dt must be 6.0s, got {dt0}");

    let (r1, dt1) = returns[1];
    let expected_r1 = (63_000.0_f64 / 63_063.0_f64).ln();
    assert!(
        (r1 - expected_r1).abs() < 1e-12,
        "log return mismatch: got {r1}, expected {expected_r1}"
    );
    assert!((dt1 - 6.0).abs() < 1e-9, "dt must be 6.0s, got {dt1}");

    // r0 and r1 are negatives of each other (round-trip)
    assert!((r0 + r1).abs() < 1e-10, "round-trip log return must cancel");
}

// ── Three-window sigma on archived fixture ────────────────────────────────────

#[test]
fn sigma_60s_180s_300s_correct_on_fixture() {
    let ticks = offline_fixture_ticks();
    let samples: Vec<VolatilitySample> = ticks.iter().map(VolatilitySample::from).collect();
    let window_end_ms = samples.last().unwrap().timestamp_ms;

    let estimate = compute_volatility_estimate(&samples, window_end_ms, SIGMA_FLOOR);

    // All three windows should have computable sigma from the 50-tick fixture
    let s60 = estimate
        .sigma_60s
        .as_ref()
        .expect("sigma_60s must be computable from fixture");
    let s180 = estimate
        .sigma_180s
        .as_ref()
        .expect("sigma_180s must be computable from fixture");
    let s300 = estimate
        .sigma_300s
        .as_ref()
        .expect("sigma_300s must be computable from fixture");

    // All sigmas must be positive
    assert!(
        s60.sigma_per_sqrt_second > 0.0,
        "sigma_60s must be positive"
    );
    assert!(
        s180.sigma_per_sqrt_second > 0.0,
        "sigma_180s must be positive"
    );
    assert!(
        s300.sigma_per_sqrt_second > 0.0,
        "sigma_300s must be positive"
    );

    // Values must be in the realistic BTC range (~30%–150% annualized vol)
    // 30% annual → sigma ≈ 5.3e-5 per sqrt(second)
    // 150% annual → sigma ≈ 2.7e-4 per sqrt(second)
    let lower = 3.0e-5_f64;
    let upper = 5.0e-4_f64;
    for (label, sigma) in [
        ("sigma_60s", s60.sigma_per_sqrt_second),
        ("sigma_180s", s180.sigma_per_sqrt_second),
        ("sigma_300s", s300.sigma_per_sqrt_second),
    ] {
        assert!(
            sigma > lower && sigma < upper,
            "{label} = {sigma:.2e} is outside realistic BTC range [{lower:.2e}, {upper:.2e}]"
        );
    }

    // sigma_used must equal the max-formula result
    let expected_used = [
        s60.sigma_per_sqrt_second,
        s180.sigma_per_sqrt_second * SIGMA_180S_WEIGHT,
        s300.sigma_per_sqrt_second * SIGMA_300S_WEIGHT,
        SIGMA_FLOOR,
    ]
    .iter()
    .cloned()
    .fold(f64::NEG_INFINITY, f64::max);

    assert!(
        (estimate.sigma_used_per_sqrt_second - expected_used).abs() < 1e-15,
        "sigma_used mismatch: got {}, expected {}",
        estimate.sigma_used_per_sqrt_second,
        expected_used
    );

    // Floor must not be applied (fixture sigma is well above floor)
    assert!(
        !estimate.sigma_floor_applied,
        "floor must not be applied for realistic fixture"
    );
}

// ── Sigma unit mismatch sanity check ─────────────────────────────────────────

#[test]
fn sigma_unit_mismatch_would_fail_known_fixture() {
    // Demonstrate the danger: if annualized sigma (≈0.60) is used directly
    // as per-sqrt-second sigma, the model loses all discriminating power.
    let spot = 63_100.0_f64;
    let strike = 63_000.0_f64;
    let tau = 300.0_f64;
    let annualized_sigma = 0.60_f64;

    // Wrong: treat annualized as per-sqrt-second
    let sigma_horizon_wrong = annualized_sigma * tau.sqrt(); // ≈ 10.39 — absurd
    let z_wrong = (spot / strike).ln() / sigma_horizon_wrong;
    let p_up_wrong = normal_cdf(z_wrong);

    // Correct: convert first
    let sigma_per_sqrt_s = SigmaCandidate::from_annualized_explicit(annualized_sigma);
    let sigma_horizon_correct = sigma_per_sqrt_s * tau.sqrt(); // ≈ 0.00185
    let z_correct = (spot / strike).ln() / sigma_horizon_correct;
    let p_up_correct = normal_cdf(z_correct);

    // Wrong model cannot distinguish S > K — nearly flat probability
    assert!(
        p_up_wrong < 0.501,
        "wrong sigma gives no discriminating signal: p_up = {p_up_wrong:.6}"
    );
    // Correct model clearly signals UP
    assert!(
        p_up_correct > 0.70,
        "correct sigma must give clear UP signal: p_up = {p_up_correct:.6}"
    );
    // The difference must be substantial
    assert!(
        (p_up_correct - p_up_wrong) > 0.20,
        "unit mismatch causes >20pp error: diff = {:.4}",
        p_up_correct - p_up_wrong
    );
}

// ── Tau doubling ──────────────────────────────────────────────────────────────

#[test]
fn doubling_tau_increases_uncertainty() {
    let sigma = 0.0001_f64;
    let spot = 63_000.0_f64;
    let strike = 63_100.0_f64;

    let make_input = |tau: f64| ThresholdModelInput {
        spot_price_usd: spot,
        strike_price_usd: strike,
        tau_seconds: tau,
        sigma_per_sqrt_second: sigma,
        sigma_floor_per_sqrt_second: SIGMA_FLOOR,
        threshold: 0.50,
    };

    let out_short = compute_p_up(&make_input(60.0)).unwrap();
    let out_long = compute_p_up(&make_input(120.0)).unwrap();

    // Longer horizon → wider sigma_horizon → z closer to 0 → p_up closer to 0.5
    // Since S < K here, z < 0, so p_up < 0.5. Longer horizon moves p_up toward 0.5.
    assert!(
        out_long.p_up_raw > out_short.p_up_raw,
        "doubling tau must push p_up toward 0.5 when S < K: \
         short={:.4} long={:.4}",
        out_short.p_up_raw,
        out_long.p_up_raw
    );
    assert!(
        out_long.sigma_horizon > out_short.sigma_horizon,
        "sigma_horizon must grow with sqrt(tau)"
    );
    // sigma_horizon scales with sqrt(tau): doubling tau → √2 factor
    let ratio = out_long.sigma_horizon / out_short.sigma_horizon;
    assert!(
        (ratio - std::f64::consts::SQRT_2).abs() < 1e-10,
        "sigma_horizon ratio must be sqrt(2), got {ratio}"
    );
}

// ── Annualized sigma rejection ────────────────────────────────────────────────

#[test]
fn annualized_sigma_rejected_unless_explicitly_converted() {
    let candidate_annualized = SigmaCandidate::Annualized(0.60);

    // Annualized variant is rejected
    assert_eq!(
        candidate_annualized.require_per_sqrt_second(),
        Err(SigmaRejection::AnnualizedNotConverted),
        "annualized sigma must not be usable as per-sqrt-second"
    );

    // Explicit conversion produces a valid per-sqrt-second value
    let converted = SigmaCandidate::from_annualized_explicit(0.60);
    let expected = 0.60 / SECONDS_PER_YEAR.sqrt();
    assert!(
        (converted - expected).abs() < 1e-15,
        "converted sigma must equal annualized / sqrt(seconds_per_year)"
    );

    // The converted value is in the right ballpark
    assert!(
        converted > 5.0e-5 && converted < 5.0e-4,
        "converted sigma should be in realistic BTC range: {converted:.2e}"
    );

    // The PerSqrtSecond variant passes immediately
    let candidate_ok = SigmaCandidate::PerSqrtSecond(converted);
    assert_eq!(candidate_ok.require_per_sqrt_second(), Ok(converted));
}

// ── Irregular tick spacing ────────────────────────────────────────────────────

#[test]
fn irregular_tick_spacing_computes_variance_per_second() {
    // Two different dt values: 2s and 10s
    // r values chosen so r^2 is easy to verify:
    // r_a = 0.01 (large, short interval), r_b = 0.001 (small, long interval)
    // variance = (r_a^2 + r_b^2) / (dt_a + dt_b)
    //          = (0.0001 + 0.000001) / (2 + 10) = 0.000101 / 12 ≈ 8.4167e-6

    // Build prices from known returns:
    // p0 = 63_000
    // p1 = p0 * exp(0.01) ≈ 63_633.15, dt = 2s
    // p2 = p1 * exp(0.001) ≈ 63_696.65, dt = 10s
    let p0 = 63_000.0_f64;
    let p1 = p0 * (0.01_f64).exp();
    let p2 = p1 * (0.001_f64).exp();

    let samples = vec![
        VolatilitySample {
            price_usd: p0,
            timestamp_ms: 0,
            suitable_for_volatility: true,
        },
        VolatilitySample {
            price_usd: p1,
            timestamp_ms: 2_000, // 2s
            suitable_for_volatility: true,
        },
        VolatilitySample {
            price_usd: p2,
            timestamp_ms: 12_000, // 10s after p1
            suitable_for_volatility: true,
        },
    ];

    let sigma = compute_sigma_from_samples(&samples).expect("sigma must compute");

    let expected_variance = (0.01_f64.powi(2) + 0.001_f64.powi(2)) / (2.0 + 10.0);
    let expected_sigma = expected_variance.sqrt();

    assert!(
        (sigma - expected_sigma).abs() < 1e-12,
        "dt-weighted sigma: got {sigma:.8e}, expected {expected_sigma:.8e}"
    );
}

// ── Sigma selection formula ───────────────────────────────────────────────────

#[test]
fn sigma_used_max_formula_correct() {
    let s60 = 0.000_3_f64;
    let s180 = 0.000_4_f64;
    let s300 = 0.000_2_f64;
    let floor = SIGMA_FLOOR;

    let (sigma_used, floor_applied) =
        apply_sigma_selection(Some(s60), Some(s180), Some(s300), floor);

    // max(0.0003, 0.75*0.0004, 0.50*0.0002, 0.000005)
    // = max(0.0003, 0.0003, 0.0001, 0.000005)
    // = 0.0003
    let expected = 0.000_3_f64;
    assert!(
        (sigma_used - expected).abs() < 1e-15,
        "sigma_used must be {expected:.6e}, got {sigma_used:.6e}"
    );
    assert!(!floor_applied, "floor must not be applied");
}

#[test]
fn sigma_floor_applied() {
    let floor = SIGMA_FLOOR;

    // All window sigmas below floor
    let (sigma_used, floor_applied) =
        apply_sigma_selection(Some(1.0e-8), Some(1.0e-9), Some(1.0e-9), floor);

    assert!(
        (sigma_used - floor).abs() < 1e-15,
        "sigma_used must equal floor {floor:.2e}, got {sigma_used:.2e}"
    );
    assert!(
        floor_applied,
        "floor_applied must be true when all windows are below floor"
    );

    // No windows at all → floor applied
    let (sigma_used_empty, floor_applied_empty) = apply_sigma_selection(None, None, None, floor);
    assert!(
        (sigma_used_empty - floor).abs() < 1e-15,
        "empty windows must use floor"
    );
    assert!(floor_applied_empty, "empty windows must flag floor_applied");
}

// ── Chainlink sparse feed forbidden ──────────────────────────────────────────

#[test]
fn chainlink_sparse_feed_does_not_create_sigma() {
    let chainlink_ticks: Vec<VolatilitySample> = vec![
        ChainlinkTick {
            price_usd: 63_000.0,
            timestamp_ms: 0,
            observed_at_ms: 50,
        },
        ChainlinkTick {
            price_usd: 63_010.0,
            timestamp_ms: 3_600_000, // 1 hour gap — Chainlink heartbeat
            observed_at_ms: 3_600_050,
        },
    ]
    .iter()
    .map(VolatilitySample::from)
    .collect();

    // Every sample from ChainlinkTick has suitable_for_volatility = false
    for s in &chainlink_ticks {
        assert!(
            !s.suitable_for_volatility,
            "Chainlink samples must not be suitable for volatility"
        );
    }

    // Sigma computation must reject them
    let result = compute_log_returns(&chainlink_ticks);
    assert_eq!(
        result,
        Err(SigmaRejection::UnsuitableTickSource),
        "Chainlink ticks must be rejected from sigma computation"
    );

    let sigma_result = compute_sigma_from_samples(&chainlink_ticks);
    assert_eq!(
        sigma_result,
        Err(SigmaRejection::UnsuitableTickSource),
        "compute_sigma_from_samples must reject Chainlink ticks"
    );
}

// ── Stress test ───────────────────────────────────────────────────────────────

#[test]
fn low_sigma_triggers_stress_test() {
    // sigma ≤ 2 * floor → Required
    let low_sigma = SIGMA_FLOOR * 1.5; // within 2x of floor
    assert_eq!(
        stress_test_required(low_sigma, SIGMA_FLOOR),
        StressTestDisposition::Required,
        "sigma within 2x floor must trigger stress test"
    );

    let model_input = ThresholdModelInput {
        spot_price_usd: 63_000.0,
        strike_price_usd: 63_000.0,
        tau_seconds: 300.0,
        sigma_per_sqrt_second: low_sigma,
        sigma_floor_per_sqrt_second: SIGMA_FLOOR,
        threshold: 0.55,
    };

    let out = compute_p_up(&model_input).expect("model must run");
    assert!(
        out.stress_required,
        "model must flag stress_required for low sigma"
    );
}

#[test]
fn high_sigma_stress_must_keep_edge_positive() {
    // High sigma with strong z-score: stress should still yield p_up > threshold
    // sigma = 0.0005, S >> K gives large positive z
    let sigma = 0.000_5_f64;
    let model_input = ThresholdModelInput {
        spot_price_usd: 63_500.0, // S well above K
        strike_price_usd: 63_000.0,
        tau_seconds: 60.0,
        sigma_per_sqrt_second: sigma,
        sigma_floor_per_sqrt_second: SIGMA_FLOOR,
        threshold: 0.55,
    };

    let out = compute_p_up(&model_input).expect("model must run");
    // p_up must already be above threshold
    assert!(
        out.p_up_raw > 0.55,
        "p_up must be > threshold before stress: {}",
        out.p_up_raw
    );

    // Stress with 2x sigma — edge must survive
    let stress_ok = stress_test_p_up(&model_input, 2.0).expect("stress test must run");
    assert!(
        stress_ok,
        "edge must survive 2x sigma stress for strong z-score signal"
    );
}

#[test]
fn healthy_sigma_does_not_fail_because_stress_test_not_required() {
    // Normal sigma >> 2 * floor → stress test is not required
    let healthy_sigma = 0.000_1_f64; // 100x floor — clearly healthy
    assert_eq!(
        stress_test_required(healthy_sigma, SIGMA_FLOOR),
        StressTestDisposition::NotRequired,
        "healthy sigma must not require stress test"
    );

    let model_input = ThresholdModelInput {
        spot_price_usd: 63_000.0,
        strike_price_usd: 63_000.0,
        tau_seconds: 300.0,
        sigma_per_sqrt_second: healthy_sigma,
        sigma_floor_per_sqrt_second: SIGMA_FLOOR,
        threshold: 0.55,
    };

    let out = compute_p_up(&model_input).expect("model must run");
    // Model must not flag stress_required for healthy sigma
    assert!(
        !out.stress_required,
        "healthy sigma must not trigger stress flag"
    );
    // p_up must be valid (0 < p < 1)
    assert!(
        out.p_up_raw > 0.0 && out.p_up_raw < 1.0,
        "p_up must be a valid probability: {}",
        out.p_up_raw
    );
}

// ── Normal CDF ────────────────────────────────────────────────────────────────

#[test]
fn normal_cdf_known_values() {
    // N(0) = 0.5 exactly by symmetry
    assert!(
        (normal_cdf(0.0) - 0.5).abs() < 1e-7,
        "N(0) must be 0.5, got {}",
        normal_cdf(0.0)
    );

    // N(1.6449) ≈ 0.95 (95th percentile of standard normal)
    let n_95 = normal_cdf(1.644_853_626_95);
    assert!(
        (n_95 - 0.95).abs() < 1e-5,
        "N(1.6449) must be ≈0.95, got {n_95:.6}"
    );

    // Symmetry: N(-x) = 1 - N(x)
    for x in [0.5, 1.0, 1.5, 2.0, 2.5] {
        let sym = normal_cdf(-x) + normal_cdf(x);
        assert!(
            (sym - 1.0).abs() < 1e-7,
            "symmetry N(-{x}) + N({x}) must be 1.0, got {sym:.10}"
        );
    }

    // Monotonically increasing
    let mut prev = normal_cdf(-3.0);
    for i in 1..=30 {
        let x = -3.0 + i as f64 * 0.2;
        let curr = normal_cdf(x);
        assert!(
            curr > prev,
            "normal_cdf must be monotonically increasing at x={x:.1}"
        );
        prev = curr;
    }
}

// ── Z-score probability tests ─────────────────────────────────────────────────

#[test]
fn zscore_probability_above_threshold() {
    // S > K → z > 0 → p_up > 0.5
    let input = ThresholdModelInput {
        spot_price_usd: 63_200.0, // S = 63200 > K = 63000
        strike_price_usd: 63_000.0,
        tau_seconds: 300.0,
        sigma_per_sqrt_second: 0.000_1,
        sigma_floor_per_sqrt_second: SIGMA_FLOOR,
        threshold: 0.50,
    };
    let out = compute_p_up(&input).expect("model must run");

    assert!(
        out.z_score > 0.0,
        "z must be positive when S > K, got {}",
        out.z_score
    );
    assert!(
        out.p_up_raw > 0.5,
        "p_up must be > 0.5 when z > 0, got {}",
        out.p_up_raw
    );
}

#[test]
fn zscore_probability_below_threshold() {
    // S < K → z < 0 → p_up < 0.5
    let input = ThresholdModelInput {
        spot_price_usd: 62_800.0, // S = 62800 < K = 63000
        strike_price_usd: 63_000.0,
        tau_seconds: 300.0,
        sigma_per_sqrt_second: 0.000_1,
        sigma_floor_per_sqrt_second: SIGMA_FLOOR,
        threshold: 0.50,
    };
    let out = compute_p_up(&input).expect("model must run");

    assert!(
        out.z_score < 0.0,
        "z must be negative when S < K, got {}",
        out.z_score
    );
    assert!(
        out.p_up_raw < 0.5,
        "p_up must be < 0.5 when z < 0, got {}",
        out.p_up_raw
    );
}

// ── p_model never uses 1 - ask ────────────────────────────────────────────────

#[test]
fn p_model_never_uses_one_minus_ask() {
    // When S = K exactly, z = 0, p_up_raw = 0.5 regardless of ask price.
    // A `1 - ask` model would give a different result whenever ask ≠ 0.5.
    let hypothetical_ask = 0.42_f64; // ask 42¢ → 1 - ask = 0.58
    let one_minus_ask = 1.0 - hypothetical_ask; // 0.58

    let input = ThresholdModelInput {
        spot_price_usd: 63_000.0, // S = K → z = 0 → p_up = 0.5
        strike_price_usd: 63_000.0,
        tau_seconds: 300.0,
        sigma_per_sqrt_second: 0.000_1,
        sigma_floor_per_sqrt_second: SIGMA_FLOOR,
        threshold: 0.55,
    };
    let out = compute_p_up(&input).expect("model must run");

    // Model output must be ≈ 0.5 (from z = 0), not 0.58 (from 1 - ask)
    assert!(
        (out.p_up_raw - 0.5).abs() < 1e-6,
        "p_up_raw must be ≈0.5 (z-score model), not {one_minus_ask:.3} (1-ask model). \
         got: {:.6}",
        out.p_up_raw
    );
    assert!(
        (out.p_up_raw - one_minus_ask).abs() > 0.07,
        "model must clearly differ from 1-ask when ask ≠ 0.5"
    );
}

// ── Window selection sanity ───────────────────────────────────────────────────

#[test]
fn fixture_window_selection_selects_correct_ticks() {
    let ticks = offline_fixture_ticks();
    let samples: Vec<VolatilitySample> = ticks.iter().map(VolatilitySample::from).collect();
    let window_end_ms = samples.last().unwrap().timestamp_ms;

    // 60s window: ticks within last 60 seconds = last 10 ticks (6s spacing)
    let window_60 = select_window_samples(&samples, window_end_ms, 60.0);
    assert!(
        window_60.len() >= 2,
        "60s window must have ≥2 ticks, got {}",
        window_60.len()
    );
    assert!(
        window_60.len() <= 11, // at most 11 ticks in 60s (6s spacing)
        "60s window must not include ticks outside 60s, got {}",
        window_60.len()
    );

    // 300s window: should include all 50 ticks
    let window_300 = select_window_samples(&samples, window_end_ms, 300.0);
    assert_eq!(
        window_300.len(),
        50,
        "300s window must include all 50 fixture ticks"
    );
}

// ── Model input validation ────────────────────────────────────────────────────

#[test]
fn model_rejects_invalid_inputs() {
    let valid = ThresholdModelInput {
        spot_price_usd: 63_000.0,
        strike_price_usd: 63_000.0,
        tau_seconds: 300.0,
        sigma_per_sqrt_second: 0.000_1,
        sigma_floor_per_sqrt_second: SIGMA_FLOOR,
        threshold: 0.55,
    };

    let mut bad = valid.clone();
    bad.spot_price_usd = 0.0;
    assert_eq!(
        compute_p_up(&bad).unwrap_err(),
        ModelInputError::NonPositiveSpotPrice
    );

    let mut bad = valid.clone();
    bad.strike_price_usd = -1.0;
    assert_eq!(
        compute_p_up(&bad).unwrap_err(),
        ModelInputError::NonPositiveStrikePrice
    );

    let mut bad = valid.clone();
    bad.tau_seconds = 0.0;
    assert_eq!(
        compute_p_up(&bad).unwrap_err(),
        ModelInputError::NonPositiveTau
    );

    let mut bad = valid.clone();
    bad.sigma_per_sqrt_second = 0.0;
    assert_eq!(
        compute_p_up(&bad).unwrap_err(),
        ModelInputError::ZeroOrNegativeSigma
    );

    let mut bad = valid;
    bad.threshold = 0.0;
    assert_eq!(
        compute_p_up(&bad).unwrap_err(),
        ModelInputError::MissingThreshold
    );
}

// ── CEX vs Chainlink suitable_for_volatility ─────────────────────────────────

#[test]
fn cex_ticks_suitable_chainlink_ticks_not() {
    let cex = CexTick {
        price_usd: 63_000.0,
        timestamp_ms: 0,
        observed_at_ms: 50,
    };
    let cl = ChainlinkTick {
        price_usd: 63_000.0,
        timestamp_ms: 0,
        observed_at_ms: 50,
    };

    let cex_sample = VolatilitySample::from(&cex);
    let cl_sample = VolatilitySample::from(&cl);

    assert!(
        cex_sample.suitable_for_volatility,
        "CexTick must produce suitable_for_volatility=true"
    );
    assert!(
        !cl_sample.suitable_for_volatility,
        "ChainlinkTick must produce suitable_for_volatility=false"
    );
}
