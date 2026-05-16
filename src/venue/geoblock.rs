/// Geoblock hard verdict — §7.5 PDR.
///
/// BLOCKED/UNKNOWN/ENDPOINT_UNAVAILABLE all block live orders.
/// Only ALLOWED continues preflight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GeoblockStatus {
    Allowed,
    Blocked,
    Unknown,
    EndpointUnavailable,
}

impl GeoblockStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Allowed => "GEOBLOCK_ALLOWED",
            Self::Blocked => "GEOBLOCK_BLOCKED",
            Self::Unknown => "GEOBLOCK_UNKNOWN",
            Self::EndpointUnavailable => "GEOBLOCK_ENDPOINT_UNAVAILABLE",
        }
    }

    pub fn blocks_live_orders(&self) -> bool {
        !matches!(self, Self::Allowed)
    }

    pub fn evaluate(&self) -> GeoblockVerdict {
        match self {
            Self::Allowed => GeoblockVerdict::Proceed,
            Self::Blocked => GeoblockVerdict::BlockedByOperatorGeography,
            Self::Unknown => GeoblockVerdict::BlockedGeoblockUnknown,
            Self::EndpointUnavailable => GeoblockVerdict::BlockedEndpointUnavailable,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GeoblockVerdict {
    Proceed,
    /// GEOBLOCK_BLOCKED → write STOP_TRADING; no VPN/proxy workaround allowed.
    BlockedByOperatorGeography,
    /// GEOBLOCK_UNKNOWN → block live canary.
    BlockedGeoblockUnknown,
    /// GEOBLOCK_ENDPOINT_UNAVAILABLE → block live canary.
    BlockedEndpointUnavailable,
}

impl GeoblockVerdict {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Proceed => "PROCEED",
            Self::BlockedByOperatorGeography => "BLOCKED_BY_OPERATOR_GEOGRAPHY",
            Self::BlockedGeoblockUnknown => "BLOCKED_GEOBLOCK_UNKNOWN",
            Self::BlockedEndpointUnavailable => "BLOCKED_ENDPOINT_UNAVAILABLE",
        }
    }

    pub fn blocks_live_orders(&self) -> bool {
        !matches!(self, Self::Proceed)
    }

    /// Only BLOCKED writes a STOP_TRADING file; UNKNOWN/UNAVAILABLE do not.
    pub fn requires_stop_trading(&self) -> bool {
        matches!(self, Self::BlockedByOperatorGeography)
    }
}

pub trait GeoblockGuard {
    fn check(&self) -> GeoblockStatus;
}

pub struct FixtureGeoblockGuard {
    pub status: GeoblockStatus,
}

impl GeoblockGuard for FixtureGeoblockGuard {
    fn check(&self) -> GeoblockStatus {
        self.status.clone()
    }
}
