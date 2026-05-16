use crate::strategy::ambiguity_model::{
    compute_ambiguity_adjusted_payout, validate_settlement_ambiguity_buffer, AmbiguityError,
    AmbiguityInput,
};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecisionSide {
    Up,
    Down,
}

impl DecisionSide {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Up => "UP",
            Self::Down => "DOWN",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConflictVerdict {
    Pass,
    SkipInternalConflict,
}

impl ConflictVerdict {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::SkipInternalConflict => "SKIP_INTERNAL_CONFLICT",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DecisionInput {
    pub window_key: String,
    pub condition_id: String,
    pub side: DecisionSide,
    pub p_model: f64,
    pub p_ambiguous_50_50: f64,
    pub p_refund: f64,
    pub expected_refund_per_share: f64,
    pub executable_vwap_price: f64,
    pub best_ask: f64,
    pub expected_fill_ratio: f64,
    pub fee_per_share: f64,
    pub slippage: f64,
    pub latency_buffer: f64,
    pub model_error_buffer: f64,
    pub settlement_ambiguity_buffer: f64,
    pub order_usd: f64,
    pub module_probabilities: Vec<f64>,
    pub max_conflict_spread: f64,
    pub min_expected_order_ev_usd: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DecisionOutput {
    pub window_key: String,
    pub condition_id: String,
    pub side: DecisionSide,
    pub p_model: f64,
    pub p_ambiguous_50_50: f64,
    pub p_refund: f64,
    pub binary_mass: f64,
    pub expected_payout_side: f64,
    pub executable_vwap_price: f64,
    pub best_ask: f64,
    pub expected_fill_ratio: f64,
    pub fee_per_share: f64,
    pub slippage: f64,
    pub latency_buffer: f64,
    pub model_error_buffer: f64,
    pub settlement_ambiguity_buffer: f64,
    pub net_ev_side_per_share: f64,
    pub expected_order_ev: f64,
    pub conflict_spread: f64,
    pub conflict_verdict: ConflictVerdict,
    pub reject_reason: Option<String>,
    pub first_failed_gate: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecisionError {
    Ambiguity(AmbiguityError),
    InvalidExecutionInput,
    InvalidFee,
    InvalidConflictThreshold,
}

impl DecisionError {
    pub fn reject_reason(&self) -> &'static str {
        match self {
            Self::Ambiguity(error) => error.reject_reason(),
            Self::InvalidExecutionInput => "SKIP_INVALID_EXECUTION_INPUT",
            Self::InvalidFee => "SKIP_INVALID_FEE_INPUT",
            Self::InvalidConflictThreshold => "SKIP_INVALID_CONFLICT_THRESHOLD",
        }
    }
}

impl fmt::Display for DecisionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ambiguity(error) => write!(formatter, "{error}"),
            Self::InvalidExecutionInput => write!(formatter, "execution input must be finite"),
            Self::InvalidFee => write!(formatter, "fee_per_share must be finite and non-negative"),
            Self::InvalidConflictThreshold => {
                write!(
                    formatter,
                    "max_conflict_spread must be finite and non-negative"
                )
            }
        }
    }
}

impl std::error::Error for DecisionError {}

