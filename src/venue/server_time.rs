use crate::time::exchange_time::server_time_offset_ms;
use crate::time::monotonic_clock::{rtt_ms, MonotonicClock, MonotonicClockError};
use std::fmt;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServerTimeObservation {
    pub os_time_ms: i64,
    pub server_time_ms: i64,
    pub rtt_ms: i64,
    pub exchange_offset_ms: i64,
}

#[derive(Debug)]
pub enum ServerTimeError {
    LiveReadonlyDisabled,
    Clock(MonotonicClockError),
    SystemTimeUnavailable,
    CurlUnavailable,
    CurlFailed(String),
    ResponseMissingTimestamp,
    TimestampOutOfRange,
}

impl fmt::Display for ServerTimeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LiveReadonlyDisabled => write!(formatter, "PMX5M_LIVE_READONLY is not enabled"),
            Self::Clock(error) => write!(formatter, "{error}"),
            Self::SystemTimeUnavailable => write!(formatter, "system time is before Unix epoch"),
            Self::CurlUnavailable => {
                write!(formatter, "curl is unavailable for live readonly /time")
            }
            Self::CurlFailed(message) => write!(formatter, "curl /time failed: {message}"),
            Self::ResponseMissingTimestamp => write!(formatter, "/time response lacks timestamp"),
            Self::TimestampOutOfRange => write!(formatter, "/time timestamp is out of range"),
        }
    }
}

impl std::error::Error for ServerTimeError {}

impl From<MonotonicClockError> for ServerTimeError {
    fn from(value: MonotonicClockError) -> Self {
        Self::Clock(value)
    }
}

pub struct ServerTimeClient {
    base_url: String,
}

impl ServerTimeClient {
    pub fn new(base_url: String) -> Self {
        Self { base_url }
    }

    pub fn observe_with_curl<C: MonotonicClock>(
        &self,
        clock: &C,
    ) -> Result<ServerTimeObservation, ServerTimeError> {
        if std::env::var("PMX5M_LIVE_READONLY").ok().as_deref() != Some("1") {
            return Err(ServerTimeError::LiveReadonlyDisabled);
        }

        let url = format!("{}/time", self.base_url.trim_end_matches('/'));
        let start = clock.now();
        let output = Command::new("curl")
            .args(["-fsS", "--max-time", "5", &url])
            .output()
            .map_err(|_| ServerTimeError::CurlUnavailable)?;
        let end = clock.now();
        let observed_rtt_ms = rtt_ms(start, end)?;

        if !output.status.success() {
            return Err(ServerTimeError::CurlFailed(
                String::from_utf8_lossy(&output.stderr).to_string(),
            ));
        }

        let body = String::from_utf8_lossy(&output.stdout);
        let server_time_ms = parse_server_time_ms(&body)?;
        let os_time_ms = unix_time_ms()?;

        Ok(ServerTimeObservation {
            os_time_ms,
            server_time_ms,
            rtt_ms: observed_rtt_ms,
            exchange_offset_ms: server_time_offset_ms(os_time_ms, server_time_ms),
        })
    }
}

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
