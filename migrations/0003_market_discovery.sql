PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS market_windows (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL,
    window_key TEXT NOT NULL,
    condition_id TEXT NOT NULL,
    market_slug TEXT NOT NULL,
    up_token_id TEXT,
    down_token_id TEXT,
    end_time_ms INTEGER,
    time_remaining_s INTEGER,
    rules_hash TEXT NOT NULL,
    verdict TEXT NOT NULL CHECK (verdict IN ('VALID_TRADABLE_CANDIDATE', 'REJECTED')),
    reject_reason TEXT,
    raw_payload_hash TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    FOREIGN KEY (run_id) REFERENCES runs(run_id)
);

INSERT OR IGNORE INTO schema_migrations (version, checksum)
VALUES ('0003_market_discovery', 'pmx5m-sprint5-market-discovery-v1');
