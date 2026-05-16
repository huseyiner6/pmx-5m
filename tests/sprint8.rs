use pmx5m::data::basis_monitor::{compute_basis_bps, evaluate_basis, BasisVerdict};
use pmx5m::data::cex_tick_stream::{CexFeedSnapshot, CexTick};
use pmx5m::data::chainlink_reference::{ChainlinkFeedSnapshot, ChainlinkTick, RtdsDisconnect};
use pmx5m::data::reference_snapshot::ReferenceSnapshotRecord;
use pmx5m::state::repositories::record_reference_snapshot;
use pmx5m::state::sqlite::{initialize_database, SqliteConnection};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_CHAINLINK_AGE_MS: i64 = 2_000;
const MAX_CEX_TICK_AGE_MS: i64 = 1_000;
const MAX_BASIS_BPS: i64 = 15;

// ── Feed staleness tests ──────────────────────────────────────────────────────

#[test]
fn chainlink_reference_stale_rejects_trade() {
    let now_ms = 1_747_137_300_000i64;
    let stale_tick = ChainlinkTick {
        price_usd: 63_000.0,
        timestamp_ms: now_ms - 5_000, // 5 s ago → older than 2 s max
        observed_at_ms: now_ms,
    };
    assert!(stale_tick.stale_rejects_trade(MAX_CHAINLINK_AGE_MS, now_ms));

    let fresh_tick = ChainlinkTick {
        price_usd: 63_000.0,
        timestamp_ms: now_ms - 500, // 0.5 s ago → within 2 s max
        observed_at_ms: now_ms,
    };
    assert!(!fresh_tick.stale_rejects_trade(MAX_CHAINLINK_AGE_MS, now_ms));
}

#[test]
fn cex_tick_stale_rejects_trade() {
    let now_ms = 1_747_137_300_000i64;
    let stale = CexTick {
        price_usd: 63_050.0,
        timestamp_ms: now_ms - 2_000, // 2 s ago → older than 1 s max
        observed_at_ms: now_ms,
    };
    assert!(stale.stale_rejects_trade(MAX_CEX_TICK_AGE_MS, now_ms));

    let fresh = CexTick {
        price_usd: 63_050.0,
        timestamp_ms: now_ms - 300, // 0.3 s ago → within 1 s max
        observed_at_ms: now_ms,
    };
    assert!(!fresh.stale_rejects_trade(MAX_CEX_TICK_AGE_MS, now_ms));
}

// ── Basis bps tests ───────────────────────────────────────────────────────────

#[test]
fn basis_bps_computed_correctly() {
    // 63_000 vs 63_063 → diff = 63, mid = 63_031.5 → ~9.99 bps ≈ 10 bps
    let bps = compute_basis_bps(63_000.0, 63_063.0);
    assert_eq!(bps, 10, "expected 10 bps for 63 USD spread on ~63k mid");

    // identical prices → 0 bps
    assert_eq!(compute_basis_bps(63_000.0, 63_000.0), 0);

    // non-positive prices → i64::MAX
    assert_eq!(compute_basis_bps(0.0, 63_000.0), i64::MAX);
    assert_eq!(compute_basis_bps(63_000.0, -1.0), i64::MAX);
}

#[test]
fn basis_above_15bps_rejects_trade() {
    let verdict = evaluate_basis(16, MAX_BASIS_BPS);
    assert_eq!(verdict, BasisVerdict::SkipAboveThreshold);
    assert!(verdict.rejects_trade());
    assert_eq!(verdict.as_str(), "SKIP_BASIS_ABOVE_THRESHOLD");
}

#[test]
fn basis_5_to_15bps_shrinks_probability_toward_half_or_persists_mid_basis_verdict() {
    let verdict = evaluate_basis(10, MAX_BASIS_BPS);
    assert_eq!(verdict, BasisVerdict::MidBasisShrinkRequired);
    assert!(!verdict.rejects_trade());
    assert!(verdict.requires_probability_shrink());
    assert_eq!(verdict.as_str(), "MID_BASIS_SHRINK_REQUIRED");

    // boundary: exactly 15 bps should also require shrink (≤ max, > 5)
    let boundary = evaluate_basis(15, MAX_BASIS_BPS);
    assert_eq!(boundary, BasisVerdict::MidBasisShrinkRequired);

    // at or below 5 bps → clean
    let clean = evaluate_basis(5, MAX_BASIS_BPS);
    assert_eq!(clean, BasisVerdict::Clean);
}

// ── RTDS disconnect test ──────────────────────────────────────────────────────

#[test]
fn rtds_disconnect_marks_feed_stale() {
    let disconnect = RtdsDisconnect {
        disconnected_at_ms: 1_747_137_300_000,
    };
    assert!(disconnect.stale_rejects_trade());
    assert_eq!(
        disconnect.feed_status(),
        pmx5m::data::chainlink_reference::ChainlinkFeedStatus::Disconnected
    );
}

// ── Feed role separation test ─────────────────────────────────────────────────

