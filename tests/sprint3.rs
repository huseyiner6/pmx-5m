use pmx5m::state::repositories::record_clock_sample;
use pmx5m::state::sqlite::{initialize_database, SqliteConnection};
use pmx5m::time::clock_skew_guard::{
    evaluate_http_date_offset, ClockSkewThresholds, TimeCheckStatus,
};
use pmx5m::time::exchange_time::{
    ensure_fresh_sample, exchange_now_from_sample, exchange_now_ms, server_time_offset_ms,
    time_remaining_s, ClockSample,
};
use pmx5m::time::monotonic_clock::{
    rtt_ms, MonotonicClock, MonotonicTimestamp, SystemMonotonicClock,
};
use pmx5m::time::ntp_monitor::NtpSyncStatus;
use pmx5m::venue::polymarket_client::PolymarketReadonlyClient;
use pmx5m::venue::server_time::parse_server_time_ms;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn monotonic_clock_used_for_rtt() {
    let clock = FixedMonotonicClock::new([100_u128, 137_u128]);
    let start = clock.now();
    let end = clock.now();

    assert_eq!(rtt_ms(start, end).unwrap(), 37);
}

#[test]
fn server_time_offset_computed_correctly() {
    assert_eq!(server_time_offset_ms(1_000, 1_250), 250);
    assert_eq!(server_time_offset_ms(1_250, 1_000), -250);
}

#[test]
fn clock_sample_stale_blocks_order() {
    let error = ensure_fresh_sample(121_000, 60_000, 60_000).unwrap_err();

    assert!(error.to_string().contains("stale"));
}

#[test]
fn ntp_unsynced_blocks_live_orders() {
    assert!(NtpSyncStatus::Unsynchronized.blocks_live_orders());
    assert!(NtpSyncStatus::Unavailable.blocks_live_orders());
    assert!(!NtpSyncStatus::Synchronized.blocks_live_orders());
}

#[test]
fn http_date_header_offset_warns_or_halts() {
    let thresholds = ClockSkewThresholds {
        warn_server_offset_ms: 250,
        max_server_offset_ms: 500,
        max_http_date_offset_ms: 500,
    };

    let warn = evaluate_http_date_offset(1_000, Some(1_300), thresholds);
    let fail = evaluate_http_date_offset(1_000, Some(1_501), thresholds);

    assert_eq!(warn.status, TimeCheckStatus::Warn);
    assert_eq!(fail.status, TimeCheckStatus::Fail);
}

#[test]
fn exchange_time_used_for_expiry() {
    let sample = ClockSample {
        run_id: "run-1".to_string(),
        os_time_ms: 1_000,
        polymarket_server_time_ms: Some(1_250),
        http_date_time_ms: None,
        exchange_offset_ms: Some(250),
        ntp_sync_status: NtpSyncStatus::Synchronized,
    };

    assert_eq!(exchange_now_from_sample(&sample).unwrap(), 1_250);
}

#[test]
fn time_remaining_uses_exchange_offset() {
    assert_eq!(exchange_now_ms(1_000, 2_000), 3_000);
    assert_eq!(time_remaining_s(10_000, 1_000, 2_000), 7);
}

#[test]
fn clock_sample_persisted() {
    let path = temp_db_path("clock_sample");
    let connection = initialize_database(&path, false).unwrap();
    insert_test_run(&connection);
    let sample = ClockSample {
        run_id: "run-clock".to_string(),
        os_time_ms: 1_000,
        polymarket_server_time_ms: Some(1_100),
        http_date_time_ms: Some(1_080),
        exchange_offset_ms: Some(100),
        ntp_sync_status: NtpSyncStatus::Synchronized,
    };

    record_clock_sample(&connection, &sample).unwrap();

    let count = connection
        .query_single_i64("SELECT COUNT(*) FROM clock_samples WHERE run_id = 'run-clock';")
        .unwrap();
    assert_eq!(count, 1);

    cleanup_file(&path);
}

#[test]
fn live_readonly_server_time_hits_time_when_enabled() {
    if std::env::var("PMX5M_LIVE_READONLY").ok().as_deref() != Some("1") {
        return;
    }

    let clock = SystemMonotonicClock::start();
    let client = PolymarketReadonlyClient::new("https://clob.polymarket.com".to_string()).unwrap();
    let observation = client.server_time(&clock).unwrap();

    assert!(observation.server_time_ms > 0);
    assert!(observation.rtt_ms >= 0);
}

#[test]
fn server_time_parser_accepts_seconds_and_millis() {
    assert_eq!(
        parse_server_time_ms("{\"serverTime\":1710000000}").unwrap(),
        1_710_000_000_000
    );
    assert_eq!(
        parse_server_time_ms("{\"serverTimeMs\":1710000000123}").unwrap(),
        1_710_000_000_123
    );
}

#[derive(Clone)]
struct FixedMonotonicClock {
    timestamps: [u128; 2],
    calls: std::cell::Cell<usize>,
}

impl FixedMonotonicClock {
    fn new(timestamps: [u128; 2]) -> Self {
        Self {
            timestamps,
            calls: std::cell::Cell::new(0),
        }
    }
}

impl MonotonicClock for FixedMonotonicClock {
    fn now(&self) -> MonotonicTimestamp {
        let index = self.calls.get();
        self.calls.set(index + 1);
        MonotonicTimestamp::from_millis(self.timestamps[index])
    }
}

fn insert_test_run(connection: &SqliteConnection) {
    connection
        .execute_batch(
            "INSERT INTO runs \
             (run_id, profile, mode, started_at, git_commit, config_hash, binary_version) VALUES \
             ('run-clock', 'test', 'test', '2026-05-13T00:00:00Z', 'test', 'test', 'test');",
        )
        .unwrap();
}

fn temp_db_path(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("pmx5m_{label}_{nanos}.sqlite"))
}

fn cleanup_file(path: &Path) {
    let _ignored = fs::remove_file(path);
}
