use pmx5m::state::repositories::{
    record_decision, record_risk_gate_evaluation, DecisionRecord, RiskGateEvaluationRecord,
};
use pmx5m::state::sqlite::initialize_database;
use pmx5m::strategy::ambiguity_model::{
    apply_basis_probability_shrink, compute_ambiguity_adjusted_payout, default_refund_probability,
    resolved_50_50_payout_per_share, AmbiguityError, AmbiguityInput,
};
use pmx5m::strategy::ev_model::{
    evaluate_decision, ConflictVerdict, DecisionError, DecisionInput, DecisionSide,
};
use pmx5m::strategy::fee_model::{compute_fee_per_share, FeeModelError, FeeModelInput};
use pmx5m::strategy::threshold_model::{compute_p_up, ThresholdModelInput};
use pmx5m::strategy::vwap::{compute_executable_vwap, VwapError, VwapInput};
use pmx5m::venue::fee_schema::{FeeSchema, FeesEnabled, FeesEnabledSource};
use pmx5m::venue::orderbook::{parse_orderbook_snapshot, PriceLevel};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const FIXTURE: &str =
    include_str!("../artifacts/sprint_10/raw_payloads/orderbook_fixture_btc5m_up.json");

#[test]
fn orderbook_snapshot_parsed_correctly() {
    let snapshot = parse_orderbook_snapshot(FIXTURE).expect("fixture must parse");

    assert_eq!(snapshot.token_id, "token-up-s10");
    assert_eq!(snapshot.asks.len(), 3);
    assert_eq!(snapshot.bids.len(), 3);
    assert_eq!(snapshot.best_ask(), Some(0.520));
    assert_eq!(snapshot.best_bid(), Some(0.510));
    assert!(snapshot.raw_payload_hash.starts_with("fnv1a64:"));
}

#[test]
fn vwap_sweeps_depth_correctly() {
    let asks = vec![
        PriceLevel {
            price: 0.50,
            size: 4.0,
        },
        PriceLevel {
            price: 0.51,
            size: 4.0,
        },
        PriceLevel {
            price: 0.52,
            size: 3.0,
        },
    ];
    let result = compute_executable_vwap(&VwapInput {
        asks: &asks,
        order_usd: 5.0,
        min_expected_fill_ratio: 0.90,
        max_slippage: 0.01,
    })
    .expect("depth is sufficient");

    let expected_shares = 4.0 + 4.0 + (0.96 / 0.52);
    let expected_vwap = 5.0 / expected_shares;
    assert!((result.executable_vwap_price - expected_vwap).abs() < 1e-12);
    assert_eq!(result.best_ask, 0.50);
    assert_eq!(result.expected_fill_ratio, 1.0);
}

#[test]
fn vwap_rejects_insufficient_depth() {
    let asks = vec![PriceLevel {
        price: 0.50,
        size: 4.0,
    }];
    let error = compute_executable_vwap(&VwapInput {
        asks: &asks,
        order_usd: 5.0,
        min_expected_fill_ratio: 0.10,
        max_slippage: 0.01,
    })
    .unwrap_err();

    assert!(matches!(error, VwapError::InsufficientDepth { .. }));
    assert_eq!(error.reject_reason(), "SKIP_INSUFFICIENT_BOOK_DEPTH");
}

#[test]
fn expected_fill_ratio_below_90_rejects() {
    let asks = vec![PriceLevel {
        price: 0.50,
        size: 4.0,
    }];
    let error = compute_executable_vwap(&VwapInput {
        asks: &asks,
        order_usd: 5.0,
        min_expected_fill_ratio: 0.90,
        max_slippage: 0.01,
    })
    .unwrap_err();

    assert!(matches!(
        error,
        VwapError::ExpectedFillRatioBelowMinimum { .. }
    ));
    assert_eq!(error.reject_reason(), "SKIP_EXPECTED_FILL_RATIO_BELOW_90");
}

#[test]
fn slippage_above_1c_rejects() {
    let asks = vec![
        PriceLevel {
            price: 0.50,
            size: 1.0,
        },
        PriceLevel {
            price: 0.54,
            size: 20.0,
        },
    ];
    let error = compute_executable_vwap(&VwapInput {
        asks: &asks,
        order_usd: 5.0,
        min_expected_fill_ratio: 0.90,
        max_slippage: 0.01,
    })
    .unwrap_err();

    assert!(matches!(error, VwapError::SlippageAboveMaximum { .. }));
    assert_eq!(error.reject_reason(), "SKIP_SLIPPAGE_ABOVE_1C");
}

