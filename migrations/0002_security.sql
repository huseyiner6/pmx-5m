PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS stop_trading_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    reason TEXT NOT NULL,
    dry_run INTEGER NOT NULL CHECK (dry_run IN (0, 1)),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE IF NOT EXISTS wallet_snapshots (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL,
    wallet_address TEXT NOT NULL,
    p_usd_balance TEXT NOT NULL,
    native_balance TEXT NOT NULL,
    unresolved_position_value TEXT NOT NULL,
    manual_delta_detected INTEGER NOT NULL CHECK (manual_delta_detected IN (0, 1)),
    timestamp_ms INTEGER NOT NULL,
    raw_payload_hash TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    FOREIGN KEY (run_id) REFERENCES runs(run_id)
);

INSERT OR IGNORE INTO schema_migrations (version, checksum)
VALUES ('0002_security', 'pmx5m-sprint2-security-v1');
