use crate::execution::rate_limited_client::{
    RateLimitError, RateLimitedClient, RestMethod, RestRequest, RestResponse, RestTransport,
};
use crate::time::monotonic_clock::MonotonicClock;
use crate::venue::error_map::{map_status, VenueError};
use crate::venue::server_time::{parse_server_time_ms, ServerTimeError, ServerTimeObservation};
use std::fmt;

pub trait TypedRawEndpoint {
    type Response;

    fn method(&self) -> RestMethod;
    fn path(&self) -> &'static str;
    fn parse_response(&self, body: &str, rtt_ms: i64) -> Result<Self::Response, RawEndpointError>;
}

#[derive(Clone, Debug, Default)]
pub struct ServerTimeEndpoint;

impl TypedRawEndpoint for ServerTimeEndpoint {
    type Response = ServerTimeObservation;

    fn method(&self) -> RestMethod {
        RestMethod::Get
    }

    fn path(&self) -> &'static str {
        "/time"
    }

    fn parse_response(&self, body: &str, rtt_ms: i64) -> Result<Self::Response, RawEndpointError> {
        let server_time_ms = parse_server_time_ms(body).map_err(RawEndpointError::ServerTime)?;
        let os_time_ms =
            crate::venue::server_time::unix_time_ms().map_err(RawEndpointError::ServerTime)?;
        Ok(ServerTimeObservation::from_parts(
            os_time_ms,
            server_time_ms,
            rtt_ms,
        ))
    }
}

#[derive(Clone, Debug)]
pub struct RawEndpointClient<T> {
    base_url: String,
    rate_limited_client: RateLimitedClient<T>,
}

impl<T> RawEndpointClient<T> {
    pub fn new(base_url: String, rate_limited_client: RateLimitedClient<T>) -> Self {
        Self {
            base_url,
            rate_limited_client,
        }
    }
}

impl<T: RestTransport> RawEndpointClient<T> {
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn execute<E, C>(&self, endpoint: &E, clock: &C) -> Result<E::Response, RawEndpointError>
    where
        E: TypedRawEndpoint,
        C: MonotonicClock,
    {
        ensure_registered_path(endpoint.path())?;
        let request = RestRequest {
            method: endpoint.method(),
            url: endpoint_url(&self.base_url, endpoint.path())?,
        };
        let response = self
            .rate_limited_client
            .execute_read(&request, clock)
            .map_err(RawEndpointError::RateLimitedClient)?;

        if let Some(error) = map_status(response.status_code) {
            return Err(RawEndpointError::Venue(error));
        }

        endpoint.parse_response(&response.body, response.rtt_ms)
    }

    pub fn execute_raw<C: MonotonicClock>(
        &self,
        request: &RestRequest,
        clock: &C,
    ) -> Result<RestResponse, RawEndpointError> {
        ensure_registered_path(registered_path_from_url(&request.url))?;
        self.rate_limited_client
            .execute_read(request, clock)
            .map_err(RawEndpointError::RateLimitedClient)
    }
}

#[derive(Debug)]
pub enum RawEndpointError {
    UnregisteredEndpoint { path: String },
    AbsoluteUrlRejected { path: String },
    RateLimitedClient(RateLimitError),
    Venue(VenueError),
    ServerTime(ServerTimeError),
}

impl fmt::Display for RawEndpointError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnregisteredEndpoint { path } => {
                write!(formatter, "unregistered raw endpoint rejected: {path}")
            }
            Self::AbsoluteUrlRejected { path } => {
                write!(formatter, "absolute raw endpoint URL rejected: {path}")
            }
            Self::RateLimitedClient(error) => write!(formatter, "{error}"),
            Self::Venue(error) => write!(formatter, "venue error: {}", error.safe_reason),
            Self::ServerTime(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for RawEndpointError {}

pub fn ensure_registered_path(path: &str) -> Result<(), RawEndpointError> {
    if path.starts_with("http://") || path.starts_with("https://") {
        return Err(RawEndpointError::AbsoluteUrlRejected {
            path: path.to_string(),
        });
    }

    let base_path = path.split('?').next().unwrap_or(path);
    match base_path {
        "/time" | "/markets" => Ok(()),
        p if p.starts_with("/clob-markets/") || p.starts_with("/markets/") => Ok(()),
        _ => Err(RawEndpointError::UnregisteredEndpoint {
            path: path.to_string(),
        }),
    }
}

fn endpoint_url(base_url: &str, path: &str) -> Result<String, RawEndpointError> {
    ensure_registered_path(path)?;
    Ok(format!("{}{}", base_url.trim_end_matches('/'), path))
}

fn registered_path_from_url(url: &str) -> &str {
    url.find("//")
        .and_then(|scheme_end| {
            let after_scheme = &url[scheme_end + 2..];
            after_scheme
                .find('/')
                .map(|slash| &url[scheme_end + 2 + slash..])
        })
        .unwrap_or(url)
}
