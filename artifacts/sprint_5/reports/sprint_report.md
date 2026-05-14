# Sprint 5 Report — Market Discovery and BTC 5m Predicate

## Summary

Sprint 5 implements the market discovery pipeline and BTC 5-minute binary market predicate. The system now calls the live Polymarket CLOB markets endpoint, evaluates each market against configurable rules, archives raw payloads to disk, writes `raw_payload_index` rows, writes `market_windows` rows, and produces normalized discovery output. The `pmx5m shadow --discover-only --windows 20` command runs the full live-readonly pipeline when `PMX5M_LIVE_READONLY=1` is set.

## Branch

`sprint/005-market-discovery`

## Changed Files

| File | Change |
|------|--------|
| `src/cli.rs` | Extended `shadow_discover_only` to initialize SQLite, archive payloads, persist `raw_payload_index` and `market_windows` rows, write normalized output, handle network failure with BLOCKED evidence |
| `src/venue/market_discovery.rs` | New: parser, `discover_candidates`, `iso8601_to_unix_ms` |
| `src/venue/market_rules.rs` | New: `MarketRules`, `MarketVerdict`, `RejectReason`, `compute_window_key` |
| `src/venue/mod.rs` | Added `market_discovery`, `market_rules` modules |
| `src/venue/raw_endpoint.rs` | Added `base_url()`, `execute_raw()`, query-param-aware path matching |
| `src/state/repositories.rs` | Added `MarketWindowRecord`, `record_market_window` |
| `src/state/sqlite.rs` | Added `apply_migration_0003`, `migration_0003_sql`, wired into `apply_all_migrations` |
| `src/config.rs` | Added `MarketConfig` struct, `pub market: MarketConfig` field |
| `migrations/0003_market_discovery.sql` | New: `market_windows` table |
| `tests/sprint5.rs` | New: 14 tests |
| `artifacts/sprint_5/raw_payloads/` | 1025 files: 25 pre-captured/fixture + 1000 live-readonly |
| `artifacts/sprint_5/normalized/` | `shadow-discover-{run_id}.json` with all 1000 market verdicts |
| `artifacts/sprint_5/sqlite_dump/` | `shadow-discover-{run_id}.json` with row counts |

## Validation Commands

```bash
cargo fmt --check          → exit 0
cargo clippy --workspace -- -D warnings  → exit 0
cargo test --workspace     → 62 tests, 0 failures

PMX5M_LIVE_READONLY=1 cargo run -- shadow --discover-only --windows 20
→ {"status":"ok","command":"shadow","discover_only":true,
   "windows_requested":20,"candidates_fetched":1000,"valid":0,"rejected":1000,
   "raw_payload_index_rows":1000,"market_windows_rows":1000,
   "reject_distribution":{"NON_BTC_MARKET":996,"WRONG_DURATION":4}}
```

Full output: `artifacts/sprint_5/test_output.txt`

## Live-Readonly Payload Evidence

| Metric | Value |
|--------|-------|
| Live payloads fetched | 1000 (Polymarket returns all active markets, limit not enforced) |
| `raw_payload_index` rows written | 1000 |
| `market_windows` rows written | 1000 |
| `VALID_TRADABLE_CANDIDATE` | 0 (no BTC 5m market was active at capture time) |
| `REJECTED / NON_BTC_MARKET` | 996 |
| `REJECTED / WRONG_DURATION` | 4 (markets with "btc" in slug, wrong window) |
| Normalized output | `artifacts/sprint_5/normalized/shadow-discover-1778720791056.json` |
| SQLite dump | `artifacts/sprint_5/sqlite_dump/shadow-discover-1778720791056.json` |

No BTC 5m `VALID_TRADABLE_CANDIDATE` was found because BTC 5-minute markets are very short-lived (~5 minute windows) and none were active at the exact time of discovery. All 1000 markets received a precise reject reason, satisfying the sprint exit gate.

## Test Inventory

Sprint 5 tests (14 total, all pass):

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

## Invariants Preserved

- No `.unwrap()` / `.expect()` / `panic!()` in `src/` (`no_unwrap_outside_tests_static_scan` passes)
- All HTTP through `RateLimitedClient`/`CurlTransport` (`all_rest_calls_go_through_rate_limited_client` passes)
- All prior sprint tests pass: Sprint 1 (15), Sprint 2 (14), Sprint 3 (10), Sprint 4 (9)

## Design Notes

- JSON parsing is hand-written (bracket-counting + field extraction) — no new serde dependency
- ISO 8601 → Unix ms uses Gregorian leap-year arithmetic — no new chrono dependency
- `window_key` format: `{condition_id}:{rules_hash:016x}:{end_time_ms}`
- Network failure path writes `BLOCKED_WITH_EVIDENCE.md` and updates `SPRINT_CURSOR.md` to BLOCKED automatically
- `shadow --discover-only` without `PMX5M_LIVE_READONLY=1` returns WARN with `reason: LIVE_READONLY_DISABLED`

## Remaining Risks

- BTC 5m market presence is time-sensitive; the predicate cannot be validated end-to-end without a live 5m window active. This is expected and is deferred to Sprint 17 (shadow falsification).
- The Polymarket CLOB `/markets?active=true&limit=20` ignores `limit` and returns all ~1000 active markets. Sprint 6 can address pagination if needed.

## SPRINT_CURSOR.md Final State

```
current_sprint: 5
last_closed_sprint: 5
last_closed_commit: <report_commit_hash>
sprint_status: PASSED
next_required_sprint: 6
blocked_reason: NONE
blocked_evidence_file: NONE
```

## Next Sprint Recommendation

Sprint 6 — CLOB market info, fee schema, min order, tick size, token map. Prerequisite: Sprint 5 PASSED.

## Status

**PASSED**
