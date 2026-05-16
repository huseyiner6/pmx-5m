/// Gas balance readiness check.
///
/// Insufficient gas blocks redemption but does NOT block shadow/discovery runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GasBalanceStatus {
    Sufficient,
    Insufficient,
    Unknown,
}

impl GasBalanceStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Sufficient => "GAS_SUFFICIENT",
            Self::Insufficient => "GAS_INSUFFICIENT",
            Self::Unknown => "GAS_UNKNOWN",
        }
    }

    pub fn blocks_redemption(&self) -> bool {
        matches!(self, Self::Insufficient | Self::Unknown)
    }

    pub fn blocks_shadow(&self) -> bool {
        false
    }
}

pub trait GasBalanceGuard {
    fn check(&self) -> GasBalanceStatus;
}

pub struct FixtureGasBalanceGuard {
    pub status: GasBalanceStatus,
}

impl GasBalanceGuard for FixtureGasBalanceGuard {
    fn check(&self) -> GasBalanceStatus {
        self.status.clone()
    }
}
