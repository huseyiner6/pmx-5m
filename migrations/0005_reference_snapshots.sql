PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS reference_snapshots (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL,
    source TEXT NOT NULL,
    price_usd TEXT NOT NULL,
    timestamp_ms INTEGER NOT NULL,
    snapshot_at_ms INTEGER NOT NULL,
    age_ms INTEGER NOT NULL,
    status TEXT NOT NULL,
    staleness_reason TEXT,
    raw_payload_hash TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    FOREIGN KEY (run_id) REFERENCES runs(run_id)
);

INSERT OR IGNORE INTO schema_migrations (version, checksum)
VALUES ('0005_reference_snapshots', 'pmx5m-sprint8-reference-snapshots-v1');
