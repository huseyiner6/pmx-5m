# Sprint 5 Report — Market Discovery and BTC 5m Predicate

## Summary

Sprint 5 implements the market discovery pipeline and BTC 5-minute binary market predicate. The system can now fetch live market data from the Polymarket CLOB API, evaluate each market against configurable rules, and write structured verdicts to the `market_windows` SQLite table. The `pmx5m shadow --discover-only --windows N` command is operational.

## Scope

| Item | Status |
|------|--------|
| `src/venue/market_discovery.rs` — parser + `discover_candidates` | DONE |
| `src/venue/market_rules.rs` — `MarketRules`, `MarketVerdict`, `RejectReason` | DONE |
| `migrations/0003_market_discovery.sql` — `market_windows` table | DONE |
| `src/state/repositories.rs` — `record_market_window` | DONE |
| `src/state/sqlite.rs` — migration 0003 wired | DONE |
| `src/venue/raw_endpoint.rs` — `base_url()`, `execute_raw()` accessors | DONE |
| `src/cli.rs` — `shadow --discover-only --windows N` | DONE |
| `src/config.rs` — `MarketConfig` struct | DONE |
| `tests/sprint5.rs` — 14 tests (10 required + 4 bonus) | DONE |
| Real captured payloads (20) in `artifacts/sprint_5/raw_payloads/` | DONE |

## Validation Commands

```
cargo fmt --check       → exit 0
cargo clippy --workspace -- -D warnings  → exit 0
cargo test --workspace  → 62 tests, 0 failures
cargo run -- shadow --discover-only --windows 20
  → {"status":"warn","command":"shadow","discover_only":true,"windows_requested":20,"reason":"LIVE_READONLY_DISABLED","candidates":0}
```

Full output: `artifacts/sprint_5/test_output.txt`

## Test Inventory

Sprint 5 tests (14 total):

| Test | Category |
|------|----------|
| `btc_5m_slug_candidate_detected` | Required predicate |
| `non_btc_market_rejected` | Required predicate |
| `wrong_duration_market_rejected` | Required predicate |
| `missing_condition_id_rejected` | Required predicate |
| `missing_token_ids_rejected` | Required predicate |
| `ambiguous_token_mapping_rejected` | Required predicate |
| `window_key_changes_when_rules_hash_changes` | Required window_key |
| `window_key_stable_for_same_market` | Required window_key |
| `market_without_end_time_rejected` | Required predicate |
| `raw_payload_index_written_for_discovery_capture` | Required persistence |
| `market_window_table_created_by_migration_0003` | Bonus migration |
| `market_window_record_persisted` | Bonus persistence |
| `discovery_parses_real_captured_payloads` | Bonus real payloads |
| `iso8601_parsing_correct_for_known_dates` | Bonus parser |

## Real Captured Payloads

20 market payloads captured from `https://clob.polymarket.com/markets?accepting_orders=true&limit=20` (all historical sports/event markets from 2022–2024). All parse correctly. All are correctly rejected by the BTC 5m predicate (`RejectReason::NonBtcMarket`). Five BTC 5m fixture files were created to cover edge cases.

## Invariants Preserved

- No `.unwrap()` / `.expect()` / `panic!()` in `src/` (enforced by `no_unwrap_outside_tests_static_scan`)
- All HTTP through `RateLimitedClient`/`CurlTransport` (enforced by `all_rest_calls_go_through_rate_limited_client`)
- All prior sprint tests pass: Sprint 1 (15), Sprint 2 (14), Sprint 3 (10), Sprint 4 (9)
- `cargo fmt --check` and `cargo clippy -D warnings` both pass

## Design Notes

- JSON parsing is hand-written (bracket-counting + field extraction) — no new serde dependency
- ISO 8601 → Unix ms conversion uses Gregorian leap-year arithmetic — no new chrono dependency
- `window_key` format: `{condition_id}:{rules_hash:016x}:{end_time_ms}` — stable across runs, changes when rules change
- FNV-1a hash used for `payload_hash()` consistency with prior sprints
- `shadow --discover-only` returns WARN status when `PMX5M_LIVE_READONLY != "1"` (no live call attempted)

## Status

**PASSED**
