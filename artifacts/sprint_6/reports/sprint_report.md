# Sprint 6 Report — CLOB Market Info, Fee Schema, Min Order, Tick Size, Token Map

## Summary

Sprint 6 implements the CLOB market-info pipeline and fee schema evaluation. The system now calls the live Polymarket `/clob-markets/{condition_id}` endpoint, extracts `mos`, `mts`, and token map, builds a `FeeSchema` from live API data, evaluates fee verdicts per PDR §7.7, persists `fee_snapshots` rows before any trade decision, and updates `market_windows` with fee fields. The `pmx5m shadow --market-info-only --windows 20` command runs the full live-readonly pipeline when `PMX5M_LIVE_READONLY=1` is set.

## Branch

`sprint/006-clob-market-info`

## Changed Files

| File | Change |
|------|--------|
| `src/venue/clob_market_info.rs` | New: `ClobMarketInfo`, `fetch_clob_market_info`, `parse_clob_market_info_body`, token array parser, FNV-1a hash, `doc_live_mismatch` detection |
| `src/venue/fee_schema.rs` | New: `FeesEnabled`, `FeesEnabledSource`, `FeeAuthority`, `FeeVerdict`, `FeeSchema`, `fee_schema_from_live` |
| `src/strategy/mod.rs` | New: module root |
| `src/strategy/fee_model.rs` | New: `FeeModelInput`, `FeeModelInputSource`, `validate_order_size`, `validate_tick_size` |
| `src/venue/mod.rs` | Added `clob_market_info`, `fee_schema` modules |
| `src/lib.rs` | Added `strategy` module |
| `src/state/repositories.rs` | Added `FeeSnapshotRecord`, `record_fee_snapshot`, `fee_snapshot_exists_for_window`, `MarketWindowFeeUpdate`, `update_market_window_fee_fields` |
| `src/state/sqlite.rs` | Added `apply_migration_0004` (guarded), `migration_0004_sql`, wired into `apply_all_migrations` |
| `src/venue/raw_endpoint.rs` | Added `/clob-markets/` and `/markets/` prefix to registered paths |
| `src/cli.rs` | Added `--market-info-only` branch in `shadow_command`, `shadow_market_info_only` function |
| `migrations/0004_fee_snapshots.sql` | New: `fee_snapshots` table, `ALTER TABLE market_windows` for fee columns |
| `tests/sprint6.rs` | New: 18 tests |
| `artifacts/sprint_6/raw_payloads/` | 22 files: 2 fixtures + 20 live-readonly clob-markets payloads |
| `artifacts/sprint_6/normalized/` | `shadow-market-info-{run_id}.json` with all 20 market verdicts |
| `artifacts/sprint_6/sqlite_dump/` | `shadow-market-info-{run_id}.json` with row counts |

## Validation Commands

```bash
cargo fmt --check          → exit 0
cargo clippy --workspace -- -D warnings  → exit 0
cargo test --workspace     → 80 tests, 0 failures

PMX5M_LIVE_READONLY=1 cargo run -- shadow --market-info-only --windows 20
→ {"status":"ok","command":"shadow","market_info_only":true,
   "windows_requested":20,"market_info_fetched":20,
   "fee_snapshots":20,"market_windows_rows":20,
   "doc_live_mismatch_count":20}
```

Full output: `artifacts/sprint_6/test_output.txt`

## Live-Readonly Market Info Evidence

| Metric | Value |
|--------|-------|
| Live clob-markets payloads fetched | 20 |
| `fee_snapshots` rows written | 20 |
| `market_windows` rows written (with fee fields) | 20 |
| `raw_payload_index` rows written | 20 |
| `doc_live_mismatch` | 20 of 20 (all markets) |
| Fee verdict observed | `NO_TRADE_FEE_SCHEMA_UNKNOWN` (for all 20) |
| Normalized output | `artifacts/sprint_6/normalized/shadow-market-info-1778722712175.json` |
| SQLite dump | `artifacts/sprint_6/sqlite_dump/shadow-market-info-1778722712175.json` |

## DOC_LIVE_MISMATCH Finding

