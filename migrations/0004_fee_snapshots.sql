PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS fee_snapshots (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL,
    condition_id TEXT NOT NULL,
    window_key TEXT NOT NULL,
    fd_r TEXT,
    fd_e INTEGER,
    fd_to TEXT,
    tbf INTEGER NOT NULL,
    mbf INTEGER NOT NULL,
    fees_enabled TEXT NOT NULL,
    fees_enabled_source TEXT NOT NULL,
    fee_verdict TEXT NOT NULL,
    fee_rate_live TEXT,
    builder_fee_bps INTEGER NOT NULL,
    builder_code_enabled INTEGER NOT NULL,
    mos INTEGER,
    mts TEXT,
    source_payload_hash TEXT NOT NULL,
    observed_at INTEGER NOT NULL,
    doc_live_mismatch INTEGER NOT NULL DEFAULT 0,
    mismatch_detail TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    FOREIGN KEY (run_id) REFERENCES runs(run_id)
);

ALTER TABLE market_windows ADD COLUMN fee_rate_live TEXT;
ALTER TABLE market_windows ADD COLUMN fee_schema_version TEXT;
ALTER TABLE market_windows ADD COLUMN mos INTEGER;
ALTER TABLE market_windows ADD COLUMN mts TEXT;
ALTER TABLE market_windows ADD COLUMN up_token_id_clob TEXT;
ALTER TABLE market_windows ADD COLUMN down_token_id_clob TEXT;
ALTER TABLE market_windows ADD COLUMN fee_verdict TEXT;
ALTER TABLE market_windows ADD COLUMN doc_live_mismatch INTEGER;

INSERT OR IGNORE INTO schema_migrations (version, checksum)
VALUES ('0004_fee_snapshots', 'pmx5m-sprint6-fee-snapshots-v1');
