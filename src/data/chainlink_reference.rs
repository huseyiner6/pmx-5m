/// Chainlink/RTDS reference feed — settlement-aligned, NOT for volatility.
///
/// Chainlink updates are sparse (heartbeat ~1h or 0.5% deviation). They are valid
/// as a settlement reference price but must never be used to estimate volatility.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChainlinkFeedStatus {
    Fresh,
    Stale,
    Disconnected,
}

impl ChainlinkFeedStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Fresh => "CHAINLINK_FRESH",
            Self::Stale => "CHAINLINK_STALE",
            Self::Disconnected => "CHAINLINK_DISCONNECTED",
        }
    }
}

/// A Chainlink price tick received from the RTDS websocket.
#[derive(Clone, Debug)]
pub struct ChainlinkTick {
    /// Settlement reference price in USD.
    pub price_usd: f64,
    /// Tick's own on-chain/feed timestamp (required — feed without timestamp is rejected).
    pub timestamp_ms: i64,
    /// When we observed this tick, calibrated to exchange/monotonic clock.
    pub observed_at_ms: i64,
}

impl ChainlinkTick {
    pub fn age_ms(&self, now_ms: i64) -> i64 {
        now_ms.saturating_sub(self.timestamp_ms)
    }

    pub fn feed_status(&self, max_age_ms: i64, now_ms: i64) -> ChainlinkFeedStatus {
        if self.age_ms(now_ms) > max_age_ms {
            ChainlinkFeedStatus::Stale
        } else {
            ChainlinkFeedStatus::Fresh
        }
    }

    pub fn stale_rejects_trade(&self, max_age_ms: i64, now_ms: i64) -> bool {
        self.feed_status(max_age_ms, now_ms) != ChainlinkFeedStatus::Fresh
    }

    /// Chainlink ticks are settlement-reference only; sparse feed must NOT produce sigma.
    pub fn suitable_for_volatility(&self) -> bool {
        false
    }
}

/// Feed snapshot for constructing a tick from raw venue payload.
/// `timestamp_ms: None` means the feed payload was missing a timestamp — always rejected.
#[derive(Clone, Debug)]
pub struct ChainlinkFeedSnapshot {
    pub price_usd: f64,
    pub timestamp_ms: Option<i64>,
    pub source: String,
}

impl ChainlinkFeedSnapshot {
    pub fn is_valid(&self) -> bool {
        self.timestamp_ms.is_some()
    }

    pub fn to_tick(&self, observed_at_ms: i64) -> Option<ChainlinkTick> {
        Some(ChainlinkTick {
            price_usd: self.price_usd,
            timestamp_ms: self.timestamp_ms?,
            observed_at_ms,
        })
    }
}

/// Represents a RTDS websocket disconnection event.
/// A disconnect always marks the feed stale and blocks trade.
#[derive(Clone, Debug)]
pub struct RtdsDisconnect {
    pub disconnected_at_ms: i64,
}

impl RtdsDisconnect {
    pub fn feed_status(&self) -> ChainlinkFeedStatus {
        ChainlinkFeedStatus::Disconnected
    }

    pub fn stale_rejects_trade(&self) -> bool {
        true
    }
}
