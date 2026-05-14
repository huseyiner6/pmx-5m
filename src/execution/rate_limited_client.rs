use crate::time::monotonic_clock::{rtt_ms, MonotonicClock};
use std::fmt;
use std::process::Command;

pub const MAX_429_BACKOFF_MS: u64 = 30_000;
pub const BASE_429_BACKOFF_MS: u64 = 500;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RestMethod {
    Get,
}

impl RestMethod {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Get => "GET",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RestRequest {
    pub method: RestMethod,
    pub url: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RestResponse {
    pub status_code: u16,
    pub body: String,
    pub rtt_ms: i64,
}

pub trait RestTransport {
    fn send<C: MonotonicClock>(
        &self,
        request: &RestRequest,
        clock: &C,
    ) -> Result<RestResponse, RateLimitError>;
}

#[derive(Clone, Debug, Default)]
pub struct CurlTransport;

impl RestTransport for CurlTransport {
    fn send<C: MonotonicClock>(
        &self,
        request: &RestRequest,
        clock: &C,
    ) -> Result<RestResponse, RateLimitError> {
        if request.method != RestMethod::Get {
            return Err(RateLimitError::UnsupportedMethod {
                method: request.method.as_str(),
            });
        }

        let start = clock.now();
        let output = Command::new("curl")
            .args([
                "-sS",
                "-L",
                "--max-time",
                "5",
                "-w",
                "\n%{http_code}",
                &request.url,
            ])
            .output()
            .map_err(|_| RateLimitError::TransportUnavailable)?;
        let end = clock.now();
        let observed_rtt_ms = rtt_ms(start, end).map_err(RateLimitError::Clock)?;

        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let (body, status_code) = split_curl_body_and_status(&stdout)?;

        Ok(RestResponse {
            status_code,
            body,
            rtt_ms: observed_rtt_ms,
        })
    }
}

#[derive(Clone, Debug)]
pub struct RateLimitedClient<T> {
    transport: T,
    max_read_retries: u8,
}

impl<T> RateLimitedClient<T> {
    pub fn new(transport: T, max_read_retries: u8) -> Self {
        Self {
            transport,
            max_read_retries,
        }
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }
}

impl<T: RestTransport> RateLimitedClient<T> {
    pub fn execute_read<C: MonotonicClock>(
        &self,
        request: &RestRequest,
        clock: &C,
    ) -> Result<RestResponse, RateLimitError> {
        let mut attempt = 0_u8;
        loop {
            let response = self.transport.send(request, clock)?;
            if response.status_code != 429 || attempt >= self.max_read_retries {
                return Ok(response);
            }
            let _backoff_ms = backoff_for_429(attempt, deterministic_jitter_ms(attempt));
            attempt = attempt.saturating_add(1);
        }
    }
}

#[derive(Debug)]
pub enum RateLimitError {
    UnsupportedMethod { method: &'static str },
    TransportUnavailable,
    TransportStatusMissing,
    TransportStatusInvalid,
    Clock(crate::time::monotonic_clock::MonotonicClockError),
}

impl fmt::Display for RateLimitError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedMethod { method } => {
                write!(formatter, "unsupported REST method {method}")
            }
            Self::TransportUnavailable => write!(formatter, "REST transport unavailable"),
            Self::TransportStatusMissing => write!(formatter, "REST transport status missing"),
            Self::TransportStatusInvalid => write!(formatter, "REST transport status invalid"),
            Self::Clock(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for RateLimitError {}

pub fn backoff_for_429(attempt: u8, jitter_ms: u64) -> u64 {
    let multiplier = 1_u64.checked_shl(u32::from(attempt)).unwrap_or(u64::MAX);
    BASE_429_BACKOFF_MS
        .saturating_mul(multiplier)
        .saturating_add(jitter_ms)
        .min(MAX_429_BACKOFF_MS)
}

pub fn deterministic_jitter_ms(attempt: u8) -> u64 {
    (u64::from(attempt) * 37 + 17) % 100
}

fn split_curl_body_and_status(output: &str) -> Result<(String, u16), RateLimitError> {
    let (body, status) = output
        .rsplit_once('\n')
        .ok_or(RateLimitError::TransportStatusMissing)?;
    let status_code = status
        .trim()
        .parse::<u16>()
        .map_err(|_| RateLimitError::TransportStatusInvalid)?;
    Ok((body.to_string(), status_code))
}