PDR §7.4 specifies fee fields `fd`, `fd.r`, `fd.e`, `fd.to`, `tbf`, `mbf`, `fees_enabled` from `getClobMarketInfo()`. The live `/clob-markets/{condition_id}` endpoint does NOT return any of these fields. All 20 live calls produced `doc_live_mismatch = true`.

Fields actually returned by live `/clob-markets/{cid}`:
- `gst` (game start time), `r.moas`, `t[]` (token array with `t`=id, `o`=outcome), `c` (condition_id), `sd` (seconds delay), `mos` (min order size), `mts` (min tick size), `cbos`, `ibce`

Fields from `/markets` list: `maker_base_fee: 0`, `taker_base_fee: 0` (but no `fd` struct, no `fees_enabled`).

Per PDR §7.7: "If fees_enabled is UNKNOWN and fd.r is missing: NO_TRADE_FEE_SCHEMA_UNKNOWN". This is the correct verdict for all 20 markets. No shadow trade would be placed until these fields are available from the API.

## Fee Schema Design

- `FeeSchema.fd_present`: tracks whether the `fd` object was in the API response (distinguishes `NoTradeFeeDetailsMissing` from `NoTradeFeeRateMissing`)
- `FeeSchema.schema_conflict`: set when internally contradictory fee fields are detected under a documented equivalence — not triggered by fd.r vs tbf mismatch (no documented conversion per PDR)
- `FeeModelInput.source`: `LiveApi` vs `Hardcoded` — hardcoded inputs fail `validate()` with `NO_HARDCODED_PRODUCTION_FEE_RATE`
- `validate_order_size(size, mos)`: rejects orders below minimum order size
- `validate_tick_size(price, mts)`: exact integer arithmetic (no float) to check price alignment to tick

## Test Inventory

Sprint 6 tests (18 total, all pass):

| Test | Category |
|------|----------|
| `clob_market_info_required_before_trade` | Required gate |
| `fee_rate_missing_rejects_trade` | Required predicate |
| `fee_details_missing_rejects_trade` | Required predicate |
| `fee_schema_conflict_rejects_trade` | Required predicate |
| `fee_authority_prefers_fd_when_present` | Required authority |
| `fee_authority_blocks_tbf_only_without_proven_conversion` | Required authority |
| `fee_schema_conflict_uses_documented_equivalence_only` | Required conflict guard |
| `fees_enabled_unknown_with_fd_warns_not_blocks` | Required warn path |
| `fees_enabled_unknown_without_fd_blocks` | Required block path |
| `fee_model_uses_live_market_fee_data` | Required live data |
| `hardcoded_fee_rate_mutation_fails` | Required no-hardcode guard |
| `builder_fee_enabled_requires_explicit_fee` | Required builder fee |
| `minimum_order_size_enforced` | Required mos |
| `tick_size_enforced` | Required mts |
| `fee_details_persisted` | Required persistence |
| `fee_snapshot_required_before_decision_trade` | Required ordering |
| `token_ids_match_discovery_payload` | Required token consistency |
| `doc_live_mismatch_logged_when_fields_conflict` | Required mismatch log |

## Invariants Preserved

- No `.unwrap()` / `.expect()` / `panic!()` in `src/` (`no_unwrap_outside_tests_static_scan` passes)
- All HTTP through `RateLimitedClient`/`CurlTransport` (`all_rest_calls_go_through_rate_limited_client` passes)
- All prior sprint tests pass: Sprint 1 (15), Sprint 2 (14), Sprint 3 (10), Sprint 4 (9), Sprint 5 (14)

## Exit Gate Verification

```
market_windows table has fee_rate_live, fee schema fields, mos, mts, token ids
  → market_windows updated with fee_verdict, mos, mts, up_token_id_clob, down_token_id_clob ✓

fee_snapshots written before any tradable decision
  → fee_snapshot_required_before_decision_trade test verifies ordering ✓
  → 20 fee_snapshot rows written in live run ✓
```

Valid tradable candidates: 0 (no BTC 5m markets active at capture time; fee_verdict would block anyway due to missing fee fields from API).

## Status

**PASSED**
