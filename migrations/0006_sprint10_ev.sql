PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS book_snapshots (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL,
    window_key TEXT NOT NULL,
    condition_id TEXT NOT NULL,
    token_id TEXT NOT NULL,
    side TEXT NOT NULL,
    best_bid REAL,
    best_ask REAL,
    bid_depth_1c REAL NOT NULL,
    ask_depth_1c REAL NOT NULL,
    best_ask_age_ms INTEGER,
    cancel_rate_1s REAL NOT NULL,
    replace_rate_1s REAL NOT NULL,
    spread_widening_bps_1s REAL NOT NULL,
    depth_delta_1s REAL NOT NULL,
    book_stability_score REAL NOT NULL,
    tick_size_stale INTEGER NOT NULL CHECK (tick_size_stale IN (0, 1)),
    raw_payload_hash TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    FOREIGN KEY (run_id) REFERENCES runs(run_id)
);

CREATE TABLE IF NOT EXISTS decisions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL,
    window_key TEXT NOT NULL,
    condition_id TEXT NOT NULL,
    side TEXT NOT NULL,
    p_model REAL NOT NULL,
    p_ambiguous_50_50 REAL NOT NULL,
    p_refund REAL NOT NULL,
    binary_mass REAL NOT NULL,
    expected_payout_side REAL NOT NULL,
    executable_vwap_price REAL NOT NULL,
    best_ask REAL NOT NULL,
    expected_fill_ratio REAL NOT NULL,
    fee_per_share REAL NOT NULL,
    slippage REAL NOT NULL,
    latency_buffer REAL NOT NULL,
    model_error_buffer REAL NOT NULL,
    settlement_ambiguity_buffer REAL NOT NULL,
    net_ev_side_per_share REAL NOT NULL,
    expected_order_ev REAL NOT NULL,
    conflict_spread REAL NOT NULL,
    conflict_verdict TEXT NOT NULL,
    reject_reason TEXT NOT NULL,
    first_failed_gate TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    FOREIGN KEY (run_id) REFERENCES runs(run_id)
);

CREATE TABLE IF NOT EXISTS risk_gate_evaluations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id TEXT NOT NULL,
    decision_id INTEGER,
    window_key TEXT NOT NULL,
    gate_number INTEGER NOT NULL,
    gate_name TEXT NOT NULL,
    pass_fail TEXT NOT NULL CHECK (pass_fail IN ('PASS', 'FAIL')),
    observed_value TEXT NOT NULL,
    threshold_value TEXT NOT NULL,
    reject_reason TEXT,
    first_failed_gate TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    FOREIGN KEY (run_id) REFERENCES runs(run_id),
    FOREIGN KEY (decision_id) REFERENCES decisions(id)
);

INSERT OR IGNORE INTO schema_migrations (version, checksum)
VALUES ('0006_sprint10_ev', 'pmx5m-sprint10-ev-orderbook-v1');
