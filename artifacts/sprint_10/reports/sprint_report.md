# Sprint 10 Report

## Status

PASSED

Implementation commit recorded in cursor:

```text
0a2dab9e73248cf9c1a77eefbb90fc78c5c165e8
```

## Changed Files

```text
config.example.toml
migrations/0006_sprint10_ev.sql
src/cli.rs
src/config.rs
src/state/repositories.rs
src/state/sqlite.rs
src/strategy/ambiguity_model.rs
src/strategy/ev_model.rs
src/strategy/fee_model.rs
src/strategy/mod.rs
src/strategy/vwap.rs
src/venue/mod.rs
src/venue/orderbook.rs
tests/sprint10.rs
artifacts/sprint_10/raw_payloads/orderbook_fixture_btc5m_up.json
artifacts/sprint_10/normalized/
artifacts/sprint_10/sqlite_dump/
artifacts/sprint_10/test_output.txt
SPRINT_CURSOR.md
artifacts/sprint_10/reports/sprint_report.md
```

## New Modules / Records

```text
src/venue/orderbook.rs
  PriceLevel
  OrderbookSnapshot
  parse_orderbook_snapshot

src/strategy/vwap.rs
  VwapInput
  VwapResult
  VwapError
  compute_executable_vwap

src/strategy/ambiguity_model.rs
  AmbiguityInput
  AmbiguityOutput
  AmbiguityError
  compute_ambiguity_adjusted_payout

src/strategy/ev_model.rs
  DecisionInput
  DecisionOutput
  DecisionSide
  ConflictVerdict
  evaluate_decision

src/strategy/fee_model.rs
  FeeModelError
  compute_fee_per_share

src/state/repositories.rs
  BookSnapshotRecord
  DecisionRecord
  RiskGateEvaluationRecord
```

## Persistence

Migration `0006_sprint10_ev.sql` adds:

```text
book_snapshots
decisions
risk_gate_evaluations
```

The latest `pmx5m shadow --ev-only --windows 50` run produced:

```text
book_snapshots: 50
decisions: 50
risk_gate_evaluations: 50
rejected: 50
live_orders: false
```

## Command Output

Full command output is stored verbatim in:

```text
artifacts/sprint_10/test_output.txt
```

Summary of required commands:

```text
$ cargo fmt --check
PASS

$ cargo clippy --workspace -- -D warnings
PASS

$ cargo test --workspace
PASS: 140 tests passed, 0 failed

$ RUST_LOG=debug cargo test secret -- --nocapture
PASS: 5 targeted tests passed, 0 failed

$ ./scripts/secret_scan.sh
secret_scan.sh: all checks passed (private key detection intact, artifact ids clean)

$ cargo run -- shadow --ev-only --windows 50
{"status":"ok","command":"shadow","ev_only":true,"windows_requested":50,"live_orders":false,"fixture_source":"deterministic_archived_orderbook_like_fixture","book_snapshots":50,"decisions":50,"rejected":50,"risk_gate_evaluations":50}
```

## Failed / Blocked Tests

None in the final required command run.

## Orderbook Fixture Source

Live-readonly orderbook capture was not available in this environment. Sprint 10 uses a deterministic archived orderbook-like fixture:

```text
artifacts/sprint_10/raw_payloads/orderbook_fixture_btc5m_up.json
```

Limitation: this validates parsing, VWAP depth sweeping, fee/EV decomposition, persistence, and skip behavior, but not live orderbook feed freshness or adverse-selection behavior. Those remain Sprint 11 scope.

## EV Decomposition Example

Latest persisted decision row example:

```text
window_key: cond-s10-btc5m:sprint10:0049
condition_id: cond-s10-btc5m
side: UP
p_model: 0.694813365446
p_ambiguous_50_50: 0.001
p_refund: 0.0
binary_mass: 0.999
expected_payout_side: 0.694618552080
executable_vwap_price: 0.523715415020
best_ask: 0.520000000000
expected_fill_ratio: 1.0
fee_per_share: 0.004988751582
slippage: 0.003715415020
latency_buffer: 0.005
model_error_buffer: 0.010
settlement_ambiguity_buffer: 0.001
net_ev_side_per_share: 0.146198970459
expected_order_ev: positive before conflict gate
conflict_spread: 0.150000000000
conflict_verdict: SKIP_INTERNAL_CONFLICT
reject_reason: SKIP_INTERNAL_CONFLICT
first_failed_gate: GATE_INTERNAL_CONFLICT
```

## Fee Model Source Explanation

Production decision fee computation uses `FeeModelInput::from_live_schema(...)` and `compute_fee_per_share(...)`.

Formula:

```text
fee_per_share = fee_rate_live * executable_vwap_price * (1 - executable_vwap_price)
```

`FeeModelInput::from_hardcoded_rate(...)` is rejected by `compute_fee_per_share`. Unknown/missing/conflicting fee schemas remain no-trade states and preserve `NO_TRADE_FEE_SCHEMA_UNKNOWN` behavior from Sprint 6.

## Ambiguity Normalization

The ambiguity model computes:

```text
binary_mass = 1 - p_ambiguous_50_50 - p_refund
p_win_side = p_model_side * binary_mass
p_loss_side = (1 - p_model_side) * binary_mass
```

It rejects negative ambiguity/refund probabilities, negative binary mass, invalid model probability, invalid refund payout, and probability mass that does not normalize to 1.0 within `1e-9`.

50/50 outcomes contribute `0.50` per share. Refund payout uses explicit `expected_refund_per_share`; refund PnL is not assumed to be zero.

## Conflict Skip Example

`shadow --ev-only` intentionally uses placeholder module probabilities that disagree:

```text
[p_model, p_model - 0.12, p_model + 0.03]
```

For the fixture:

```text
conflict_spread = 0.15
max_conflict_spread = 0.08
reject_reason = SKIP_INTERNAL_CONFLICT
first_failed_gate = GATE_INTERNAL_CONFLICT
```

This is a pre-order filter. The contradictory signals are not averaged into confidence.

## Mutation-Style Sanity Check

Mutation applied temporarily:

```rust
let conflict_verdict = if false && conflict_spread > input.max_conflict_spread {
```

Command:

```text
cargo test conflict_spread_above_threshold_skips_internal_conflict -- --nocapture
```

Expected failure observed:

```text
assertion `left == right` failed
  left: Pass
 right: SkipInternalConflict
test conflict_spread_above_threshold_skips_internal_conflict ... FAILED
```

The mutation was restored and the same test passed.

## Remaining Risks

```text
- Fixture is deterministic, not live-readonly orderbook capture.
- Placeholder module probabilities are persisted only for Sprint 10 conflict plumbing.
- No live execution was implemented.
- No FAK executor was implemented.
- Risk gate engine is not implemented; only first-failure persistence required by Sprint 10 was added.
- Adverse selection, stale book age, tick-size-change invalidation, and book stability scoring remain Sprint 11+.
```

## Next Sprint Recommendation

Sprint 11 can begin. Keep scope limited to adverse selection, latency buffer, and tick-size-change guard. Do not implement FAK execution until Sprint 14.

## Final SPRINT_CURSOR.md

```text
current_sprint: 10
last_closed_sprint: 10
last_closed_commit: 0a2dab9e73248cf9c1a77eefbb90fc78c5c165e8
sprint_status: PASSED
next_required_sprint: 11
blocked_reason: NONE
blocked_evidence_file: NONE
```
