use pmx5m::cli::{doctor_secrets_check_with_env, run};
use pmx5m::risk::kill_switch::{
    first_run_block, write_stop_trading_with_audit, RunBlock, StopTradingFile,
};
use pmx5m::state::repositories::WalletSnapshotRecord;
use pmx5m::state::sqlite::{initialize_database, SqliteConnection};
use pmx5m::wallet::key_manager::{KeyManager, PRIVATE_KEY_ENV};
use pmx5m::wallet::secret_redaction::{SecretRedactor, API_PASSPHRASE_ENV, API_SECRET_ENV};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::subscriber::with_default;
use tracing_subscriber::EnvFilter;

#[test]
fn env_key_loaded_as_secretstring() {
    let secret = test_private_key();
    let manager =
        KeyManager::load_from_env_with(|name| (name == PRIVATE_KEY_ENV).then(|| secret.clone()))
            .unwrap();

    assert_eq!(manager.private_key_len(), 66);
    assert!(!format!("{manager:?}").contains(&secret));
    assert!(format!("{manager:?}").contains("[REDACTED]"));
}

#[test]
fn missing_key_fails_doctor() {
    let mut output = Vec::new();
    let _code = doctor_secrets_check_with_env(|_| None, &mut output).unwrap();
    let text = String::from_utf8(output).unwrap();

    assert!(text.contains("\"status\":\"fail\""));
    assert!(text.contains("MISSING_PRIVATE_KEY"));
    assert!(!text.contains(PRIVATE_KEY_ENV));
}

#[test]
fn invalid_private_key_fails_doctor() {
    let mut output = Vec::new();
    let _code = doctor_secrets_check_with_env(
        |name| (name == PRIVATE_KEY_ENV).then(|| "not-a-private-key".to_string()),
        &mut output,
    )
    .unwrap();
    let text = String::from_utf8(output).unwrap();

    assert!(text.contains("\"status\":\"fail\""));
    assert!(text.contains("INVALID_PRIVATE_KEY"));
    assert!(!text.contains("not-a-private-key"));
}

#[test]
fn secret_redaction_removes_env_private_key() {
    let secret = test_private_key();
    let redactor = SecretRedactor::from_env_values(|name| {
        if name == PRIVATE_KEY_ENV {
            Some(secret.clone())
        } else {
            None
        }
    });

    let redacted = redactor.redact(&format!("loaded key {secret}"));

    assert!(!redacted.contains(&secret));
    assert!(redacted.contains("[REDACTED_SECRET]"));
}

#[test]
fn secret_redaction_removes_0x_64_hex_pattern() {
    let secret = test_private_key();
    let redacted = SecretRedactor::default().redact(&format!("error payload {secret}"));

    assert!(!redacted.contains(&secret));
    assert!(redacted.contains("[REDACTED_HEX_SECRET]"));
}

#[test]
fn secret_not_visible_in_debug_output() {
    let secret = test_private_key();
    let captured = Arc::new(Mutex::new(Vec::new()));
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::new("debug"))
        .with_writer({
            let captured = Arc::clone(&captured);
            move || CapturedWriter {
                buffer: Arc::clone(&captured),
            }
        })
        .finish();

    let manager = with_default(subscriber, || {
        KeyManager::load_from_env_with(|name| (name == PRIVATE_KEY_ENV).then(|| secret.clone()))
            .unwrap()
    });

    let debug_text = format!("{manager:?}");
    let logs = {
        let bytes = captured.lock().unwrap().clone();
        String::from_utf8(bytes).unwrap()
    };

    assert!(!debug_text.contains(&secret));
    assert!(!logs.contains(&secret));
    assert!(!logs.contains(PRIVATE_KEY_ENV));
    assert!(!logs.contains(API_SECRET_ENV));
    assert!(!logs.contains(API_PASSPHRASE_ENV));
    assert!(!logs.contains("0x"));
}

