use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServerTimeObservation {
    pub os_time_ms: i64,
    pub server_time_ms: i64,
    pub rtt_ms: i64,
    pub exchange_offset_ms: i64,
}

impl ServerTimeObservation {
    pub fn from_parts(os_time_ms: i64, server_time_ms: i64, rtt_ms: i64) -> Self {
        Self {
            os_time_ms,
            server_time_ms,
            rtt_ms,
            exchange_offset_ms: crate::time::exchange_time::server_time_offset_ms(
                os_time_ms,
                server_time_ms,
            ),
        }
    }
}

#[derive(Debug)]
pub enum ServerTimeError {
    LiveReadonlyDisabled,
    SystemTimeUnavailable,
    ResponseMissingTimestamp,
    TimestampOutOfRange,
}

impl fmt::Display for ServerTimeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LiveReadonlyDisabled => write!(formatter, "PMX5M_LIVE_READONLY is not enabled"),
            Self::SystemTimeUnavailable => write!(formatter, "system time is before Unix epoch"),
            Self::ResponseMissingTimestamp => write!(formatter, "/time response lacks timestamp"),
            Self::TimestampOutOfRange => write!(formatter, "/time timestamp is out of range"),
        }
    }
}

impl std::error::Error for ServerTimeError {}

pub fn parse_server_time_ms(body: &str) -> Result<i64, ServerTimeError> {
    let digits = body
        .chars()
        .filter(|character| character.is_ascii_digit())
        .collect::<String>();

    if digits.is_empty() {
        return Err(ServerTimeError::ResponseMissingTimestamp);
    }

    let parsed = digits
        .parse::<i128>()
        .map_err(|_| ServerTimeError::TimestampOutOfRange)?;

    let millis = if digits.len() <= 10 {
        parsed
            .checked_mul(1000)
            .ok_or(ServerTimeError::TimestampOutOfRange)?
    } else {
        parsed
    };

    i64::try_from(millis).map_err(|_| ServerTimeError::TimestampOutOfRange)
}

pub fn unix_time_ms() -> Result<i64, ServerTimeError> {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| ServerTimeError::SystemTimeUnavailable)?;
    i64::try_from(duration.as_millis()).map_err(|_| ServerTimeError::TimestampOutOfRange)
}