#[test]
fn fee_model_uses_live_fd_r_not_hardcoded() {
    let live = live_fee_input("0.03");
    let fee = compute_fee_per_share(&live, 0.60).expect("live fd.r fee must compute");
    assert!((fee - 0.03 * 0.60 * 0.40).abs() < 1e-12);

    let hardcoded = FeeModelInput::from_hardcoded_rate(
        "0.03".to_string(),
        "cond-s10".to_string(),
        1,
        "fnv1a64:test".to_string(),
    );
    let error = compute_fee_per_share(&hardcoded, 0.60).unwrap_err();
    assert_eq!(error, FeeModelError::HardcodedRate);
}

#[test]
fn fee_model_matches_fee_formula() {
    let live = live_fee_input("0.02");
    let price = 0.57;
    let fee = compute_fee_per_share(&live, price).expect("fee must compute");
    assert!((fee - (0.02 * price * (1.0 - price))).abs() < 1e-12);
}

#[test]
fn ev_positive_only_after_fee_buffers() {
    let mut input = decision_input();
    input.p_model = 0.59;
    input.executable_vwap_price = 0.56;
    input.best_ask = 0.56;
    input.fee_per_share = 0.020;
    input.slippage = 0.005;
    input.latency_buffer = 0.010;
    input.model_error_buffer = 0.010;
    input.settlement_ambiguity_buffer = 0.001;

    let decision = evaluate_decision(&input).expect("decision must evaluate");
    assert!(decision.net_ev_side_per_share < 0.0);
    assert_eq!(
        decision.reject_reason.as_deref(),
        Some("SKIP_FEE_OR_EXECUTION_KILLS_EDGE")
    );
}

#[test]
fn ev_includes_50_50_ambiguity_haircut() {
    let no_ambiguity = compute_ambiguity_adjusted_payout(&AmbiguityInput {
        p_model_side: 0.70,
        p_ambiguous_50_50: 0.0,
        p_refund: 0.0,
        expected_refund_per_share: 0.0,
    })
    .unwrap();
    let ambiguous = compute_ambiguity_adjusted_payout(&AmbiguityInput {
        p_model_side: 0.70,
        p_ambiguous_50_50: 0.10,
        p_refund: 0.0,
        expected_refund_per_share: 0.0,
    })
    .unwrap();

    assert!(ambiguous.expected_payout_side < no_ambiguity.expected_payout_side);
    assert!((ambiguous.expected_payout_side - 0.68).abs() < 1e-12);
}

#[test]
fn ev_changes_when_ambiguity_probability_changes() {
    let low = compute_ambiguity_adjusted_payout(&AmbiguityInput {
        p_model_side: 0.65,
        p_ambiguous_50_50: 0.01,
        p_refund: 0.0,
        expected_refund_per_share: 0.0,
    })
    .unwrap();
    let high = compute_ambiguity_adjusted_payout(&AmbiguityInput {
        p_model_side: 0.65,
        p_ambiguous_50_50: 0.20,
        p_refund: 0.0,
        expected_refund_per_share: 0.0,
    })
    .unwrap();

    assert_ne!(low.expected_payout_side, high.expected_payout_side);
    assert!(high.expected_payout_side < low.expected_payout_side);
}

#[test]
fn ambiguity_probability_mass_normalizes_to_one() {
    let output = compute_ambiguity_adjusted_payout(&AmbiguityInput {
        p_model_side: 0.62,
        p_ambiguous_50_50: 0.03,
        p_refund: 0.02,
        expected_refund_per_share: 0.40,
    })
    .unwrap();
    let total = output.p_win_side + output.p_loss_side + output.p_ambiguous_50_50 + output.p_refund;
    assert!((total - 1.0).abs() < 1e-12);
    assert!((output.binary_mass - 0.95).abs() < 1e-12);
}

