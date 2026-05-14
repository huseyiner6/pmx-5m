use crate::execution::rate_limited_client::{CurlTransport, RateLimitedClient};
use crate::time::monotonic_clock::MonotonicClock;
use crate::venue::raw_endpoint::{RawEndpointClient, RawEndpointError, ServerTimeEndpoint};
use crate::venue::server_time::{ServerTimeError, ServerTimeObservation};
use std::fmt;

pub const SDK_VERSION_LOCK: &str = "0.6.0-canary.1";

#[derive(Clone, Debug)]
pub struct PolymarketReadonlyClient {
    base_url: String,
    raw_client: RawEndpointClient<CurlTransport>,
}

impl PolymarketReadonlyClient {
    pub fn new(base_url: String) -> Result<Self, PolymarketClientError> {
        let _sdk_client = polymarket_client_sdk_v2::clob::Client::new(
            &base_url,
            polymarket_client_sdk_v2::clob::Config::default(),
        )
        .map_err(|error| PolymarketClientError::SdkInit {
            message: error.to_string(),
        })?;

        let raw_client =
            RawEndpointClient::new(base_url.clone(), RateLimitedClient::new(CurlTransport, 2));

        Ok(Self {
            base_url,
            raw_client,
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn server_time<C: MonotonicClock>(
        &self,
        clock: &C,
    ) -> Result<ServerTimeObservation, PolymarketClientError> {
        if std::env::var("PMX5M_LIVE_READONLY").ok().as_deref() != Some("1") {
            return Err(PolymarketClientError::ServerTime(
                ServerTimeError::LiveReadonlyDisabled,
            ));
        }

        self.raw_client
            .execute(&ServerTimeEndpoint, clock)
            .map_err(PolymarketClientError::RawEndpoint)
    }
}

#[derive(Debug)]
pub enum PolymarketClientError {
    SdkInit { message: String },
    RawEndpoint(RawEndpointError),
    ServerTime(ServerTimeError),
}

impl fmt::Display for PolymarketClientError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SdkInit { message } => {
                write!(formatter, "SDK readonly client init failed: {message}")
            }
            Self::RawEndpoint(error) => write!(formatter, "{error}"),
            Self::ServerTime(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for PolymarketClientError {}
