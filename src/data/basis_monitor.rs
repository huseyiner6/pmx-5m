/// Basis monitor — spread between Chainlink reference and CEX mid-price.
///
/// basis_bps > 15      → SKIP_BASIS_ABOVE_THRESHOLD (reject trade)
/// 5 < basis_bps ≤ 15  → MID_BASIS_SHRINK_REQUIRED (shrink probability toward 0.5)
/// basis_bps ≤ 5       → BASIS_CLEAN (proceed normally)
/// Lower bound for the mid-basis shrink region (exclusive).
pub const BASIS_SHRINK_LOWER_BPS: i64 = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BasisVerdict {
    Clean,
    /// Probability must be shrunk toward 0.5 before further edge evaluation.
    MidBasisShrinkRequired,
    /// Trade must be rejected — basis is too wide.
    SkipAboveThreshold,
}

impl BasisVerdict {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Clean => "BASIS_CLEAN",
            Self::MidBasisShrinkRequired => "MID_BASIS_SHRINK_REQUIRED",
            Self::SkipAboveThreshold => "SKIP_BASIS_ABOVE_THRESHOLD",
        }
    }

    pub fn rejects_trade(&self) -> bool {
        matches!(self, Self::SkipAboveThreshold)
    }

    pub fn requires_probability_shrink(&self) -> bool {
        matches!(self, Self::MidBasisShrinkRequired)
    }
}

/// Compute basis in basis points between two prices.
/// Returns `i64::MAX` if either price is non-positive (treated as infinite basis).
pub fn compute_basis_bps(reference_price: f64, cex_price: f64) -> i64 {
    if reference_price <= 0.0 || cex_price <= 0.0 {
        return i64::MAX;
    }
    let mid = (reference_price + cex_price) / 2.0;
    let diff = (reference_price - cex_price).abs();
    ((diff / mid) * 10_000.0).round() as i64
}

/// Evaluate basis verdict given a computed basis and the configured maximum.
pub fn evaluate_basis(basis_bps: i64, max_basis_bps: i64) -> BasisVerdict {
    if basis_bps > max_basis_bps {
        BasisVerdict::SkipAboveThreshold
    } else if basis_bps > BASIS_SHRINK_LOWER_BPS {
        BasisVerdict::MidBasisShrinkRequired
    } else {
        BasisVerdict::Clean
    }
}