#[test]
fn refund_probability_mass_reduces_binary_win_loss_mass() {
    let no_refund = compute_ambiguity_adjusted_payout(&AmbiguityInput {
        p_model_side: 0.60,
        p_ambiguous_50_50: 0.02,
        p_refund: 0.0,
        expected_refund_per_share: 0.0,
    })
    .unwrap();
    let with_refund = compute_ambiguity_adjusted_payout(&AmbiguityInput {
        p_model_side: 0.60,
        p_ambiguous_50_50: 0.02,
        p_refund: 0.05,
        expected_refund_per_share: 0.40,
    })
    .unwrap();

    assert!(with_refund.binary_mass < no_refund.binary_mass);
    assert!((with_refund.binary_mass - 0.93).abs() < 1e-12);
}

#[test]
fn basis_adjustment_has_no_directional_up_bias() {
    let up = apply_basis_probability_shrink(0.60, 0.85);
    let down = apply_basis_probability_shrink(0.40, 0.85);
    assert!(((up - 0.5) - (0.5 - down)).abs() < 1e-12);
}

#[test]
fn resolved_50_50_payout_matches_pretrade_model_assumption() {
    assert_eq!(resolved_50_50_payout_per_share(), 0.50);
}

#[test]
fn refund_probability_zero_by_default_but_explicit() {
    assert_eq!(default_refund_probability(), 0.0);
    let output = compute_ambiguity_adjusted_payout(&AmbiguityInput {
        p_model_side: 0.55,
        p_ambiguous_50_50: 0.01,
        p_refund: default_refund_probability(),
        expected_refund_per_share: 0.0,
    })
    .unwrap();
    assert_eq!(output.p_refund, 0.0);
}

#[test]
fn ambiguity_haircut_cannot_be_negative() {
    let mut input = decision_input();
    input.settlement_ambiguity_buffer = -0.001;
    let error = evaluate_decision(&input).unwrap_err();
    assert_eq!(
        error,
        DecisionError::Ambiguity(AmbiguityError::NegativeAmbiguityHaircut)
    );
}

#[test]
fn p_model_never_uses_one_minus_ask() {
    let one_minus_ask = 1.0 - 0.42_f64;
    let output = compute_p_up(&ThresholdModelInput {
        spot_price_usd: 63_000.0,
        strike_price_usd: 63_000.0,
        tau_seconds: 300.0,
        sigma_per_sqrt_second: 0.000_1,
        sigma_floor_per_sqrt_second: 0.000_005,
        threshold: 0.55,
    })
    .unwrap();

    assert!((output.p_up_raw - 0.5).abs() < 1e-6);
    assert!((output.p_up_raw - one_minus_ask).abs() > 0.07);
}

#[test]
fn risk_gate_evaluation_persists_first_failure() {
    let path = temp_db_path("risk_gate");
    let connection = initialize_database(&path, false).unwrap();
    insert_test_run(&connection);

    let mut decision = decision_record();
    decision.reject_reason = Some("SKIP_INTERNAL_CONFLICT".to_string());
    decision.first_failed_gate = Some("GATE_INTERNAL_CONFLICT".to_string());
    let decision_id = record_decision(&connection, &decision).unwrap();

    record_risk_gate_evaluation(
        &connection,
        &RiskGateEvaluationRecord {
            run_id: "run-s10".to_string(),
            decision_id: Some(decision_id),
            window_key: "window-s10".to_string(),
            gate_number: 1,
            gate_name: "GATE_INTERNAL_CONFLICT".to_string(),
            pass_fail: "FAIL".to_string(),
            observed_value: "0.120000".to_string(),
            threshold_value: "0.080000".to_string(),
            reject_reason: Some("SKIP_INTERNAL_CONFLICT".to_string()),
            first_failed_gate: Some("GATE_INTERNAL_CONFLICT".to_string()),
        },
    )
    .unwrap();

    let count = connection
        .query_single_i64(
            "SELECT COUNT(*) FROM risk_gate_evaluations \
             WHERE first_failed_gate = 'GATE_INTERNAL_CONFLICT' \
             AND reject_reason = 'SKIP_INTERNAL_CONFLICT';",
        )
        .unwrap();
    assert_eq!(count, 1);

    cleanup_file(&path);
}

