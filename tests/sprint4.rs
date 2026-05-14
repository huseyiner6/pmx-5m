use pmx5m::execution::rate_limited_client::{
    backoff_for_429, RateLimitedClient, RestMethod, RestRequest, RestResponse, RestTransport,
    BASE_429_BACKOFF_MS, MAX_429_BACKOFF_MS,
};
use pmx5m::state::repositories::{record_raw_payload_index, RawPayloadIndexRecord};
use pmx5m::state::sqlite::{initialize_database, SqliteConnection};
use pmx5m::time::monotonic_clock::{MonotonicClock, MonotonicTimestamp};
use pmx5m::venue::error_map::{map_status, VenueErrorKind};
use pmx5m::venue::polymarket_client::{PolymarketReadonlyClient, SDK_VERSION_LOCK};
use pmx5m::venue::raw_endpoint::{
    ensure_registered_path, RawEndpointClient, ServerTimeEndpoint, TypedRawEndpoint,
};
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn sdk_version_locked() {
    let cargo_toml = include_str!("../Cargo.toml");

    assert!(cargo_toml.contains("polymarket_client_sdk_v2"));
    assert!(cargo_toml.contains("=0.6.0-canary.1"));
    assert_eq!(SDK_VERSION_LOCK, "0.6.0-canary.1");
}

#[test]
fn client_initializes_readonly() {
    let client = PolymarketReadonlyClient::new("https://clob.polymarket.com".to_string()).unwrap();

    assert_eq!(client.base_url(), "https://clob.polymarket.com");
}

#[test]
fn raw_endpoint_requires_typed_request_response() {
    let endpoint = ServerTimeEndpoint;
    let observation = endpoint
        .parse_response("{\"serverTime\":1710000000}", 12)
        .unwrap();

    assert_eq!(endpoint.method(), RestMethod::Get);
    assert_eq!(endpoint.path(), "/time");
    assert_eq!(observation.server_time_ms, 1_710_000_000_000);
    assert_eq!(observation.rtt_ms, 12);
}

#[test]
fn raw_endpoint_rejects_unregistered_url() {
    assert!(ensure_registered_path("/time").is_ok());
    assert!(ensure_registered_path("/orders").is_err());
    assert!(ensure_registered_path("https://example.com/time").is_err());
}

#[test]
fn all_rest_calls_go_through_rate_limited_client() {
    let source_files = rust_source_files(Path::new("src"));
    let mut violations = Vec::new();

    for file in source_files {
        let contents = fs::read_to_string(&file).unwrap();
        let file_text = file.display().to_string();
        if file_text.ends_with("src/execution/rate_limited_client.rs") {
            continue;
        }
        if contents.contains("curl") || contents.contains("reqwest::") {
            violations.push(file_text);
        }
    }

    assert!(
        violations.is_empty(),
        "REST call bypass candidates outside RateLimitedClient: {violations:?}"
    );
}

#[test]
fn rate_limited_client_executes_registered_raw_endpoint() {
    let transport = MockTransport::new(vec![RestResponse {
        status_code: 200,
        body: "{\"serverTime\":1710000000}".to_string(),
        rtt_ms: 7,
    }]);
    let client = RawEndpointClient::new(
        "https://clob.polymarket.com".to_string(),
        RateLimitedClient::new(transport, 2),
    );

    let observation = client.execute(&ServerTimeEndpoint, &FixedClock).unwrap();

    assert_eq!(observation.server_time_ms, 1_710_000_000_000);
    assert_eq!(observation.rtt_ms, 7);
}

#[test]
fn backoff_429_computed_with_jitter_bounds() {
    assert_eq!(backoff_for_429(0, 17), BASE_429_BACKOFF_MS + 17);
    assert_eq!(backoff_for_429(1, 54), 1_054);
    assert_eq!(backoff_for_429(63, 99), MAX_429_BACKOFF_MS);
}

#[test]
fn venue_errors_mapped_to_internal_error_enum() {
    assert!(map_status(200).is_none());
    assert_eq!(map_status(400).unwrap().kind, VenueErrorKind::BadRequest);
    assert_eq!(map_status(401).unwrap().kind, VenueErrorKind::Unauthorized);
    assert_eq!(map_status(403).unwrap().kind, VenueErrorKind::Geoblocked);
    assert_eq!(
        map_status(429).unwrap().kind,
        VenueErrorKind::RateLimitedRead
    );
    assert_eq!(
        map_status(500).unwrap().kind,
        VenueErrorKind::VenueServerError
    );
}

#[test]
fn raw_payload_index_points_to_existing_artifact_file() {
    let db_path = temp_db_path("raw_payload_index");
    let connection = initialize_database(&db_path, false).unwrap();
    insert_test_run(&connection);
    let artifact_path = temp_path("payload.json");
    fs::write(&artifact_path, "{\"ok\":true}").unwrap();

    record_raw_payload_index(
        &connection,
        &RawPayloadIndexRecord {
            run_id: "run-raw".to_string(),
            source: "venue".to_string(),
            endpoint_or_stream: "/time".to_string(),
            condition_id: None,
            token_id: None,
            payload_hash: "sha256:test".to_string(),
            file_path: artifact_path.display().to_string(),
        },
    )
    .unwrap();

    let count = connection
        .query_single_i64("SELECT COUNT(*) FROM raw_payload_index WHERE run_id = 'run-raw';")
        .unwrap();
    assert_eq!(count, 1);

    cleanup_file(&artifact_path);
    cleanup_file(&db_path);
}

#[derive(Clone)]
struct MockTransport {
    responses: RefCell<Vec<RestResponse>>,
}

impl MockTransport {
    fn new(responses: Vec<RestResponse>) -> Self {
        Self {
            responses: RefCell::new(responses),
        }
    }
}

impl RestTransport for MockTransport {
    fn send<C: MonotonicClock>(
        &self,
        request: &RestRequest,
        _clock: &C,
    ) -> Result<RestResponse, pmx5m::execution::rate_limited_client::RateLimitError> {
        assert_eq!(request.method, RestMethod::Get);
        assert!(request.url.ends_with("/time"));
        Ok(self.responses.borrow_mut().remove(0))
    }
}

struct FixedClock;

impl MonotonicClock for FixedClock {
    fn now(&self) -> MonotonicTimestamp {
        MonotonicTimestamp::from_millis(0)
    }
}

fn insert_test_run(connection: &SqliteConnection) {
    connection
        .execute_batch(
            "INSERT INTO runs \
             (run_id, profile, mode, started_at, git_commit, config_hash, binary_version) VALUES \
             ('run-raw', 'test', 'test', '2026-05-13T00:00:00Z', 'test', 'test', 'test');",
        )
        .unwrap();
}

fn temp_db_path(label: &str) -> PathBuf {
    temp_path(&format!("{label}.sqlite"))
}

fn temp_path(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("pmx5m_{label}_{nanos}"))
}

fn cleanup_file(path: &Path) {
    let _ignored = fs::remove_file(path);
}

fn rust_source_files(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    collect_rust_source_files(root, &mut files);
    files
}

fn collect_rust_source_files(root: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.is_dir() {
            collect_rust_source_files(&path, files);
        } else if path.extension().and_then(|value| value.to_str()) == Some("rs") {
            files.push(path);
        }
    }
}
