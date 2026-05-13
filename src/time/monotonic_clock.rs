use std::fmt;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct MonotonicTimestamp {
    millis: u128,
}

impl MonotonicTimestamp {
    pub fn from_millis(millis: u128) -> Self {
        Self { millis }
    }

    pub fn millis(&self) -> u128 {
        self.millis
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum MonotonicClockError {
    EndBeforeStart,
    RttTooLarge,
}

impl fmt::Display for MonotonicClockError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EndBeforeStart => write!(formatter, "monotonic end timestamp is before start"),
            Self::RttTooLarge => write!(formatter, "monotonic RTT does not fit into i64 millis"),
        }
    }
}

impl std::error::Error for MonotonicClockError {}

pub trait MonotonicClock {
    fn now(&self) -> MonotonicTimestamp;
}

#[derive(Debug)]
pub struct SystemMonotonicClock {
    origin: Instant,
}

impl SystemMonotonicClock {
    pub fn start() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl MonotonicClock for SystemMonotonicClock {
    fn now(&self) -> MonotonicTimestamp {
        MonotonicTimestamp::from_millis(self.origin.elapsed().as_millis())
    }
}

pub fn rtt_ms(
    start: MonotonicTimestamp,
    end: MonotonicTimestamp,
) -> Result<i64, MonotonicClockError> {
    if end < start {
        return Err(MonotonicClockError::EndBeforeStart);
    }

    let delta = end.millis() - start.millis();
    i64::try_from(delta).map_err(|_| MonotonicClockError::RttTooLarge)
}
