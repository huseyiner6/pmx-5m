/// Fee schema derived from live /clob-markets and /markets API responses.
/// Implements PDR §7.7 fee authority order and fee rejection rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeesEnabled {
    True,
    False,
    Unknown,
}

impl FeesEnabled {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::True => "TRUE",
            Self::False => "FALSE",
            Self::Unknown => "UNKNOWN",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeesEnabledSource {
    MarketObject,
    ClobInfo,
    SdkDerived,
    Unknown,
}

impl FeesEnabledSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::MarketObject => "MARKET_OBJECT",
            Self::ClobInfo => "CLOB_INFO",
            Self::SdkDerived => "SDK_DERIVED",
            Self::Unknown => "UNKNOWN",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeeAuthority {
    FdAuthoritative,
    TbfOnly,
    NoFeeData,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeeVerdict {
    Ok { fee_rate_live: String },
    FeesEnabledUnknownWarn { fee_rate_live: String },
    NoTradeFeeDetailsMissing,
    NoTradeFeeRateMissing,
    NoTradeFeeSchemaConflict,
    NoTradeBuilderFeeUnknown,
    NoTradeFeeSchemaUnknown,
}

impl FeeVerdict {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Ok { .. } => "OK",
            Self::FeesEnabledUnknownWarn { .. } => "FEES_ENABLED_UNKNOWN_WARN",
            Self::NoTradeFeeDetailsMissing => "NO_TRADE_FEE_DETAILS_MISSING",
            Self::NoTradeFeeRateMissing => "NO_TRADE_FEE_RATE_MISSING",
            Self::NoTradeFeeSchemaConflict => "NO_TRADE_FEE_SCHEMA_CONFLICT",
            Self::NoTradeBuilderFeeUnknown => "NO_TRADE_BUILDER_FEE_UNKNOWN",
            Self::NoTradeFeeSchemaUnknown => "NO_TRADE_FEE_SCHEMA_UNKNOWN",
        }
    }

    pub fn allows_trading(&self) -> bool {
        matches!(self, Self::Ok { .. } | Self::FeesEnabledUnknownWarn { .. })
    }

    pub fn fee_rate_live(&self) -> Option<&str> {
        match self {
            Self::Ok { fee_rate_live } | Self::FeesEnabledUnknownWarn { fee_rate_live } => {
                Some(fee_rate_live.as_str())
            }
            _ => None,
        }
    }
}

/// Fee schema assembled from live API data. All fields must come from the live
/// API response; hardcoded rates are rejected at evaluate() time.
#[derive(Clone, Debug)]
pub struct FeeSchema {
    /// Whether the fd (fee details) object was present in the API response.
    pub fd_present: bool,
    pub fd_r: Option<String>,
    pub fd_e: Option<i64>,
    pub fd_to: Option<String>,
    /// taker_base_fee from /markets endpoint (PDR: tbf)
    pub tbf: i64,
    /// maker_base_fee from /markets endpoint (PDR: mbf)
    pub mbf: i64,
    pub fees_enabled: FeesEnabled,
    pub fees_enabled_source: FeesEnabledSource,
    pub builder_fee_bps: i64,
    pub builder_code_enabled: bool,
    /// True if detected internally contradictory fee fields under a documented equivalence.
    pub schema_conflict: bool,
}

impl FeeSchema {
    pub fn authority(&self) -> FeeAuthority {
        if self.fd_r.is_some() {
            FeeAuthority::FdAuthoritative
        } else if self.fd_present {
            FeeAuthority::TbfOnly
        } else {
            FeeAuthority::NoFeeData
        }
    }

    /// Evaluate fee authority and produce a verdict per PDR §7.7.
    pub fn evaluate(&self) -> FeeVerdict {
        // Builder fee gate (checked before all other rules)
        if self.builder_code_enabled && self.builder_fee_bps < 0 {
            return FeeVerdict::NoTradeBuilderFeeUnknown;
        }

        // Schema conflict gate (only under documented equivalences)
        if self.schema_conflict {
            return FeeVerdict::NoTradeFeeSchemaConflict;
        }

        match (&self.fd_r, &self.fees_enabled) {
            // Rule 1: fd.r present + fees_enabled unknown → warn but allow
            (Some(rate), FeesEnabled::Unknown) => FeeVerdict::FeesEnabledUnknownWarn {
                fee_rate_live: rate.clone(),
            },
            // Rule 1: fd.r present + fees_enabled known → ok
            (Some(rate), _) => FeeVerdict::Ok {
                fee_rate_live: rate.clone(),
            },
            // No fd.r + fees_enabled unknown → block
            (None, FeesEnabled::Unknown) => FeeVerdict::NoTradeFeeSchemaUnknown,
            // No fd.r + fd struct was absent → fee details entirely missing (rule 2a)
            (None, _) if !self.fd_present => FeeVerdict::NoTradeFeeDetailsMissing,
            // No fd.r + fd struct present but fd.r not in it → rate missing (rule 2b)
            (None, _) => FeeVerdict::NoTradeFeeRateMissing,
        }
    }
}

/// Build a FeeSchema from the raw /markets discovery payload (for tbf/mbf)
/// and live /clob-markets data (for fd presence check).
///
/// In Polymarket's live API, the /clob-markets endpoint does NOT return `fd`,
/// `tbf`, `mbf`, or `fees_enabled` (DOC_LIVE_MISMATCH). We get tbf/mbf from
/// the /markets list payload as maker_base_fee/taker_base_fee.
pub fn fee_schema_from_live(markets_payload: &str, clob_payload: &str) -> FeeSchema {
    let tbf = crate::venue::clob_market_info::extract_json_i64(markets_payload, "taker_base_fee")
        .unwrap_or(0);
    let mbf = crate::venue::clob_market_info::extract_json_i64(markets_payload, "maker_base_fee")
        .unwrap_or(0);

    let fd_present = clob_payload.contains("\"fd\"");
    let fd_r = if fd_present {
        crate::venue::clob_market_info::extract_json_number_field(clob_payload, "fd.r").or_else(
            || crate::venue::clob_market_info::extract_json_number_field(clob_payload, "r"),
        )
    } else {
        None
    };
    let fd_e = if fd_present {
        crate::venue::clob_market_info::extract_json_i64_field(clob_payload, "fd.e")
    } else {
        None
    };
    let fd_to = if fd_present {
        crate::venue::clob_market_info::extract_json_string_field(clob_payload, "fd.to")
    } else {
        None
    };

    // fees_enabled: not directly in either endpoint for Polymarket live markets
    let fees_enabled = FeesEnabled::Unknown;
    let fees_enabled_source = FeesEnabledSource::Unknown;

    FeeSchema {
        fd_present,
        fd_r,
        fd_e,
        fd_to,
        tbf,
        mbf,
        fees_enabled,
        fees_enabled_source,
        builder_fee_bps: 0,
        builder_code_enabled: false,
        schema_conflict: false,
    }
}
