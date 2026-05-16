/// Persistent record of a reference feed snapshot.
///
/// Stored in the `reference_snapshots` table (migration 0005).
/// age_ms is derived at snapshot time and stored for audit; it is never recomputed from
/// stored timestamps, since the clock used at capture time may differ from a later reader.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReferenceSnapshotRecord {
    pub run_id: String,
    /// Feed source identifier, e.g. "chainlink_rtds_btc_usd" or "binance_btcusdt".
    pub source: String,
    /// Price in USD as a decimal string (avoids floating-point serialization drift).
    pub price_usd: String,
    /// Feed tick's own timestamp in milliseconds.
    pub timestamp_ms: i64,
    /// When we captured this snapshot (exchange-calibrated or monotonic clock).
    pub snapshot_at_ms: i64,
    /// Computed age: snapshot_at_ms − timestamp_ms. Stored at capture time.
    pub age_ms: i64,
    /// FRESH, STALE, or DISCONNECTED.
    pub status: String,
    /// Reason string when status is STALE or DISCONNECTED.
    pub staleness_reason: Option<String>,
    pub raw_payload_hash: String,
}
