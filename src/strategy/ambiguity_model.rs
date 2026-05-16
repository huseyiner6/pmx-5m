use std::fmt;

pub const PROBABILITY_TOLERANCE: f64 = 1e-9;

#[derive(Clone, Debug, PartialEq)]
pub struct AmbiguityInput {
    pub p_model_side: f64,
    pub p_ambiguous_50_50: f64,
    pub p_refund: f64,
    pub expected_refund_per_share: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AmbiguityOutput {
    pub binary_mass: f64,
    pub p_win_side: f64,
    pub p_loss_side: f64,
    pub p_ambiguous_50_50: f64,
    pub p_refund: f64,
    pub expected_refund_per_share: f64,
    pub expected_payout_side: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AmbiguityError {
    NegativeAmbiguityProbability,
    NegativeRefundProbability,
    NegativeAmbiguityHaircut,
    InvalidModelProbability,
    InvalidRefundPayout,
    NegativeBinaryMass,
    ProbabilityMassDoesNotNormalize,
}

impl AmbiguityError {
    pub fn reject_reason(&self) -> &'static str {
        match self {
            Self::NegativeAmbiguityProbability
            | Self::NegativeRefundProbability
            | Self::NegativeAmbiguityHaircut
            | Self::InvalidModelProbability
            | Self::InvalidRefundPayout
            | Self::NegativeBinaryMass
            | Self::ProbabilityMassDoesNotNormalize => "SKIP_INVALID_AMBIGUITY_PARAMETERS",
        }
    }
}

impl fmt::Display for AmbiguityError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NegativeAmbiguityProbability => {
                write!(formatter, "p_ambiguous_50_50 cannot be negative")
            }
            Self::NegativeRefundProbability => write!(formatter, "p_refund cannot be negative"),
            Self::NegativeAmbiguityHaircut => {
                write!(formatter, "settlement ambiguity buffer cannot be negative")
            }
            Self::InvalidModelProbability => {
                write!(formatter, "p_model_side must be between 0 and 1")
            }
            Self::InvalidRefundPayout => {
                write!(
                    formatter,
                    "expected_refund_per_share must be finite and non-negative"
                )
            }
            Self::NegativeBinaryMass => write!(formatter, "binary_mass cannot be negative"),
            Self::ProbabilityMassDoesNotNormalize => {
                write!(formatter, "probability mass does not normalize to 1.0")
            }
        }
    }
}

impl std::error::Error for AmbiguityError {}

pub fn compute_ambiguity_adjusted_payout(
    input: &AmbiguityInput,
) -> Result<AmbiguityOutput, AmbiguityError> {
    if input.p_ambiguous_50_50 < 0.0 {
        return Err(AmbiguityError::NegativeAmbiguityProbability);
    }
    if input.p_refund < 0.0 {
        return Err(AmbiguityError::NegativeRefundProbability);
    }
    if !(0.0..=1.0).contains(&input.p_model_side) || !input.p_model_side.is_finite() {
        return Err(AmbiguityError::InvalidModelProbability);
    }
    if input.expected_refund_per_share < 0.0 || !input.expected_refund_per_share.is_finite() {
        return Err(AmbiguityError::InvalidRefundPayout);
    }

    let binary_mass = 1.0 - input.p_ambiguous_50_50 - input.p_refund;
    if binary_mass < 0.0 {
        return Err(AmbiguityError::NegativeBinaryMass);
    }

    let p_win_side = input.p_model_side * binary_mass;
    let p_loss_side = (1.0 - input.p_model_side) * binary_mass;
    let total = p_win_side + p_loss_side + input.p_ambiguous_50_50 + input.p_refund;
    if (total - 1.0).abs() > PROBABILITY_TOLERANCE {
        return Err(AmbiguityError::ProbabilityMassDoesNotNormalize);
    }

    let expected_payout_side = p_win_side
        + input.p_ambiguous_50_50 * resolved_50_50_payout_per_share()
        + input.p_refund * input.expected_refund_per_share;

    Ok(AmbiguityOutput {
        binary_mass,
        p_win_side,
        p_loss_side,
        p_ambiguous_50_50: input.p_ambiguous_50_50,
        p_refund: input.p_refund,
        expected_refund_per_share: input.expected_refund_per_share,
        expected_payout_side,
    })
}

pub fn validate_settlement_ambiguity_buffer(buffer: f64) -> Result<(), AmbiguityError> {
    if buffer < 0.0 || !buffer.is_finite() {
        Err(AmbiguityError::NegativeAmbiguityHaircut)
    } else {
        Ok(())
    }
}

pub fn resolved_50_50_payout_per_share() -> f64 {
    0.50
}

pub fn default_refund_probability() -> f64 {
    0.0
}

pub fn apply_basis_probability_shrink(p_up_binary: f64, multiplier: f64) -> f64 {
    let bounded_multiplier = multiplier.clamp(0.0, 1.0);
    (0.5 + (p_up_binary - 0.5) * bounded_multiplier).clamp(0.01, 0.99)
}
