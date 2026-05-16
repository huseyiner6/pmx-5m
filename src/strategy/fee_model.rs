use crate::venue::fee_schema::{FeeSchema, FeeVerdict, FeesEnabled, FeesEnabledSource};
use std::fmt;

/// Tracks the provenance of a FeeModelInput. Hardcoded inputs are rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeeModelInputSource {
    LiveApi,
    Hardcoded,
}

/// Complete fee model input assembled from live market data. PDR §7.7.
/// Must be constructed via from_live_schema(); hardcoded construction is rejected.
#[derive(Clone, Debug)]
pub struct FeeModelInput {
    pub condition_id: String,
    pub fee_schema_version: String,
    pub fd_r: Option<String>,
    pub fd_e: Option<i64>,
    pub fd_to: Option<String>,
    pub tbf: i64,
    pub mbf: i64,
    pub fees_enabled: FeesEnabled,
    pub fees_enabled_source: FeesEnabledSource,
    pub builder_fee_bps: i64,
    pub builder_code_enabled: bool,
    pub source_payload_hash: String,
    pub observed_at: i64,
    source: FeeModelInputSource,
}

impl FeeModelInput {
    pub fn from_live_schema(
        condition_id: String,
        schema: &FeeSchema,
        observed_at: i64,
        source_payload_hash: String,
    ) -> Self {
        Self {
            condition_id,
            fee_schema_version: "v1".to_string(),
            fd_r: schema.fd_r.clone(),
            fd_e: schema.fd_e,
            fd_to: schema.fd_to.clone(),
            tbf: schema.tbf,
            mbf: schema.mbf,
            fees_enabled: schema.fees_enabled.clone(),
            fees_enabled_source: schema.fees_enabled_source.clone(),
            builder_fee_bps: schema.builder_fee_bps,
            builder_code_enabled: schema.builder_code_enabled,
            source_payload_hash,
            observed_at,
            source: FeeModelInputSource::LiveApi,
        }
    }

    /// Construct with a hardcoded rate — always fails validate(). Used in tests to
    /// verify that hardcoded rates are rejected per PDR "No hardcoded production fee rate."
    pub fn from_hardcoded_rate(
        fee_rate: String,
        condition_id: String,
        observed_at: i64,
        source_payload_hash: String,
    ) -> Self {
        Self {
            condition_id,
            fee_schema_version: "v1".to_string(),
            fd_r: Some(fee_rate),
            fd_e: None,
            fd_to: None,
            tbf: 0,
            mbf: 0,
            fees_enabled: FeesEnabled::True,
            fees_enabled_source: FeesEnabledSource::Unknown,
            builder_fee_bps: 0,
            builder_code_enabled: false,
            source_payload_hash,
            observed_at,
            source: FeeModelInputSource::Hardcoded,
        }
    }

    /// Validate that this input was built from live API data and not hardcoded.
    pub fn validate(&self) -> Result<(), String> {
        if self.source == FeeModelInputSource::Hardcoded {
            return Err("NO_HARDCODED_PRODUCTION_FEE_RATE".to_string());
        }
        Ok(())
    }

    /// Evaluate the fee verdict using the live fee schema.
    pub fn evaluate(&self) -> FeeVerdict {
        if self.source == FeeModelInputSource::Hardcoded {
            return FeeVerdict::NoTradeFeeSchemaConflict;
        }
        let schema = FeeSchema {
            fd_present: self.fd_r.is_some() || self.fd_e.is_some() || self.fd_to.is_some(),
            fd_r: self.fd_r.clone(),
            fd_e: self.fd_e,
            fd_to: self.fd_to.clone(),
            tbf: self.tbf,
            mbf: self.mbf,
            fees_enabled: self.fees_enabled.clone(),
            fees_enabled_source: self.fees_enabled_source.clone(),
            builder_fee_bps: self.builder_fee_bps,
            builder_code_enabled: self.builder_code_enabled,
            schema_conflict: false,
        };
        schema.evaluate()
    }
}