#[test]
fn chainlink_sparse_feed_not_used_for_volatility() {
    let chainlink_tick = ChainlinkTick {
        price_usd: 63_000.0,
        timestamp_ms: 1_747_137_300_000,
        observed_at_ms: 1_747_137_300_000,
    };
    assert!(
        !chainlink_tick.suitable_for_volatility(),
        "Chainlink ticks must not be used for volatility estimation"
    );

    let cex_tick = CexTick {
        price_usd: 63_000.0,
        timestamp_ms: 1_747_137_300_000,
        observed_at_ms: 1_747_137_300_000,
    };
    assert!(
        cex_tick.suitable_for_volatility(),
        "CEX ticks must be suitable for volatility estimation"
    );
}

// ── Feed snapshot timestamp tests ────────────────────────────────────────────

#[test]
fn feed_snapshot_without_timestamp_rejected() {
    let chainlink_snap = ChainlinkFeedSnapshot {
        price_usd: 63_000.0,
        timestamp_ms: None,
        source: "chainlink_rtds_btc_usd".to_string(),
    };
    assert!(
        !chainlink_snap.is_valid(),
        "missing timestamp must be invalid"
    );
    assert!(
        chainlink_snap.to_tick(1_747_137_300_000).is_none(),
        "to_tick must return None when timestamp is missing"
    );

    let cex_snap = CexFeedSnapshot {
        price_usd: 63_000.0,
        timestamp_ms: None,
        source: "binance_btcusdt".to_string(),
    };
    assert!(!cex_snap.is_valid(), "missing timestamp must be invalid");
    assert!(cex_snap.to_tick(1_747_137_300_000).is_none());
}

#[test]
fn feed_age_uses_monotonic_or_exchange_calibrated_time() {
    // Age must be derived from (observed_at_ms - timestamp_ms),
    // where observed_at_ms comes from the exchange-calibrated or monotonic clock.
    // Verify the age computation is correct for known fixture values.
    let tick_timestamp_ms = 1_747_137_298_000i64;
    let observed_at_ms = 1_747_137_300_000i64; // 2 s later
    let now_ms = observed_at_ms; // for age check we use the same reference

    let tick = ChainlinkTick {
        price_usd: 63_000.0,
        timestamp_ms: tick_timestamp_ms,
        observed_at_ms,
    };

    assert_eq!(tick.age_ms(now_ms), 2_000, "age must be 2000 ms");
    // With max_age = 2000 ms, this tick is exactly at the boundary → fresh
    assert!(!tick.stale_rejects_trade(2_000, now_ms));
    // With max_age = 1999 ms, this tick is stale
    assert!(tick.stale_rejects_trade(1_999, now_ms));
}

// ── Persistence test ──────────────────────────────────────────────────────────

#[test]
fn reference_snapshot_persisted() {
    let db_path = temp_db_path("reference_snapshot");
    let connection = initialize_database(&db_path, false).unwrap();
    insert_test_run(&connection);

    let record = ReferenceSnapshotRecord {
        run_id: "run-ref".to_string(),
        source: "chainlink_rtds_btc_usd".to_string(),
        price_usd: "63000.00".to_string(),
        timestamp_ms: 1_747_137_298_000,
        snapshot_at_ms: 1_747_137_300_000,
        age_ms: 2_000,
        status: "FRESH".to_string(),
        staleness_reason: None,
        raw_payload_hash: "fnv1a64:aabbccdd".to_string(),
    };

    record_reference_snapshot(&connection, &record).expect("reference snapshot must persist");

    let count = connection
        .query_single_i64("SELECT COUNT(*) FROM reference_snapshots WHERE status = 'FRESH';")
        .unwrap();
    assert_eq!(count, 1);

    // Stale snapshot with reason
    let stale_record = ReferenceSnapshotRecord {
        run_id: "run-ref".to_string(),
        source: "chainlink_rtds_btc_usd".to_string(),
        price_usd: "62500.00".to_string(),
        timestamp_ms: 1_747_137_290_000,
        snapshot_at_ms: 1_747_137_300_000,
        age_ms: 10_000,
        status: "STALE".to_string(),
        staleness_reason: Some("age_ms 10000 > max_chainlink_age_ms 2000".to_string()),
        raw_payload_hash: "fnv1a64:eeff1122".to_string(),
    };

    record_reference_snapshot(&connection, &stale_record).expect("stale snapshot must persist");

    let stale_count = connection
        .query_single_i64("SELECT COUNT(*) FROM reference_snapshots WHERE status = 'STALE';")
        .unwrap();
    assert_eq!(stale_count, 1);

    cleanup_file(&db_path);
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn insert_test_run(connection: &SqliteConnection) {
    connection
        .execute_batch(
            "INSERT INTO runs \
             (run_id, profile, mode, started_at, git_commit, config_hash, binary_version) VALUES \
             ('run-ref', 'test', 'test', '2026-05-16T00:00:00Z', 'test', 'test', 'test');",
        )
        .unwrap();
}

fn temp_db_path(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("pmx5m_sprint8_{label}_{nanos}.sqlite"))
}

fn cleanup_file(path: &Path) {
    let _ignored = fs::remove_file(path);
}
