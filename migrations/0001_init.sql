PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS schema_migrations (
    version TEXT PRIMARY KEY,
    checksum TEXT NOT NULL,
    applied_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE IF NOT EXISTS runs (
    run_id TEXT PRIMARY KEY,
    profile TEXT NOT NULL,
    mode TEXT NOT NULL,
    started_at TEXT NOT NULL,
    stopped_at TEXT,
    git_commit TEXT NOT NULL,
    config_hash TEXT NOT NULL,
    binary_version TEXT NOT NULL,
    operator_verdict TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE IF NOT EXISTS state_transitions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL,
    entity_type TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    window_key TEXT,
    from_state TEXT,
    to_state TEXT NOT NULL,
    reason TEXT NOT NULL,
    raw_payload_hash TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    FOREIGN KEY (run_id) REFERENCES runs(run_id)
);

CREATE TABLE IF NOT EXISTS raw_payload_index (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL,
    source TEXT NOT NULL,
    endpoint_or_stream TEXT NOT NULL,
    condition_id TEXT,
    token_id TEXT,
    payload_hash TEXT NOT NULL,
    file_path TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    FOREIGN KEY (run_id) REFERENCES runs(run_id)
);

CREATE TABLE IF NOT EXISTS clock_samples (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL,
    os_time_ms INTEGER NOT NULL,
    polymarket_server_time_ms INTEGER,
    http_date_time_ms INTEGER,
    exchange_offset_ms INTEGER,
    ntp_sync_status TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    FOREIGN KEY (run_id) REFERENCES runs(run_id)
);

CREATE TABLE IF NOT EXISTS sprint_cursor_history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    current_sprint INTEGER NOT NULL,
    last_closed_sprint INTEGER NOT NULL,
    last_closed_commit TEXT NOT NULL,
    sprint_status TEXT NOT NULL CHECK (
        sprint_status IN ('NOT_STARTED', 'IN_PROGRESS', 'PASSED', 'FAILED', 'BLOCKED')
    ),
    next_required_sprint INTEGER NOT NULL,
    blocked_reason TEXT NOT NULL,
    blocked_evidence_file TEXT NOT NULL,
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

INSERT OR IGNORE INTO schema_migrations (version, checksum)
VALUES ('0001_init', 'pmx5m-sprint1-0001-init-v1');