#[test]
fn panic_creates_stop_trading_file() {
    let path = temp_path("stop_trading");
    let stop_file = StopTradingFile::new(path.clone());

    write_stop_trading_with_audit(None, &stop_file, "TEST_PANIC", true).unwrap();

    let contents = fs::read_to_string(&path).unwrap();
    assert!(stop_file.exists());
    assert!(contents.contains("status=STOP_TRADING"));
    assert!(contents.contains("dry_run=true"));

    stop_file.remove_for_test().unwrap();
}

#[test]
fn stop_trading_file_blocks_run() {
    let path = temp_path("stop_trading_blocks");
    let stop_file = StopTradingFile::new(path);
    stop_file.write("TEST_BLOCK", true).unwrap();

    let block = first_run_block(&stop_file).unwrap();

    assert!(matches!(block, RunBlock::StopTradingPresent { .. }));
    stop_file.remove_for_test().unwrap();
}

#[test]
fn report_command_cannot_initialize_key_manager() {
    let secret = test_private_key();
    let mut output = Vec::new();

    let _code = run(["report", "--today", "--format", "markdown"], &mut output).unwrap();
    let text = String::from_utf8(output).unwrap();

    assert!(text.contains("\"status\":\"not_implemented\""));
    assert!(!text.contains(&secret));
    assert!(!text.contains(PRIVATE_KEY_ENV));
}

#[test]
fn shadow_command_does_not_access_private_key_by_default() {
    let secret = test_private_key();
    let mut output = Vec::new();

    let _code = run(["shadow", "--windows", "100"], &mut output).unwrap();
    let text = String::from_utf8(output).unwrap();

    assert!(text.contains("\"status\":\"not_implemented\""));
    assert!(!text.contains(&secret));
    assert!(!text.contains(PRIVATE_KEY_ENV));
}

#[test]
fn wallet_snapshot_cannot_include_private_key_material() {
    let secret = test_private_key();
    let safe_snapshot = WalletSnapshotRecord {
        run_id: "run-1".to_string(),
        wallet_address: "0x1111111111111111111111111111111111111111".to_string(),
        p_usd_balance: "5.00".to_string(),
        native_balance: "0.10".to_string(),
        unresolved_position_value: "0.00".to_string(),
        manual_delta_detected: false,
        timestamp_ms: 1,
        raw_payload_hash: "sha256:abc".to_string(),
    };

    let safe_json = safe_snapshot.to_secret_safe_json().unwrap();
    assert!(!safe_json.contains("private_key"));
    assert!(!safe_json.contains(&secret));

    let unsafe_snapshot = WalletSnapshotRecord {
        raw_payload_hash: secret,
        ..safe_snapshot
    };
    let error = unsafe_snapshot.to_secret_safe_json().unwrap_err();
    assert!(error.to_string().contains("private key-shaped material"));
}

#[test]
fn sqlite_migration_0002_security_is_idempotent() {
    let path = temp_db_path("security_idempotent");
    let connection = SqliteConnection::open(&path).unwrap();

    connection.apply_migration_0001().unwrap();
    connection.apply_migration_0002().unwrap();
    connection.apply_migration_0002().unwrap();

    let count = connection
        .query_single_i64("SELECT COUNT(*) FROM schema_migrations WHERE version = '0002_security';")
        .unwrap();
    assert_eq!(count, 1);

    cleanup_file(&path);
}

#[test]
fn stop_trading_events_table_created() {
    let connection = migrated_temp_connection("stop_trading_events");

    assert!(connection.table_exists("stop_trading_events").unwrap());
}

#[test]
fn wallet_snapshots_table_created() {
    let connection = migrated_temp_connection("wallet_snapshots");

    assert!(connection.table_exists("wallet_snapshots").unwrap());
}

#[derive(Clone)]
struct CapturedWriter {
    buffer: Arc<Mutex<Vec<u8>>>,
}

impl Write for CapturedWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.buffer.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn test_private_key() -> String {
    format!("0x{}", "a".repeat(64))
}

fn migrated_temp_connection(label: &str) -> SqliteConnection {
    let path = temp_db_path(label);
    initialize_database(&path, false).unwrap()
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
