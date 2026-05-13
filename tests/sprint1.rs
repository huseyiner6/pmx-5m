use pmx5m::cli::{help_text, REQUIRED_COMMANDS};
use pmx5m::config::{Config, REAL_ORDER_CONFIRM_ENV, REAL_ORDER_CONFIRM_VALUE};
use pmx5m::state::repositories::{record_sprint_cursor, SprintCursor, SprintStatus};
use pmx5m::state::sqlite::{initialize_database, SqliteConnection};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn config_loads_example_toml() {
    let config =
        Config::load_from_path_with_env(Path::new("config.example.toml"), |_| None).unwrap();

    assert_eq!(config.mode.profile, "canary");
    assert!(!config.mode.allow_real_orders);
    assert!(config.database.wal);
    assert!(config.has_section("strategy"));
    assert_eq!(config.wallet.key_mode, "env");
}

#[test]
fn config_rejects_missing_required_sections() {
    let contents = include_str!("../config.example.toml");
    let without_database = contents.replace("[database]", "[database_removed]");

    let error = Config::load_from_str_with_env(&without_database, |_| None).unwrap_err();

    assert!(error
        .to_string()
        .contains("missing required config section"));
    assert!(error.to_string().contains("[database]"));
}

#[test]
fn config_rejects_allow_real_orders_true_without_explicit_env() {
    let contents = include_str!("../config.example.toml")
        .replace("allow_real_orders = false", "allow_real_orders = true");

    let error = Config::load_from_str_with_env(&contents, |_| None).unwrap_err();

    assert!(error.to_string().contains(REAL_ORDER_CONFIRM_ENV));
    assert!(error.to_string().contains(REAL_ORDER_CONFIRM_VALUE));
}

#[test]
fn cli_exposes_all_required_commands() {
    let help = help_text();

    for command in REQUIRED_COMMANDS {
        assert!(
            help.contains(command),
            "missing CLI command in help: {command}"
        );
    }
}

#[test]
fn sqlite_migration_0001_is_idempotent() {
    let path = temp_db_path("idempotent");
    let connection = SqliteConnection::open(&path).unwrap();

    connection.apply_migration_0001().unwrap();
    connection.apply_migration_0001().unwrap();

    let count = connection
        .query_single_i64("SELECT COUNT(*) FROM schema_migrations WHERE version = '0001_init';")
        .unwrap();
    assert_eq!(count, 1);

    cleanup_file(&path);
}

#[test]
fn sqlite_wal_enabled_when_configured() {
    let path = temp_db_path("wal");
    let connection = initialize_database(&path, true).unwrap();

    assert_eq!(
        connection.journal_mode().unwrap().to_ascii_lowercase(),
        "wal"
    );

    cleanup_file(&path);
    cleanup_file(&PathBuf::from(format!("{}-wal", path.display())));
    cleanup_file(&PathBuf::from(format!("{}-shm", path.display())));
}

#[test]
fn runs_table_created() {
    let connection = migrated_temp_connection("runs");

    assert!(connection.table_exists("runs").unwrap());
}

#[test]
fn state_transitions_table_created() {
    let connection = migrated_temp_connection("state_transitions");

    assert!(connection.table_exists("state_transitions").unwrap());
}

#[test]
fn raw_payload_index_table_created() {
    let connection = migrated_temp_connection("raw_payload_index");

    assert!(connection.table_exists("raw_payload_index").unwrap());
}

#[test]
fn sprint_cursor_created_with_current_sprint_1() {
    let cursor = SprintCursor::initial_sprint_1();

    assert_eq!(cursor.current_sprint, 1);
    assert_eq!(cursor.last_closed_sprint, 0);
    assert_eq!(cursor.last_closed_commit, "NONE");
    assert_eq!(cursor.sprint_status, SprintStatus::InProgress);
    assert_eq!(cursor.next_required_sprint, 1);
    assert!(cursor.validate_sprint_1().is_ok());
}

#[test]
fn sprint_cursor_blocks_unscheduled_sprint_numbers() {
    let mut cursor = SprintCursor::initial_sprint_1();
    cursor.current_sprint = 2;

    let error = cursor.validate_sprint_1().unwrap_err();

    assert!(error.to_string().contains("unscheduled sprint number"));
}

#[test]
fn sprint_cursor_failed_sprint_does_not_advance() {
    let cursor = SprintCursor::failed_sprint_1("test failure");

    assert_eq!(cursor.sprint_status, SprintStatus::Failed);
    assert_eq!(cursor.next_required_sprint, 1);
    assert!(cursor.validate_sprint_1().is_ok());
}

#[test]
fn sprint_cursor_passed_sprint_advances_to_next_required_sprint() {
    let cursor = SprintCursor::passed_sprint_1("abc123").unwrap();

    assert_eq!(cursor.sprint_status, SprintStatus::Passed);
    assert_eq!(cursor.last_closed_sprint, 1);
    assert_eq!(cursor.next_required_sprint, 2);
    assert!(cursor.validate_sprint_1().is_ok());
}

#[test]
fn sprint_cursor_history_repository_persists_rows() {
    let path = temp_db_path("cursor_history");
    let connection = initialize_database(&path, false).unwrap();
    let cursor = SprintCursor::initial_sprint_1();

    record_sprint_cursor(&connection, &cursor).unwrap();

    let count = connection
        .query_single_i64("SELECT COUNT(*) FROM sprint_cursor_history;")
        .unwrap();
    assert_eq!(count, 1);

    cleanup_file(&path);
}

#[test]
fn no_unwrap_outside_tests_static_scan() {
    let source_files = rust_source_files(Path::new("src"));
    assert!(!source_files.is_empty(), "expected production Rust files");

    let mut violations = Vec::new();
    for file in source_files {
        let contents = fs::read_to_string(&file).unwrap();
        for (index, line) in contents.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.contains(".unwrap(")
                || trimmed.contains(".expect(")
                || trimmed.contains("panic!(")
            {
                violations.push(format!("{}:{}", file.display(), index + 1));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "production panic/unwrap violations: {violations:?}"
    );
}

fn migrated_temp_connection(label: &str) -> SqliteConnection {
    let path = temp_db_path(label);
    initialize_database(&path, false).unwrap()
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
