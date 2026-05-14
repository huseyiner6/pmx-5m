#[derive(Clone, Debug, Eq, PartialEq)]
pub enum VenueErrorKind {
    BadRequest,
    Unauthorized,
    Geoblocked,
    RateLimitedRead,
    VenueServerError,
    UnexpectedStatus,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VenueError {
    pub kind: VenueErrorKind,
    pub status_code: u16,
    pub safe_reason: &'static str,
}

pub fn map_status(status_code: u16) -> Option<VenueError> {
    let (kind, safe_reason) = match status_code {
        200..=299 => return None,
        400 => (VenueErrorKind::BadRequest, "VENUE_BAD_REQUEST"),
        401 => (VenueErrorKind::Unauthorized, "VENUE_UNAUTHORIZED"),
        403 => (VenueErrorKind::Geoblocked, "VENUE_FORBIDDEN_OR_GEOBLOCK"),
        429 => (VenueErrorKind::RateLimitedRead, "RATE_LIMITED_READ"),
        500..=599 => (VenueErrorKind::VenueServerError, "VENUE_SERVER_ERROR"),
        _ => (VenueErrorKind::UnexpectedStatus, "VENUE_UNEXPECTED_STATUS"),
    };

    Some(VenueError {
        kind,
        status_code,
        safe_reason,
    })
}