/// Validate that an order size meets the minimum order size requirement.
pub fn validate_order_size(order_size: i64, mos: i64) -> Result<(), String> {
    if order_size < mos {
        Err(format!(
            "order size {order_size} is below minimum order size {mos}"
        ))
    } else {
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeeModelError {
    HardcodedRate,
    FeeSchemaUnknown,
    FeeSchemaNotTradable(String),
    FeeRateInvalid,
    PriceInvalid,
}

impl FeeModelError {
    pub fn reject_reason(&self) -> &'static str {
        match self {
            Self::HardcodedRate => "NO_HARDCODED_PRODUCTION_FEE_RATE",
            Self::FeeSchemaUnknown => "NO_TRADE_FEE_SCHEMA_UNKNOWN",
            Self::FeeSchemaNotTradable(_) => "NO_TRADE_FEE_SCHEMA_UNKNOWN",
            Self::FeeRateInvalid => "NO_TRADE_FEE_RATE_MISSING",
            Self::PriceInvalid => "SKIP_INVALID_EXECUTION_INPUT",
        }
    }
}

impl fmt::Display for FeeModelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HardcodedRate => write!(formatter, "hardcoded fee rates are rejected"),
            Self::FeeSchemaUnknown => write!(formatter, "fee schema unknown"),
            Self::FeeSchemaNotTradable(verdict) => {
                write!(formatter, "fee schema verdict blocks trade: {verdict}")
            }
            Self::FeeRateInvalid => write!(formatter, "fee_rate_live is invalid"),
            Self::PriceInvalid => write!(formatter, "executable_vwap_price is invalid"),
        }
    }
}

impl std::error::Error for FeeModelError {}

pub fn compute_fee_per_share(
    input: &FeeModelInput,
    executable_vwap_price: f64,
) -> Result<f64, FeeModelError> {
    if executable_vwap_price <= 0.0
        || executable_vwap_price >= 1.0
        || !executable_vwap_price.is_finite()
    {
        return Err(FeeModelError::PriceInvalid);
    }

    input.validate().map_err(|_| FeeModelError::HardcodedRate)?;
    let verdict = input.evaluate();
    let fee_rate_live = match verdict {
        FeeVerdict::Ok { ref fee_rate_live }
        | FeeVerdict::FeesEnabledUnknownWarn { ref fee_rate_live } => fee_rate_live.as_str(),
        FeeVerdict::NoTradeFeeSchemaUnknown => return Err(FeeModelError::FeeSchemaUnknown),
        other => {
            return Err(FeeModelError::FeeSchemaNotTradable(
                other.as_str().to_string(),
            ))
        }
    };

    let fee_rate = fee_rate_live
        .parse::<f64>()
        .map_err(|_| FeeModelError::FeeRateInvalid)?;
    if fee_rate < 0.0 || !fee_rate.is_finite() {
        return Err(FeeModelError::FeeRateInvalid);
    }

    Ok(fee_rate * executable_vwap_price * (1.0 - executable_vwap_price))
}

/// Validate that a price string is aligned to the tick size.
/// Both price_str and mts_str are decimal strings (e.g. "0.50", "0.01").
pub fn validate_tick_size(price_str: &str, mts_str: &str) -> Result<(), String> {
    let price_dec = count_decimal_places(price_str);
    let mts_dec = count_decimal_places(mts_str);
    let scale = price_dec.max(mts_dec);

    let price_int =
        to_scaled_int(price_str, scale).ok_or_else(|| format!("invalid price: {price_str}"))?;
    let mts_int =
        to_scaled_int(mts_str, scale).ok_or_else(|| format!("invalid tick size: {mts_str}"))?;

    if mts_int == 0 {
        return Err("tick size is zero".to_string());
    }
    if price_int % mts_int != 0 {
        return Err(format!(
            "price {price_str} is not aligned to tick size {mts_str}"
        ));
    }
    Ok(())
}

fn count_decimal_places(s: &str) -> u32 {
    s.find('.').map(|p| (s.len() - p - 1) as u32).unwrap_or(0)
}

fn to_scaled_int(s: &str, scale: u32) -> Option<i64> {
    let (int_part, frac_part) = s
        .find('.')
        .map(|p| (&s[..p], &s[p + 1..]))
        .unwrap_or((s, ""));

    let current_frac_len = frac_part.len() as u32;
    let extra_zeros = scale.saturating_sub(current_frac_len);
    let combined = format!(
        "{}{}{}",
        int_part,
        frac_part,
        "0".repeat(extra_zeros as usize)
    );
    combined.parse::<i64>().ok()
}