pub fn evaluate_decision(input: &DecisionInput) -> Result<DecisionOutput, DecisionError> {
    validate_execution_input(input)?;
    validate_settlement_ambiguity_buffer(input.settlement_ambiguity_buffer)
        .map_err(DecisionError::Ambiguity)?;

    let ambiguity = compute_ambiguity_adjusted_payout(&AmbiguityInput {
        p_model_side: input.p_model,
        p_ambiguous_50_50: input.p_ambiguous_50_50,
        p_refund: input.p_refund,
        expected_refund_per_share: input.expected_refund_per_share,
    })
    .map_err(DecisionError::Ambiguity)?;

    let conflict_spread = compute_conflict_spread(&input.module_probabilities);
    let conflict_verdict = if conflict_spread > input.max_conflict_spread {
        ConflictVerdict::SkipInternalConflict
    } else {
        ConflictVerdict::Pass
    };

    let raw_edge = ambiguity.expected_payout_side - input.executable_vwap_price;
    let net_ev_side_per_share = raw_edge
        - input.fee_per_share
        - input.slippage
        - input.latency_buffer
        - input.model_error_buffer
        - input.settlement_ambiguity_buffer;
    let expected_filled_shares =
        (input.order_usd * input.expected_fill_ratio) / input.executable_vwap_price;
    let expected_order_ev = expected_filled_shares * net_ev_side_per_share;

    let (reject_reason, first_failed_gate) =
        first_reject_reason(input, raw_edge, expected_order_ev, &conflict_verdict);

    Ok(DecisionOutput {
        window_key: input.window_key.clone(),
        condition_id: input.condition_id.clone(),
        side: input.side.clone(),
        p_model: input.p_model,
        p_ambiguous_50_50: input.p_ambiguous_50_50,
        p_refund: input.p_refund,
        binary_mass: ambiguity.binary_mass,
        expected_payout_side: ambiguity.expected_payout_side,
        executable_vwap_price: input.executable_vwap_price,
        best_ask: input.best_ask,
        expected_fill_ratio: input.expected_fill_ratio,
        fee_per_share: input.fee_per_share,
        slippage: input.slippage,
        latency_buffer: input.latency_buffer,
        model_error_buffer: input.model_error_buffer,
        settlement_ambiguity_buffer: input.settlement_ambiguity_buffer,
        net_ev_side_per_share,
        expected_order_ev,
        conflict_spread,
        conflict_verdict,
        reject_reason,
        first_failed_gate,
    })
}

pub fn compute_conflict_spread(probabilities: &[f64]) -> f64 {
    let mut min_value: Option<f64> = None;
    let mut max_value: Option<f64> = None;

    for value in probabilities
        .iter()
        .copied()
        .filter(|value| value.is_finite())
    {
        min_value = Some(match min_value {
            Some(current) => current.min(value),
            None => value,
        });
        max_value = Some(match max_value {
            Some(current) => current.max(value),
            None => value,
        });
    }

    match (min_value, max_value) {
        (Some(minimum), Some(maximum)) => maximum - minimum,
        _ => 0.0,
    }
}

fn validate_execution_input(input: &DecisionInput) -> Result<(), DecisionError> {
    let numeric_inputs = [
        input.executable_vwap_price,
        input.best_ask,
        input.expected_fill_ratio,
        input.slippage,
        input.latency_buffer,
        input.model_error_buffer,
        input.order_usd,
    ];
    if numeric_inputs
        .iter()
        .any(|value| !value.is_finite() || *value < 0.0)
        || input.executable_vwap_price <= 0.0
        || input.order_usd <= 0.0
        || input.expected_fill_ratio > 1.0
    {
        return Err(DecisionError::InvalidExecutionInput);
    }
    if input.fee_per_share < 0.0 || !input.fee_per_share.is_finite() {
        return Err(DecisionError::InvalidFee);
    }
    if input.max_conflict_spread < 0.0 || !input.max_conflict_spread.is_finite() {
        return Err(DecisionError::InvalidConflictThreshold);
    }
    Ok(())
}

fn first_reject_reason(
    input: &DecisionInput,
    raw_edge: f64,
    expected_order_ev: f64,
    conflict_verdict: &ConflictVerdict,
) -> (Option<String>, Option<String>) {
    if matches!(conflict_verdict, ConflictVerdict::SkipInternalConflict) {
        return first_failure("GATE_INTERNAL_CONFLICT", "SKIP_INTERNAL_CONFLICT");
    }

    if input.fee_per_share + input.slippage + input.latency_buffer >= raw_edge {
        return first_failure(
            "GATE_FEE_EXECUTION_EDGE",
            "SKIP_FEE_OR_EXECUTION_KILLS_EDGE",
        );
    }

    if expected_order_ev < input.min_expected_order_ev_usd {
        return first_failure("GATE_EXPECTED_ORDER_EV", "SKIP_EXPECTED_ORDER_EV_TOO_LOW");
    }

    (None, None)
}

fn first_failure(gate: &str, reason: &str) -> (Option<String>, Option<String>) {
    (Some(reason.to_string()), Some(gate.to_string()))
}
