use crate::venue::orderbook::PriceLevel;
use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub struct VwapInput<'a> {
    pub asks: &'a [PriceLevel],
    pub order_usd: f64,
    pub min_expected_fill_ratio: f64,
    pub max_slippage: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VwapResult {
    pub executable_vwap_price: f64,
    pub best_ask: f64,
    pub expected_fill_ratio: f64,
    pub filled_usd: f64,
    pub filled_shares: f64,
    pub slippage: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum VwapError {
    EmptyAskBook,
    InvalidOrderSize,
    InsufficientDepth {
        expected_fill_ratio: f64,
    },
    ExpectedFillRatioBelowMinimum {
        expected_fill_ratio: f64,
        minimum: f64,
    },
    SlippageAboveMaximum {
        slippage: f64,
        maximum: f64,
    },
}

impl VwapError {
    pub fn reject_reason(&self) -> &'static str {
        match self {
            Self::EmptyAskBook | Self::InvalidOrderSize | Self::InsufficientDepth { .. } => {
                "SKIP_INSUFFICIENT_BOOK_DEPTH"
            }
            Self::ExpectedFillRatioBelowMinimum { .. } => "SKIP_EXPECTED_FILL_RATIO_BELOW_90",
            Self::SlippageAboveMaximum { .. } => "SKIP_SLIPPAGE_ABOVE_1C",
        }
    }
}

impl fmt::Display for VwapError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyAskBook => write!(formatter, "ask book is empty"),
            Self::InvalidOrderSize => write!(formatter, "order_usd must be positive"),
            Self::InsufficientDepth {
                expected_fill_ratio,
            } => write!(
                formatter,
                "book depth insufficient, expected_fill_ratio={expected_fill_ratio:.6}"
            ),
            Self::ExpectedFillRatioBelowMinimum {
                expected_fill_ratio,
                minimum,
            } => write!(
                formatter,
                "expected_fill_ratio {expected_fill_ratio:.6} below minimum {minimum:.6}"
            ),
            Self::SlippageAboveMaximum { slippage, maximum } => {
                write!(
                    formatter,
                    "slippage {slippage:.6} above maximum {maximum:.6}"
                )
            }
        }
    }
}

impl std::error::Error for VwapError {}

pub fn compute_executable_vwap(input: &VwapInput<'_>) -> Result<VwapResult, VwapError> {
    if input.order_usd <= 0.0 || !input.order_usd.is_finite() {
        return Err(VwapError::InvalidOrderSize);
    }
    let best_ask = match input.asks.first() {
        Some(level) if level.price > 0.0 && level.size > 0.0 => level.price,
        _ => return Err(VwapError::EmptyAskBook),
    };

    let mut remaining_usd = input.order_usd;
    let mut filled_usd = 0.0_f64;
    let mut filled_shares = 0.0_f64;

    for level in input.asks {
        if level.price <= 0.0 || level.size <= 0.0 {
            continue;
        }
        let level_notional = level.price * level.size;
        let take_usd = remaining_usd.min(level_notional);
        if take_usd <= 0.0 {
            break;
        }
        filled_usd += take_usd;
        filled_shares += take_usd / level.price;
        remaining_usd -= take_usd;
        if remaining_usd <= f64::EPSILON {
            break;
        }
    }

    if filled_usd <= 0.0 || filled_shares <= 0.0 {
        return Err(VwapError::InsufficientDepth {
            expected_fill_ratio: 0.0,
        });
    }

    let expected_fill_ratio = (filled_usd / input.order_usd).min(1.0);
    if expected_fill_ratio < input.min_expected_fill_ratio {
        return Err(VwapError::ExpectedFillRatioBelowMinimum {
            expected_fill_ratio,
            minimum: input.min_expected_fill_ratio,
        });
    }
    if expected_fill_ratio < 1.0 {
        return Err(VwapError::InsufficientDepth {
            expected_fill_ratio,
        });
    }

    let executable_vwap_price = filled_usd / filled_shares;
    let slippage = executable_vwap_price - best_ask;
    if slippage > input.max_slippage {
        return Err(VwapError::SlippageAboveMaximum {
            slippage,
            maximum: input.max_slippage,
        });
    }

    Ok(VwapResult {
        executable_vwap_price,
        best_ask,
        expected_fill_ratio,
        filled_usd,
        filled_shares,
        slippage,
    })
}
