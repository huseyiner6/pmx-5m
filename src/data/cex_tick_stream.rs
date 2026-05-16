/// CEX tick stream — high-frequency, used for realized volatility estimation.
///
/// CEX ticks (e.g. Binance BTC/USDT trades) provide the high-frequency price feed
/// needed to compute realized volatility. They are NOT used as the settlement reference;
/// that role belongs exclusively to Chainlink/RTDS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CexTickStatus {
    Fresh,
    Stale,
    Disconnected,
}

impl CexTickStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Fresh => "CEX_TICK_FRESH",
            Self::Stale => "CEX_TICK_STALE",
            Self::Disconnected => "CEX_TICK_DISCONNECTED",
        }
    }
}

/// A single high-frequency price tick from a CEX feed.
#[derive(Clone, Debug)]
pub struct CexTick {
    pub price_usd: f64,
    /// Tick exchange timestamp (required — missing timestamp is always rejected).
    pub timestamp_ms: i64,
    /// When we observed this tick, calibrated to exchange/monotonic clock.
    pub observed_at_ms: i64,
}

impl CexTick {
    pub fn age_ms(&self, now_ms: i64) -> i64 {
        now_ms.saturating_sub(self.timestamp_ms)
    }

    pub fn feed_status(&self, max_age_ms: i64, now_ms: i64) -> CexTickStatus {
        if self.age_ms(now_ms) > max_age_ms {
            CexTickStatus::Stale
        } else {
            CexTickStatus::Fresh
        }
    }

    pub fn stale_rejects_trade(&self, max_age_ms: i64, now_ms: i64) -> bool {
        self.feed_status(max_age_ms, now_ms) != CexTickStatus::Fresh
    }

    /// CEX ticks are high-frequency and suitable for realized volatility estimation.
    pub fn suitable_for_volatility(&self) -> bool {
        true
    }
}

/// Feed snapshot from raw venue payload.
/// `timestamp_ms: None` means missing timestamp — always rejected.
#[derive(Clone, Debug)]
pub struct CexFeedSnapshot {
    pub price_usd: f64,
    pub timestamp_ms: Option<i64>,
    pub source: String,
}

impl CexFeedSnapshot {
    pub fn is_valid(&self) -> bool {
        self.timestamp_ms.is_some()
    }

    pub fn to_tick(&self, observed_at_ms: i64) -> Option<CexTick> {
        Some(CexTick {
            price_usd: self.price_usd,
            timestamp_ms: self.timestamp_ms?,
            observed_at_ms,
        })
    }
}
