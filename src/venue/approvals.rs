/// CTFEXCHANGE approval status check.
///
/// Missing or unknown approval blocks live orders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApprovalsStatus {
    Approved,
    Missing,
    Unknown,
}

impl ApprovalsStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Approved => "APPROVALS_APPROVED",
            Self::Missing => "APPROVALS_MISSING",
            Self::Unknown => "APPROVALS_UNKNOWN",
        }
    }

    pub fn blocks_live_orders(&self) -> bool {
        !matches!(self, Self::Approved)
    }
}

pub trait ApprovalsGuard {
    fn check(&self) -> ApprovalsStatus;
}

pub struct FixtureApprovalsGuard {
    pub status: ApprovalsStatus,
}

impl ApprovalsGuard for FixtureApprovalsGuard {
    fn check(&self) -> ApprovalsStatus {
        self.status.clone()
    }
}

/// pUSD collateral balance check.
///
/// Insufficient balance blocks live orders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PUsdBalanceStatus {
    Sufficient,
    Insufficient,
    Unknown,
}

impl PUsdBalanceStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Sufficient => "PUSD_BALANCE_SUFFICIENT",
            Self::Insufficient => "PUSD_BALANCE_INSUFFICIENT",
            Self::Unknown => "PUSD_BALANCE_UNKNOWN",
        }
    }

    pub fn blocks_live_orders(&self) -> bool {
        !matches!(self, Self::Sufficient)
    }
}

pub trait PUsdBalanceGuard {
    fn check(&self) -> PUsdBalanceStatus;
}

pub struct FixturePUsdBalanceGuard {
    pub status: PUsdBalanceStatus,
}

impl PUsdBalanceGuard for FixturePUsdBalanceGuard {
    fn check(&self) -> PUsdBalanceStatus {
        self.status.clone()
    }
}
