use crate::time::ntp_monitor::NtpSyncStatus;
use std::fmt;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClockSample {
    pub run_id: String,
    pub os_time_ms: i64,
    pub polymarket_server_time_ms: Option<i64>,
    pub http_date_time_ms: Option<i64>,
    pub exchange_offset_ms: Option<i64>,
    pub ntp_sync_status: NtpSyncStatus,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum ExchangeTimeError {
    ClockSampleMissingOffset,
    ClockSampleStale { age_ms: i64, max_age_ms: i64 },
}

impl fmt::Display for ExchangeTimeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ClockSampleMissingOffset => {
                write!(formatter, "clock sample lacks exchange offset")
            }
            Self::ClockSampleStale { age_ms, max_age_ms } => write!(
                formatter,
                "clock sample is stale: age_ms={age_ms}, max_age_ms={max_age_ms}"
            ),
        }
    }
}

impl std::error::Error for ExchangeTimeError {}

pub fn server_time_offset_ms(os_time_ms: i64, server_time_ms: i64) -> i64 {
    server_time_ms - os_time_ms
}

pub fn exchange_now_ms(os_time_ms: i64, exchange_offset_ms: i64) -> i64 {
    os_time_ms + exchange_offset_ms
}

pub fn time_remaining_s(market_end_time_ms: i64, os_now_ms: i64, exchange_offset_ms: i64) -> i64 {
    (market_end_time_ms - exchange_now_ms(os_now_ms, exchange_offset_ms)) / 1000
}

pub fn sample_age_ms(now_ms: i64, sample_created_at_ms: i64) -> i64 {
    now_ms - sample_created_at_ms
}

pub fn ensure_fresh_sample(
    now_ms: i64,
    sample_created_at_ms: i64,
    max_age_ms: i64,
) -> Result<(), ExchangeTimeError> {
    let age_ms = sample_age_ms(now_ms, sample_created_at_ms);
    if age_ms > max_age_ms {
        Err(ExchangeTimeError::ClockSampleStale { age_ms, max_age_ms })
    } else {
        Ok(())
    }
}

pub fn exchange_now_from_sample(sample: &ClockSample) -> Result<i64, ExchangeTimeError> {
    match sample.exchange_offset_ms {
        Some(offset_ms) => Ok(exchange_now_ms(sample.os_time_ms, offset_ms)),
        None => Err(ExchangeTimeError::ClockSampleMissingOffset),
    }
}
