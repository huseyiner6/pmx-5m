# Sprint 8 Report — RTDS / Chainlink Reference + CEX Tick Stream

## Status: PASSED

## Commit Accounting

| Role | Commit |
|------|--------|
| `sprint_8_implementation_commit` | `9230dfcd7b5e458195a5e5b0d4a8727adafc38b3` |
| `verified_head_commit` | `9230dfcd7b5e458195a5e5b0d4a8727adafc38b3` |

## Scope

Sprint 8 implements the data layer for reference price feeds and CEX tick stream,
plus basis monitoring logic required for trade qualification.

### New modules

| Module | Purpose |
|--------|---------|
| `src/data/chainlink_reference.rs` | Chainlink/RTDS tick, feed snapshot, RTDS disconnect |
| `src/data/cex_tick_stream.rs` | CEX tick (Binance), feed snapshot |
| `src/data/basis_monitor.rs` | `compute_basis_bps`, `evaluate_basis`, `BasisVerdict` |
| `src/data/reference_snapshot.rs` | `ReferenceSnapshotRecord` for persistence |
| `src/data/mod.rs` | Module declarations |

### Schema

- Migration `0005_reference_snapshots.sql` adds `reference_snapshots` table
- `record_reference_snapshot()` added to `src/state/repositories.rs`

### Config

- `DataConfig` struct added to `src/config.rs`
- Fields: `primary_reference`, `volatility_feed`, `max_chainlink_age_ms`, `max_cex_tick_age_ms`, `max_basis_bps`

### CLI

- `latency-probe --feeds` — probes feed connectivity (WARN when `LIVE_READONLY` disabled)
- `shadow --data-only --windows N` — runs shadow mode with data-feed context

## Design Decisions

**Chainlink feed doctrine** — `suitable_for_volatility()` returns `false` on `ChainlinkTick`;
CEX ticks return `true`. This enforces the sparse-tick rule: Chainlink is settlement
reference only, never used for realized volatility estimation.

**Missing timestamp = hard reject** — `ChainlinkFeedSnapshot` and `CexFeedSnapshot` with
`timestamp_ms: None` return `is_valid() = false` and `to_tick() = None`. No silent defaults.

**Age from exchange-calibrated clock** — staleness is `observed_at_ms - timestamp_ms`.
The boundary condition: `age_ms == max_age_ms` is fresh (inclusive), `age_ms > max_age_ms` is stale.

**Basis thresholds** — hard-coded semantics:
- `> max_basis_bps` → `SkipAboveThreshold` (rejects trade)
- `> 5 && <= max_basis_bps` → `MidBasisShrinkRequired` (probability shrink)
- `<= 5` → `Clean`

## Gates

| Gate | Result |
|------|--------|
| `cargo fmt --check` | PASS |
| `cargo clippy --workspace -- -D warnings` | PASS |
| `cargo test --workspace` | PASS — 101/101 |
| `RUST_LOG=debug cargo test secret -- --nocapture` | PASS |
| `./scripts/secret_scan.sh` | PASS |
| `cargo run -- latency-probe --feeds` | PASS (WARN/LIVE_READONLY_DISABLED) |
| `cargo run -- shadow --data-only --windows 20` | PASS (WARN/LIVE_READONLY_DISABLED) |

## Test Results

```
tests/sprint8.rs — 10/10 passed

test basis_above_15bps_rejects_trade                                          ok
test basis_bps_computed_correctly                                             ok
test basis_5_to_15bps_shrinks_probability_toward_half_or_persists_mid_basis_verdict ok
test chainlink_reference_stale_rejects_trade                                  ok
test cex_tick_stale_rejects_trade                                             ok
test chainlink_sparse_feed_not_used_for_volatility                            ok
test feed_age_uses_monotonic_or_exchange_calibrated_time                      ok
test feed_snapshot_without_timestamp_rejected                                 ok
test rtds_disconnect_marks_feed_stale                                         ok
test reference_snapshot_persisted                                             ok
```