#[test]
fn conflict_spread_above_threshold_skips_internal_conflict() {
    let mut input = decision_input();
    input.module_probabilities = vec![0.62, 0.55, 0.75];
    input.max_conflict_spread = 0.08;

    let decision = evaluate_decision(&input).unwrap();
    assert_eq!(
        decision.conflict_verdict,
        ConflictVerdict::SkipInternalConflict
    );
    assert_eq!(
        decision.reject_reason.as_deref(),
        Some("SKIP_INTERNAL_CONFLICT")
    );
    assert_eq!(
        decision.first_failed_gate.as_deref(),
        Some("GATE_INTERNAL_CONFLICT")
    );
}

#[test]
fn fee_slippage_latency_can_kill_raw_edge() {
    let mut input = decision_input();
    input.p_model = 0.60;
    input.executable_vwap_price = 0.56;
    input.best_ask = 0.55;
    input.fee_per_share = 0.015;
    input.slippage = 0.010;
    input.latency_buffer = 0.020;
    input.model_error_buffer = 0.0;
    input.settlement_ambiguity_buffer = 0.0;

    let decision = evaluate_decision(&input).unwrap();
    assert_eq!(
        decision.reject_reason.as_deref(),
        Some("SKIP_FEE_OR_EXECUTION_KILLS_EDGE")
    );
    assert_eq!(
        decision.first_failed_gate.as_deref(),
        Some("GATE_FEE_EXECUTION_EDGE")
    );
}

fn live_fee_input(rate: &str) -> FeeModelInput {
    let schema = FeeSchema {
        fd_present: true,
        fd_r: Some(rate.to_string()),
        fd_e: Some(0),
        fd_to: Some("TAKER".to_string()),
        tbf: 0,
        mbf: 0,
        fees_enabled: FeesEnabled::True,
        fees_enabled_source: FeesEnabledSource::ClobInfo,
        builder_fee_bps: 0,
        builder_code_enabled: false,
        schema_conflict: false,
    };
    FeeModelInput::from_live_schema(
        "cond-s10".to_string(),
        &schema,
        1,
        "fnv1a64:test".to_string(),
    )
}

fn decision_input() -> DecisionInput {
    DecisionInput {
        window_key: "window-s10".to_string(),
        condition_id: "cond-s10".to_string(),
        side: DecisionSide::Up,
        p_model: 0.72,
        p_ambiguous_50_50: 0.001,
        p_refund: 0.0,
        expected_refund_per_share: 0.0,
        executable_vwap_price: 0.55,
        best_ask: 0.548,
        expected_fill_ratio: 1.0,
        fee_per_share: 0.004,
        slippage: 0.002,
        latency_buffer: 0.005,
        model_error_buffer: 0.010,
        settlement_ambiguity_buffer: 0.001,
        order_usd: 5.0,
        module_probabilities: vec![0.72, 0.71, 0.70],
        max_conflict_spread: 0.08,
        min_expected_order_ev_usd: 0.03,
    }
}

fn decision_record() -> DecisionRecord {
    DecisionRecord {
        run_id: "run-s10".to_string(),
        window_key: "window-s10".to_string(),
        condition_id: "cond-s10".to_string(),
        side: "UP".to_string(),
        p_model: 0.72,
        p_ambiguous_50_50: 0.001,
        p_refund: 0.0,
        binary_mass: 0.999,
        expected_payout_side: 0.719,
        executable_vwap_price: 0.55,
        best_ask: 0.548,
        expected_fill_ratio: 1.0,
        fee_per_share: 0.004,
        slippage: 0.002,
        latency_buffer: 0.005,
        model_error_buffer: 0.010,
        settlement_ambiguity_buffer: 0.001,
        net_ev_side_per_share: 0.147,
        expected_order_ev: 1.33,
        conflict_spread: 0.12,
        conflict_verdict: "SKIP_INTERNAL_CONFLICT".to_string(),
        reject_reason: None,
        first_failed_gate: None,
    }
}

fn insert_test_run(connection: &pmx5m::state::sqlite::SqliteConnection) {
    connection
        .execute_batch(
            "INSERT INTO runs \
             (run_id, profile, mode, started_at, git_commit, config_hash, binary_version) VALUES \
             ('run-s10', 'test', 'test', '2026-05-16T00:00:00Z', 'test', 'test', 'test');",
        )
        .unwrap();
}

fn temp_db_path(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("pmx5m_sprint10_{label}_{nanos}.sqlite"))
}

fn cleanup_file(path: &Path) {
    let _ignored = fs::remove_file(path);
}
