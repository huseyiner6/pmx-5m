use pmx5m::config::WalletConfig;
use pmx5m::state::repositories::{record_wallet_snapshot, WalletSnapshotRecord};
use pmx5m::state::sqlite::{initialize_database, SqliteConnection};
use pmx5m::venue::approvals::{
    ApprovalsGuard, ApprovalsStatus, FixtureApprovalsGuard, FixturePUsdBalanceGuard,
    PUsdBalanceGuard, PUsdBalanceStatus,
};
use pmx5m::venue::geoblock::{
    FixtureGeoblockGuard, GeoblockGuard, GeoblockStatus, GeoblockVerdict,
};
use pmx5m::wallet::config_health::{WalletConfigHealth, WalletConfigIssue};
use pmx5m::wallet::gas_balance::{FixtureGasBalanceGuard, GasBalanceGuard, GasBalanceStatus};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

// ── Geoblock predicate tests ──────────────────────────────────────────────────

#[test]
fn geoblock_blocked_halts() {
    let guard = FixtureGeoblockGuard {
        status: GeoblockStatus::Blocked,
    };
    let verdict = guard.check().evaluate();
    assert!(
        verdict.requires_stop_trading(),
        "BLOCKED must write STOP_TRADING"
    );
    assert!(verdict.blocks_live_orders());
}

#[test]
fn geoblock_unknown_blocks_live_orders() {
    let guard = FixtureGeoblockGuard {
        status: GeoblockStatus::Unknown,
    };
    assert!(guard.check().blocks_live_orders());
    assert!(
        !guard.check().evaluate().requires_stop_trading(),
        "UNKNOWN must NOT write STOP_TRADING"
    );
}

#[test]
fn geoblock_endpoint_unavailable_blocks_live_orders() {
    let guard = FixtureGeoblockGuard {
        status: GeoblockStatus::EndpointUnavailable,
    };
    assert!(guard.check().blocks_live_orders());
    assert!(
        !guard.check().evaluate().requires_stop_trading(),
        "ENDPOINT_UNAVAILABLE must NOT write STOP_TRADING"
    );
}

#[test]
fn geoblock_blocked_sets_blocked_by_operator_geography_verdict() {
    let verdict = GeoblockStatus::Blocked.evaluate();
    assert_eq!(verdict, GeoblockVerdict::BlockedByOperatorGeography);
    assert_eq!(verdict.as_str(), "BLOCKED_BY_OPERATOR_GEOGRAPHY");
}

// ── Wallet config health tests ────────────────────────────────────────────────

#[test]
fn wallet_signature_type_missing_fails_doctor() {
    let config = WalletConfig {
        key_mode: "env".to_string(),
        wallet_mode: "explicit".to_string(),
        signature_type: String::new(),
        funder_address: "0xfunder".to_string(),
        signer_address: "0xsigner".to_string(),
        redact_logs: false,
    };
    let health = WalletConfigHealth::from_config(&config);
    assert!(!health.is_healthy());
    assert!(health
        .issues
        .contains(&WalletConfigIssue::MissingSignatureType));
}

#[test]
fn funder_address_missing_fails_doctor() {
    let config = WalletConfig {
        key_mode: "env".to_string(),
        wallet_mode: "explicit".to_string(),
        signature_type: "EOA".to_string(),
        funder_address: String::new(),
        signer_address: "0xsigner".to_string(),
        redact_logs: false,
    };
    let health = WalletConfigHealth::from_config(&config);
    assert!(!health.is_healthy());
    assert!(health
        .issues
        .contains(&WalletConfigIssue::MissingFunderAddress));
}

#[test]
fn signer_funder_mismatch_fails_doctor() {
    let config = WalletConfig {
        key_mode: "env".to_string(),
        wallet_mode: "explicit".to_string(),
        signature_type: "EOA".to_string(),
        funder_address: "0xsameaddress".to_string(),
        signer_address: "0xsameaddress".to_string(),
        redact_logs: false,
    };
    let health = WalletConfigHealth::from_config(&config);
    assert!(!health.is_healthy());
    assert!(health
        .issues
        .contains(&WalletConfigIssue::SignerFunderAddressMismatch));
}

// ── Approvals and balance tests ───────────────────────────────────────────────

#[test]
fn approval_missing_blocks_live_orders() {
    let guard = FixtureApprovalsGuard {
        status: ApprovalsStatus::Missing,
    };
    assert!(guard.check().blocks_live_orders());
}

#[test]
fn pusd_balance_insufficient_blocks_live_orders() {
    let guard = FixturePUsdBalanceGuard {
        status: PUsdBalanceStatus::Insufficient,
    };
    assert!(guard.check().blocks_live_orders());
}

// ── Gas balance tests ─────────────────────────────────────────────────────────

#[test]
fn gas_insufficient_blocks_redemption_not_shadow() {
    let guard = FixtureGasBalanceGuard {
        status: GasBalanceStatus::Insufficient,
    };
    let status = guard.check();
    assert!(
        status.blocks_redemption(),
        "insufficient gas must block redemption"
    );
    assert!(
        !status.blocks_shadow(),
        "insufficient gas must NOT block shadow/discovery"
    );
}

// ── Wallet snapshot secret-safety test ───────────────────────────────────────

#[test]
fn wallet_snapshot_written_without_secret_material() {
    let db_path = temp_db_path("wallet_snapshot_secret");
    let connection = initialize_database(&db_path, false).unwrap();
    insert_test_run(&connection);

    // Valid snapshot — no private-key-shaped material — must persist.
    let valid_record = WalletSnapshotRecord {
        run_id: "run-snap".to_string(),
        wallet_address: "0xfunder".to_string(),
        p_usd_balance: "250.00".to_string(),
        native_balance: "0.05".to_string(),
        unresolved_position_value: "0.00".to_string(),
        manual_delta_detected: false,
        timestamp_ms: 1_747_137_300_000,
        raw_payload_hash: "fnv1a64:aabbcc".to_string(),
    };
    record_wallet_snapshot(&connection, &valid_record).expect("valid snapshot must persist");

    let count = connection
        .query_single_i64("SELECT COUNT(*) FROM wallet_snapshots;")
        .unwrap();
    assert_eq!(count, 1);

    // Snapshot where wallet_address looks like a 64-hex private key must be rejected.
    // Constructed programmatically so the literal does not trigger secret_scan.sh.
    let secret_record = WalletSnapshotRecord {
        run_id: "run-snap".to_string(),
        wallet_address: format!("0x{}", "abcdef1234567890".repeat(4)),
        p_usd_balance: "100.00".to_string(),
        native_balance: "0.01".to_string(),
        unresolved_position_value: "0.00".to_string(),
        manual_delta_detected: false,
        timestamp_ms: 1_747_137_300_000,
        raw_payload_hash: "fnv1a64:test".to_string(),
    };
    let json_result = secret_record.to_secret_safe_json();
    assert!(
        json_result.is_err(),
        "wallet_address shaped like a private key must be rejected"
    );

    cleanup_file(&db_path);
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn insert_test_run(connection: &SqliteConnection) {
    connection
        .execute_batch(
            "INSERT INTO runs \
             (run_id, profile, mode, started_at, git_commit, config_hash, binary_version) VALUES \
             ('run-snap', 'test', 'test', '2026-05-13T00:00:00Z', 'test', 'test', 'test');",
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
