# PMX-5M Sprint Execution Contract v1.0

**Product:** PMX-5M  
**Purpose:** 18-sprint build plan for small-capital live Polymarket BTC 5-minute Up/Down execution engine  
**Primary language:** Rust  
**Target venue:** Polymarket CLOB V2  
**Document status:** Clean sprint contract for a new agent with no prior context  
**Last updated:** 2026-05-13  
**Canonical companion document:** `pdr.md`

---

## 0. How to Use This Document

This file is the complete current sprint contract.

A new build agent must treat this document and `pdr.md` as the only valid project context.

```text
Use only this file and `pdr.md` as the current project source.
Do not infer from any external project memory.
Do not implement future sprint features unless required as interfaces/stubs.
Do not weaken previous sprint invariants.
If an API/SDK gap blocks the sprint, stop and write BLOCKED_WITH_EVIDENCE.md.
```

---

## 1. Net Decision

This project must reach v1.0 canary-live product + monetization verdict by Sprint 18.

After Sprint 18, exactly one of these outcomes must be produced:

```text
A) CONTINUE:
Canary live execution works, order-state/PnL/reconciliation are clean, and edge remains worth testing.

B) BLOCKED/KILL/PIVOT:
Edge is gone, venue/reconciliation/geoblock/time/settlement risk kills the product, or live execution is blocked for the operator.
```

This plan exists to prevent infinite infrastructure building.

Sprint 18 does not need to prove a money-printing bot. It must prove whether the product can safely execute live canary orders and whether the edge deserves continuation.

---

## 2. Sprint Count and Phase Map

```text
Total: 18 sprints

Build sprints: 1–16
Shadow falsification: 17
Live canary + settlement/monetization verdict: 18
```

Sprint definition:

```text
One sprint = one mergeable PR + working command + realistic test package + journal artifact.
```

Failure rule:

```text
If a sprint fails, no new sprint opens.
The same sprint is repeated.
Sprint number does not advance.
```

---

## 3. Global Sprint Pass Rules

Every sprint must produce these seven proofs before it can close:

```text
1. cargo fmt --check
2. cargo clippy --workspace -- -D warnings
3. cargo test --workspace
4. relevant command runs
5. SQLite migration deterministically works, and rollback is tested if applicable
6. fixture / live-readonly / integration evidence is produced
7. artifacts/sprint_N/reports/sprint_report.md includes:
   - changed files
   - new modules/classes
   - command output
   - full test output
   - failed/blocked tests
   - remaining risks
   - next sprint recommendation
8. SPRINT_CURSOR.md is updated consistently with the sprint result
```

---

## 4. Fake Test Ban

Forbidden:

```text
assert!(true)
happy-path-only mocks
mock-only venue compatibility
hand-written fixture pretending to prove live compatibility
test-only config schema
disabled production invariant inside tests
execution sprint claiming live readiness while allow_real_orders=false only
PnL test without fill + fee + settlement/wallet delta
timeout test that does not enter unknown-order reconciliation
secret redaction test that only scans source files
generic 400 silently classified as FAK no-fill
fee rate hardcoded in production path
sigma unit left implicit
healthy sigma rejected solely because stress test was not required
basis penalty directionally subtracted from UP only
ambiguity/refund probability mass added without normalization
tick-size-change ignored
```

Required:

```text
test one bug this sprint exists to prevent
capture real tracing logs for secret tests
use captured venue payloads for contract tests
persist reject reasons for failed gates
write audit rows for important transitions
```

---

## 5. Artifact Standard

Every sprint from Sprint 5 onward must create:

```text
artifacts/sprint_N/
  raw_payloads/
  normalized/
  sqlite_dump/
  reports/
  test_output.txt
  sprint_report.md
```

Every sprint with live-readonly data must include:

```text
raw_payload_index rows
payload hashes
file paths
timestamped capture metadata
normalization output
```

---

## 6. Mutation-Style Sanity Checks

Before closing each logic-heavy sprint, the agent must intentionally break one invariant and show test failure.

Examples:

```text
remove fee buffer -> EV test fails
hardcode fee rate -> fee test fails
use 1 - ask as probability -> model test fails
use annualized sigma directly -> sigma unit test fails
reject healthy sigma because stress test was not required -> sigma stress test fails
subtract basis penalty from UP only -> basis-bias test fails
add ambiguity probability without shrinking binary mass -> EV probability normalization test fails
ignore stale clock -> time test fails
ignore tick_size_change -> tick-size test fails
assume timeout no-fill -> execution test fails
classify generic 400 as no-fill -> response classifier test fails
mark unresolved PnL realized -> ledger test fails
```

The broken mutation does not remain in the final PR.

---


## 7. Sprint Cursor Contract

`SPRINT_CURSOR.md` is the project progress lock. It prevents Codex from inventing extra infrastructure sprints or silently advancing after a failed sprint.

Required file after Sprint 1:

```text
current_sprint:
last_closed_sprint:
last_closed_commit:
sprint_status: NOT_STARTED | IN_PROGRESS | PASSED | FAILED | BLOCKED
next_required_sprint:
blocked_reason:
blocked_evidence_file:
```

Rules:

```text
If sprint_status = PASSED:
  next_required_sprint = current_sprint + 1

If sprint_status = FAILED:
  next_required_sprint = current_sprint

If sprint_status = BLOCKED:
  do not open a future sprint

Codex may not create Sprint N.1, Sprint N-hotfix, Sprint N-infra, or any unscheduled bridge sprint.

Any defect discovered during Sprint N is either:
  a) fixed inside Sprint N if required for its exit gate, or
  b) recorded as remaining risk for its scheduled future sprint.
```

Every sprint report must quote the final `SPRINT_CURSOR.md` contents.

---
## 8. Sprint Dependency Graph

```text
1 config/CLI/DB/audit foundations
  -> 2 secrets/kill switch
  -> 3 time
  -> 4 SDK/raw/rate-limit
  -> 5 discovery
  -> 6 market info/fee schema/tick size
  -> 7 geoblock/wallet
  -> 8 reference feeds
  -> 9 volatility/model units
  -> 10 VWAP/EV/ambiguity haircut
  -> 11 adverse selection/tick-size-change guard
  -> 12 risk gates
  -> 13 sizing/dust/exposure
  -> 14 FAK execution/response classification/reconciliation
  -> 15 PnL/wallet reconciliation
  -> 16 redemption/panic/reporting
  -> 17 shadow 100 windows
  -> 18 live canary/verdict
```

No sprint may be parallelized before Sprint 8 except documentation/reporting helpers.

Reason:

```text
venue truth, time, key safety, geoblock, fee, and market metadata are upstream safety constraints.
```

---

## 9. Agent Instruction to Paste Before Every Sprint

```text
You are implementing Sprint N only.

Do not implement future sprint features unless they are required interfaces or stubs.
Do not weaken previous invariants.
Do not replace real compatibility checks with mocks.
Do not write tests that only prove your implementation.
Write at least one test that would fail under the exact bug this sprint is meant to prevent.
Every production endpoint call must go through RateLimitedClient.
Every trade decision must persist enough evidence to be audited later.
Every state transition must be persisted when a stateful entity changes.
If an invariant cannot be implemented because the SDK/API lacks support, stop and write BLOCKED_WITH_EVIDENCE.md.
```

---

# Phase 1 — Build Skeleton Without Lying

## Sprint 1 — Repo, CLI, config, SQLite, audit foundations, strict failure culture

### Aim

Create the project skeleton. No venue, model, or execution yet. The agent can no longer invent arbitrary structure.

### Implement

```text
src/main.rs
src/cli.rs
src/config.rs
src/state/sqlite.rs
src/state/repositories.rs
migrations/0001_init.sql
config.example.toml
SPRINT_CURSOR.md
Makefile or justfile
.github/workflows/ci.yml if repo supports it
```

Initial SQLite support should include:

```text
runs
state_transitions
raw_payload_index
clock_samples
sprint_cursor_history
```

Other final tables may be introduced later by sprint-specific migrations.

### Commands

```bash
pmx5m --help
pmx5m setup --dry-run
pmx5m doctor --offline
```

### Tests

```text
config_loads_example_toml
config_rejects_missing_required_sections
config_rejects_allow_real_orders_true_without_explicit_env
cli_exposes_all_required_commands
sqlite_migration_0001_is_idempotent
sqlite_wal_enabled_when_configured
runs_table_created
state_transitions_table_created
raw_payload_index_table_created
sprint_cursor_created_with_current_sprint_1
sprint_cursor_blocks_unscheduled_sprint_numbers
sprint_cursor_failed_sprint_does_not_advance
sprint_cursor_passed_sprint_advances_to_next_required_sprint
no_unwrap_outside_tests_static_scan
```

### Realistic test requirement

`config.example.toml` must be parsed by the real config loader. No test-only config schema.

### Exit gate

```text
cargo fmt/check/clippy/test pass
pmx5m doctor --offline exits with structured missing dependency failures, not panic
SQLite WAL is enabled when configured
SPRINT_CURSOR.md exists and points to Sprint 2 only after Sprint 1 passes
```

### Confidence

```text
0.95
```

---

## Sprint 2 — Key manager, redaction, STOP_TRADING primitive

### Aim

Build the real-money product’s security core. If secrets leak, the project is dead.

### Implement

```text
src/wallet/key_manager.rs
src/wallet/secret_redaction.rs
src/wallet/signer_health.rs
src/risk/kill_switch.rs
state repositories for STOP_TRADING and secret-safe reports
```

### Commands

```bash
pmx5m doctor --secrets-check
pmx5m panic --dry-run
```

### Tests

```text
env_key_loaded_as_secretstring
missing_key_fails_doctor
invalid_private_key_fails_doctor
secret_redaction_removes_env_private_key
secret_redaction_removes_0x_64_hex_pattern
secret_not_visible_in_debug_output
panic_creates_stop_trading_file
stop_trading_file_blocks_run
report_command_cannot_initialize_key_manager
shadow_command_does_not_access_private_key_by_default
wallet_snapshot_cannot_include_private_key_material
```

### Realistic test requirement

Test log capture must use real `tracing_subscriber`. Regex source-file scans alone are insufficient.

### Exit gate

```bash
RUST_LOG=debug cargo test secret -- --nocapture
```

No secret may appear in captured logs.

### Confidence

```text
0.90
```

---

## Sprint 3 — Time authority: NTP, Polymarket server time, monotonic RTT

### Aim

A 5-minute market cannot trust local wall clock alone.

### Implement

```text
src/time/ntp_monitor.rs
src/time/exchange_time.rs
src/time/clock_skew_guard.rs
src/time/monotonic_clock.rs
src/venue/server_time.rs
clock_samples repository
```

### Commands

```bash
pmx5m doctor --time
pmx5m latency-probe --time-only
```

### Tests

```text
monotonic_clock_used_for_rtt
server_time_offset_computed_correctly
clock_sample_stale_blocks_order
ntp_unsynced_blocks_live_orders
http_date_header_offset_warns_or_halts
exchange_time_used_for_expiry
time_remaining_uses_exchange_offset
clock_sample_persisted
```

### Realistic test requirement

Unit tests use fixed fake clocks, but one integration test must hit `/time` in read-only mode when:

```bash
PMX5M_LIVE_READONLY=1
```

### Exit gate

```text
doctor --time gives GREEN/WARN/FAIL, never UNKNOWN
```

### Confidence

```text
0.88
```

---

# Phase 2 — Venue Truth Before Strategy

## Sprint 4 — SDK compatibility, raw endpoint wrapper, rate-limited client

### Aim

Verify SDK compatibility early and define where raw HTTP is allowed.

### Implement

```text
src/venue/polymarket_client.rs
src/venue/raw_endpoint.rs
src/venue/error_map.rs
src/execution/rate_limited_client.rs
```

### Commands

```bash
pmx5m doctor --venue-readonly
```

### Tests

```text
sdk_version_locked
client_initializes_readonly
raw_endpoint_requires_typed_request_response
raw_endpoint_rejects_unregistered_url
all_rest_calls_go_through_rate_limited_client
429_backoff_computed_with_jitter_bounds
venue_errors_mapped_to_internal_error_enum
raw_payload_index_points_to_existing_artifact_file
```

### Realistic test requirement

SDK smoke test must compile against:

```toml
polymarket_client_sdk_v2 = "=0.6.0-canary.1"
```

Read-only client must call a harmless server-time/health endpoint.

### Exit gate

```text
readonly client can call server-time or equivalent
no raw reqwest call outside RateLimitedClient/raw_endpoint
```

### Confidence

```text
0.82
```

---

## Sprint 5 — Market discovery and BTC 5m predicate

### Aim

The bot must never trade the wrong market.

### Implement

```text
src/venue/market_discovery.rs
src/venue/market_rules.rs
market_windows repository
window_key generator
raw discovery payload archival
```

### Commands

```bash
pmx5m shadow --discover-only --windows 20
```

### Tests

```text
btc_5m_slug_candidate_detected
non_btc_market_rejected
wrong_duration_market_rejected
missing_condition_id_rejected
missing_token_ids_rejected
ambiguous_token_mapping_rejected
window_key_changes_when_rules_hash_changes
window_key_stable_for_same_market
market_without_end_time_rejected
raw_payload_index_written_for_discovery_capture
```

### Realistic test requirement

Use at least 10 captured real market payloads from live-readonly discovery.

Synthetic fixtures alone do not pass.

### Exit gate

```text
20 discovered candidates produce either VALID_TRADABLE_CANDIDATE or precise reject reason
```

### Confidence

```text
0.78
```

---

## Sprint 6 — CLOB market info, fee schema, min order, tick size, token map

### Aim

No order without market info. Strategy cannot begin before this sprint.

### Implement

```text
src/venue/clob_market_info.rs
src/venue/fee_schema.rs
src/strategy/fee_model.rs
state/repositories/market_windows.rs
fee_snapshots table/repository
```

### Commands

```bash
pmx5m shadow --market-info-only --windows 20
```

### Tests

```text
clob_market_info_required_before_trade
fee_rate_missing_rejects_trade
fee_details_missing_rejects_trade
fee_schema_conflict_rejects_trade
fee_authority_prefers_fd_when_present
fee_authority_blocks_tbf_only_without_proven_conversion
fee_schema_conflict_uses_documented_equivalence_only
fees_enabled_unknown_with_fd_warns_not_blocks
fees_enabled_unknown_without_fd_blocks
fee_model_uses_live_market_fee_data
hardcoded_fee_rate_mutation_fails
builder_fee_enabled_requires_explicit_fee
minimum_order_size_enforced
tick_size_enforced
fee_details_persisted
fee_snapshot_required_before_decision_trade
token_ids_match_discovery_payload
doc_live_mismatch_logged_when_fields_conflict
```

### Realistic test requirement

At least 20 live-readonly market-info calls must be captured and persisted.

### Exit gate

```text
market_windows table has fee_rate_live, fee schema fields, mos, mts, token ids for every accepted candidate
fee_snapshots written before any tradable decision
```

### Confidence

```text
0.86
```

---

## Sprint 7 — Geoblock, auth health, wallet/funder/signature validation

### Aim

Canary live cannot start if compliance, wallet, or signing state is unknown.

### Implement

```text
src/venue/geoblock.rs
src/wallet/signer_health.rs
src/wallet/gas_balance.rs
src/venue/approvals.rs
doctor live checks
wallet_snapshots repository
```

### Commands

```bash
pmx5m doctor --live-preflight
```

### Tests

```text
geoblock_blocked_halts
geoblock_unknown_blocks_live_orders
geoblock_endpoint_unavailable_blocks_live_orders
geoblock_blocked_sets_blocked_by_operator_geography_verdict
wallet_signature_type_missing_fails_doctor
funder_address_missing_fails_doctor
signer_funder_mismatch_fails_doctor
approval_missing_blocks_live_orders
pUSD_balance_insufficient_blocks_live_orders
gas_insufficient_blocks_redemption_not_shadow
wallet_snapshot_written_without_secret_material
```

### Realistic test requirement

Geoblock tests must include:

```text
1. blocked fixture
2. allowed fixture
3. endpoint unavailable fixture
4. live-readonly call when enabled
```

### Exit gate

```text
doctor produces PASS/WARN/FAIL for every preflight area
UNKNOWN is not allowed for live run
geoblock BLOCKED/UNKNOWN cannot be bypassed
```

### Confidence

```text
0.80
```

---

# Phase 3 — Data and Math Edge

## Sprint 8 — RTDS/Chainlink reference + CEX tick stream

### Aim

Settlement-aligned reference and high-frequency volatility feed must be separated.

### Implement

```text
src/data/chainlink_reference.rs
src/data/cex_tick_stream.rs
src/data/reference_snapshot.rs
src/data/basis_monitor.rs
reference_snapshots repository
```

### Commands

```bash
pmx5m latency-probe --feeds
pmx5m shadow --data-only --windows 20
```

### Tests

```text
chainlink_reference_stale_rejects_trade
cex_tick_stale_rejects_trade
basis_bps_computed_correctly
basis_above_15bps_rejects_trade
basis_5_to_15bps_shrinks_probability_toward_half
reference_snapshot_persisted
rtds_disconnect_marks_feed_stale
chainlink_sparse_feed_not_used_for_volatility
```

### Realistic test requirement

Need real captured RTDS messages.

Exit requirement:

```text
At least 10 minutes of feed capture or 1000 ticks, whichever comes first
snapshot age metrics persisted
```

### Confidence

```text
0.76
```

---

## Sprint 9 — CEX realized volatility estimator and anti-fake-certainty stress

### Aim

Never create fake sigma from sparse Chainlink ticks.

### Implement

```text
src/data/cex_volatility.rs
src/strategy/normal_cdf.rs
src/strategy/threshold_model.rs
```

### Commands

```bash
pmx5m shadow --model-dry-run --windows 20
```

### Tests

```text
log_return_computation_correct
sigma_60s_180s_300s_correct_on_fixture
sigma_unit_mismatch_would_fail_known_fixture
doubling_tau_increases_uncertainty
annualized_sigma_rejected_unless_explicitly_converted
irregular_tick_spacing_computes_variance_per_second
sigma_used_max_formula_correct
sigma_floor_applied
chainlink_sparse_feed_does_not_create_sigma
low_sigma_triggers_stress_test
high_sigma_stress_must_keep_edge_positive
healthy_sigma_does_not_fail_because_stress_test_not_required
normal_cdf_known_values
zscore_probability_above_threshold
zscore_probability_below_threshold
p_model_never_uses_one_minus_ask
```

### Realistic test requirement

Volatility fixture must come from real CEX tick capture or archived RTDS/Binance stream, not random generated data.

### Exit gate

```text
model outputs p_up/p_down only when reference, tau, sigma_per_sqrt_second, and threshold are valid
```

### Confidence

```text
0.82
```

---

## Sprint 10 — Orderbook, VWAP, live fee, ambiguity-aware EV

### Aim

Edge must be computed from executable liquidity, live fees, and explicit settlement ambiguity haircut.

### Implement

```text
src/venue/orderbook.rs
src/strategy/vwap.rs
src/strategy/fee_model.rs
src/strategy/ev_model.rs
src/strategy/ambiguity_model.rs
book_snapshots table/repository
decisions table/repository
risk_gate_evaluations table/repository
```

### Commands

```bash
pmx5m shadow --ev-only --windows 50
```

### Tests

```text
orderbook_snapshot_parsed_correctly
vwap_sweeps_depth_correctly
vwap_rejects_insufficient_depth
expected_fill_ratio_below_90_rejects
slippage_above_1c_rejects
fee_model_uses_live_fd_r_not_hardcoded
fee_model_matches_fee_formula
ev_positive_only_after_fee_buffers
ev_includes_50_50_ambiguity_haircut
ev_changes_when_ambiguity_probability_changes
ambiguity_probability_mass_normalizes_to_one
refund_probability_mass_reduces_binary_win_loss_mass
basis_adjustment_has_no_directional_up_bias
resolved_50_50_payout_matches_pretrade_model_assumption
refund_probability_zero_by_default_but_explicit
ambiguity_haircut_cannot_be_negative
p_model_never_uses_one_minus_ask
risk_gate_evaluation_persists_first_failure
```

### Realistic test requirement

At least 50 live-readonly orderbook snapshots must be archived.

### Exit gate

Every decision row has full decomposition:

```text
p_model
p_ambiguous_50_50
expected_payout_side
vwap
fee
slippage
latency buffer
model buffer
settlement ambiguity buffer
net EV
reject reason
```

### Alpha Doctrine Overlay (Sprint 10)

Add to `decisions` table and EV model:

```text
- conflict_spread field: max(p_values) - min(p_values) across available modules
- confidence field: weighted average of module p_values
- strength field: average of module strengths
- reject reason SKIP_INTERNAL_CONFLICT when conflict_spread > max_conflict_spread
- reject reason SKIP_FEE_OR_EXECUTION_KILLS_EDGE when fee + slippage + latency + exit_cost >= raw_edge
- full EV decomposition must include: taker_fee, slippage, latency_haircut, ambiguity_haircut, tail_risk_haircut, exit_cost_haircut
```

Hard rule:

```text
Weighted average of contradictory module signals is forbidden.
SKIP_INTERNAL_CONFLICT is a pre-order filter, not a post-hoc label.
```

### Confidence

```text
0.84
```

---

## Sprint 11 — Adverse selection, latency buffer, tick-size-change guard

### Aim

The bot must not blindly hit stale top-of-book liquidity or use obsolete tick sizes.

### Implement

```text
src/execution/adverse_selection.rs
src/execution/book_momentum.rs
src/execution/latency_probe.rs
src/venue/tick_size_guard.rs
src/strategy/decision.rs
tick_size_events table/repository
```

### Commands

```bash
pmx5m latency-probe
pmx5m shadow --adverse-selection --windows 50
```

### Tests

```text
best_ask_age_above_limit_rejects_trade
cancel_rate_spike_rejects_trade
spread_widening_rejects_trade
depth_drop_rejects_trade
mid_price_against_side_rejects
book_update_gap_rejects
book_stability_score_required
late_window_requires_higher_edge
latency_buffer_increases_with_p95_rtt
latency_buffer_increases_with_ws_gap
tick_size_change_forces_market_info_refresh
stale_tick_size_blocks_order
price_rounding_after_tick_change_preserves_ev_threshold
tick_size_change_for_opposite_token_still_refreshes_market_info
order_rejected_if_tick_size_refresh_fails
tick_size_event_persisted_and_blocks_stale_order
```

### Realistic test requirement

Must replay at least one volatile real orderbook segment.

Calm synthetic book is insufficient.

### Exit gate

```text
decision journal shows adverse-selection, latency, and tick-size guard metrics for every candidate
```

### Alpha Doctrine Overlay (Sprint 11)

Add feed quality gates:

```text
- discard first orderbook snapshot per window (cold feed guard)
- jitter tracking: record orderbook_update_gap_ms and flag jitter spikes
- stale tick guard: reject if best_ask_age_ms > 750 or orderbook_update_gap_ms > 500
- FAK fillability estimate must use only ticks that have survived the first-snapshot discard
- tick-size-change enforcement: any tick_size_change event invalidates current snapshot;
  must refresh getClobMarketInfo and discard stale depth estimates
```

Hard rule:

```text
Adverse selection filter operates on observed real data, never synthetic calm-book fixtures alone.
```

### Confidence

```text
0.74
```

---

# Phase 4 — Risk Before Execution

## Sprint 12 — Risk gate engine, duplicate guard, capital limits

### Aim

The full risk gate sequence becomes deterministic and auditable.

### Implement

```text
src/risk/gate_engine.rs
src/risk/capital_limits.rs
src/risk/stale_guard.rs
src/risk/duplicate_guard.rs
src/risk/loss_limit.rs
src/risk/exposure_limit.rs
src/risk/directional_exposure.rs
```

### Commands

```bash
pmx5m shadow --risk-explain --windows 50
```

### Tests

```text
risk_gate_order_first_failure_wins
stop_trading_is_first_gate
allow_real_orders_false_blocks_run
geoblock_blocked_blocks_before_market_logic
geoblock_unknown_blocks_live_orders
fee_schema_conflict_blocks_before_ev
tick_size_stale_blocks_before_order_build
duplicate_window_blocks_second_order
daily_loss_cap_blocks_order
unresolved_exposure_blocks_order
net_directional_exposure_blocks_same_side_stack
gross_btc_exposure_blocks_trade
same_side_consecutive_positions_require_double_edge
max_orders_per_day_blocks_order
live_canary_day_1_cap_blocks_order
unknown_order_blocks_trade
ambiguous_resolution_blocks_trade
every_gate_has_positive_negative_and_persisted_reason
```

### Realistic test requirement

Every risk gate must have:

```text
1. positive test
2. negative test
3. persisted reject reason
```

### Exit gate

```text
risk report can explain exactly why each rejected trade was rejected
```

### Alpha Doctrine Overlay (Sprint 12)

Implement typed `RiskGateVerdict` enum (see pdr.md §35):

```text
- RiskGateVerdict::Allow is the ONLY path to order placement
- Every other variant blocks placement at the gate engine level
- Writing a tracing/log warning is not enforcement; verdict must be returned as a typed value
- risk_gate_evaluations row must persist the typed verdict, not only a string reason
- geoblock block/unknown must produce BlockGeography or equivalent — never downgraded to a warning
- unknown order state must produce BlockUnknownOrderState — new orders blocked until reconciled
```

Hard rule:

```text
A risk gate that returns a log line instead of a blocking verdict is a fake gate.
```

### Confidence

```text
0.88
```

---

## Sprint 13 — Sizing, dust, exposure accounting

### Aim

Canary size stays small; dynamic sizing cannot accidentally activate.

### Implement

```text
src/strategy/sizing.rs
src/risk/dust_limit.rs
src/state/dust_positions.rs
dust_positions table/repository
directional exposure fields/repository
```

### Commands

```bash
pmx5m shadow --sizing-explain --windows 50
```

### Tests

```text
fixed_canary_forced_before_100_settled_fills
edge_scaled_sizing_respects_max_multiplier
kelly_lite_negative_fraction_blocks_trade
kelly_lite_size_capped_by_daily_loss_budget
order_size_never_below_mos
dust_position_classified_correctly
dust_not_sold_below_min_size
dust_exposure_limit_halts
prob_weighted_exposure_reported_correctly
dynamic_sizing_impossible_without_calibration_gate
```

### Realistic test requirement

Must include partial-fill scenarios below minimum sellable size.

Full-fill-only tests do not pass.

### Exit gate

```text
dynamic sizing impossible unless calibration gate is truly satisfied
```

### Confidence

```text
0.86
```

---

# Phase 5 — Execution, Reconciliation, Settlement

## Sprint 14 — FAK executor, response classification, order lifecycle, timeout reconciler

### Aim

Canary live submission path exists, but every ambiguous order state is killed or reconciled.

### Implement

```text
src/execution/order_builder.rs
src/execution/fak_executor.rs
src/execution/timeout_reconciler.rs
src/execution/lifecycle.rs
src/execution/response_classifier.rs
src/venue/orders.rs
src/venue/trades.rs
src/venue/positions.rs
orders table/repository
fills table/repository
order_reconciliation_attempts table/repository
```

### Commands

```bash
pmx5m run --profile canary --dry-run-submit
```

### Tests

```text
fak_order_builds_with_tick_size
limit_price_rounded_to_tick
fak_partial_fill_recorded
fak_unmatched_recorded
fak_full_fill_recorded
known_fak_no_match_400_classified_as_terminal_no_fill
generic_400_not_classified_as_no_fill
market_not_ready_400_skips_window
fak_no_match_body_signature_change_blocks_classification
ack_rejected_persists_body_hash
timeout_unknown_enters_reconciliation
timeout_unknown_reconciled_no_fill
timeout_unknown_reconciled_fill
timeout_unknown_unreconciled_halts
submit_429_ambiguous_enters_reconciliation
order_submit_429_enters_reconciliation_if_ambiguous
no_retry_after_timeout_until_reconciled
one_order_per_window_enforced
order_reconciliation_attempts_written_on_timeout
state_transition_written_for_every_order_state_change
```

### Realistic test requirement

FAK semantics must be modeled exactly:

```text
FAK fills available immediate liquidity and cancels the remainder.
Known no-match is terminal no-fill only if response body matches known signature.
Generic 400 is never no-fill.
```

### Exit gate

```text
No submitted order can remain outside known terminal state unless engine HALTED
```

### Alpha Doctrine Overlay (Sprint 14)

Implement Order Truth Doctrine (see pdr.md §34):

```text
- OrderTruthState enum required: Submitted, Acked, PartiallyFilled, Filled, Cancelled,
  Rejected, Expired, UnknownTimeout, ReconciledNoFill, ReconciledFill
- PositionTruthState enum required: NoPosition, Open, PartiallyOpen, Closing, Closed,
  SettledWin, SettledLoss, SettledTieOrRefund, UnknownRequiresReconciliation
- Timeout → UnknownTimeout: do not count win-rate, do not count PnL,
  do not open internal position, trigger reconciliation, block new orders until resolved
- Generic 400 must never be reclassified as no-fill
- External fill verification is required before any position is opened internally
- If bot cannot prove fill externally, position state must remain UnknownRequiresReconciliation
```

Hard rule:

```text
Submitted ≠ Filled. Acked ≠ Filled. Timeout ≠ Filled.
No internal position may open before external fill proof exists.
```

### Confidence

```text
0.78
```

---

## Sprint 15 — PnL ledger, unrealized/realized separation, wallet reconciliation

### Aim

The bot may lose money, but it must know exactly where the money went.

### Implement

```text
src/settlement/resolution_watcher.rs
src/settlement/outcome_parser.rs
src/settlement/refund_classifier.rs
src/reporting/reconciliation_report.rs
pnl_ledger table/repository
non_trading_ledger_events table/repository
wallet_snapshots integration
```

### Commands

```bash
pmx5m reconcile --today
pmx5m export-ledger --date YYYY-MM-DD
```

### Tests

```text
partial_fill_pnl_correct
resolved_win_pnl_correct
resolved_loss_pnl_correct
unknown_50_50_resolution_pays_half_per_share
resolved_50_50_pnl_not_forced_to_zero
admin_refund_pnl_uses_observed_refund_amount
unresolved_position_never_realized_pnl
manual_wallet_delta_excluded_from_trading_pnl
wallet_reconciliation_drift_halts
reconciliation_tolerance_formula_correct
resolved_50_50_payout_matches_pretrade_model_assumption
```

### Realistic test requirement

Each PnL test must include:

```text
1. fill row
2. fee row
3. position/settlement event
4. wallet delta or simulated wallet delta
```

### Exit gate

Ledger can explain every cent:

```text
trade value
fee
gas if any
payout
realized PnL
unrealized PnL
reconciliation diff
```

### Alpha Doctrine Overlay (Sprint 15)

Implement externally reconciled PnL doctrine (see pdr.md §34):

```text
- PnL is realized only after one of: official resolution, 50/50 outcome, observed refund, or redemption completed
- Unresolved positions must never appear as realized PnL in any report or ledger row
- Balance/position mismatch (ledger_pnl vs trading_wallet_delta outside tolerance) means
  PnL is unknown — halt new trading, write RECONCILIATION_DRIFT
- Manual wallet delta must be explicitly classified before inclusion or exclusion from trading PnL
- If the bot cannot reconcile balance and position, PnL is unknown — it must not be estimated
```

Hard rule:

```text
Internal counter ≠ PnL truth.
Ledger realized PnL requires external settlement evidence or redemption proof.
```

### Confidence

```text
0.84
```

---

## Sprint 16 — Redemption, gas-aware state, panic command, daily report

### Aim

Complete the operator loop: halt, cancel, report, redemption/gas state, monetization reporting.

### Implement

```text
src/settlement/redemption_status.rs
src/settlement/redemption_executor.rs
src/reporting/daily_report.rs
src/reporting/monetization_report.rs
src/reporting/csv_export.rs
panic command full implementation
```

### Commands

```bash
pmx5m panic
pmx5m report --today --format csv
pmx5m report --today --format markdown
```

### Tests

```text
panic_writes_stop_trading_before_cancel_attempt
panic_cancels_open_orders_when_auth_available
panic_flushes_journal
panic_handles_cancel_success
panic_handles_cancel_fail
panic_handles_auth_missing
panic_handles_already_halted
gas_insufficient_blocks_redemption_not_trading_pnl
redemption_blocked_gas_state_persisted
redeemed_value_updates_ledger
daily_report_contains_realized_unrealized_dust_exposure_fees_gas_reconciliation
csv_report_schema_stable
report_never_accesses_private_key
```

### Realistic test requirement

`panic` must be tested with:

```text
cancel-success
cancel-fail
auth-missing
already-halted
```

### Exit gate

```text
Operator can stop engine, inspect ledger, and export report without private-key read
```

### Alpha Doctrine Overlay (Sprint 16)

Enforce order truth preservation and report integrity:

```text
- panic command must flush and persist all open order states before halting;
  no order may be abandoned in an unknown state during panic
- panic must write STOP_TRADING before attempting any cancel; halt is unconditional
- daily report must include: risk verdicts for all rejected decisions (typed verdict, not only reason string),
  reconciliation evidence (diff, tolerance, classification), and order-truth summary
  (how many orders reached each terminal state)
- report command must not access private key under any code path
- no report may present unrealized PnL as realized
```

Hard rule:

```text
Panic preserves order truth. It does not erase it.
A report that omits reconciliation evidence is incomplete.
```

### Confidence

```text
0.82
```

---

# Phase 6 — Real Falsification

## Sprint 17 — 100-window shadow run

### Aim

Stop building infrastructure and falsify the edge using real read-only market evidence.

### Run

```bash
pmx5m shadow --windows 100
```

### Required artifacts

```text
shadow_run_id
100+ valid scored windows or precise reason why not
decision_journal.csv
market_windows.csv
reference_snapshots.csv
book_snapshots.csv
fee_snapshots.csv
tick_size_events.csv
risk_gate_evaluations.csv
decisions.csv
shadow_report.md
brier_score_report.md
hypothetical_ev_report.md
reject_reason_histogram.csv
```

### Tests

```text
shadow_run_requires_real_market_info
shadow_run_requires_rules_hash
shadow_run_requires_reference_snapshot
shadow_run_requires_book_snapshot
shadow_run_requires_fee_snapshot
shadow_run_reject_reason_never_empty
shadow_run_blocks_geoblock_only_for_live_not_readonly
brier_score_computed_against_later_outcome
hypothetical_ev_uses_fee_buffers_and_ambiguity_haircut
hypothetical_ev_uses_sigma_per_sqrt_second
tick_size_events_explain_stale_tick_rejections
```

### Pass gate

```text
>= 100 scored windows
market-rule extraction failure < 10%
reference stale rejection explainable
zero UNKNOWN reject reasons
hypothetical EV report generated
Brier score computed when outcomes available
fee schema available for accepted candidates
sigma unit explicitly reported
```

### Fail gate

```text
cannot collect 100 valid windows
market rules unstable
fee/min-size/tick-size missing often
fee schema conflict frequent
reference or book data too stale
model worse than market baseline with no compensating execution signal
reject reasons include UNKNOWN
```

### Alpha Doctrine Overlay (Sprint 17)

Shadow run must include conflict and regime evidence (see pdr.md §36–38):

```text
- conflict_skip_rate: fraction of candidates skipped due to SKIP_INTERNAL_CONFLICT
- regime_buckets.csv: seconds_to_expiry bucket × side × hour_utc × weekday/weekend
  with WR, net PnL, fee paid, slippage, fill rate, no-fill rate per bucket
- fee_adjusted_ev_report.csv: every decision shows raw edge and fee+slippage+latency-adjusted EV
- reject_reason_histogram.csv: count of each reject reason code including conflict skips
- no_fill_assumptions.md: document what FAK no-fill rate was observed and what was assumed
- execution_quality_metrics.csv: fill rate, partial fill rate, slippage vs estimate, latency profile
```

Hard rule:

```text
Shadow run must produce regime evidence and conflict-skip evidence.
A shadow run that only reports WR without fee-adjusted EV is incomplete.
```

### Confidence

```text
0.70
```

---

## Sprint 18 — Canary live orders + settlement/reconciliation/monetization verdict

### Aim

Final decision: real product or research graveyard.

### Run

```bash
pmx5m doctor
pmx5m run --profile canary
pmx5m reconcile --today
pmx5m report --today --format markdown
```

### Live constraints

```text
max_order_usd = 5
max_orders_day_1 = 10
max_live_canary_orders_before_manual_review = 10
max_daily_loss_usd = 25
max_open_unresolved_usd = 25
FAK only
one order per window
no retry after timeout
no top-up after partial
dynamic sizing disabled

If geoblock returns blocked=true for the operator environment:
  do not attempt live canary
  do not suggest VPN/proxy/workaround
  write monetization_verdict.md with verdict = BLOCKED or KILL/PIVOT
  technical operational PASS may still be granted if all non-live components pass
```

### Required artifacts

```text
doctor_report.md
live_run_journal.csv
orders.csv
fills.csv
pnl_ledger.csv
dust_report.csv
exposure_report.csv
fee_snapshots.csv
tick_size_events.csv
state_transitions.csv
risk_gate_evaluations.csv
order_reconciliation_attempts.csv
reconciliation_report.md
monetization_verdict.md
```

### Tests

```text
live_order_requires_doctor_pass
live_order_requires_allow_real_orders_true
live_order_requires_stop_trading_absent
live_order_requires_geoblock_allowed
live_order_requires_fee_schema_valid
live_order_requires_tick_size_fresh
live_order_requires_max_orders_day_1_not_exceeded
live_order_requires_all_risk_gates_passed
every_submitted_order_terminal_or_halted
every_fill_in_ledger
every_unresolved_position_not_realized
settlement_classified_when_available
reconciliation_diff_within_tolerance
generic_400_not_classified_as_no_fill_in_live_path
known_fak_no_match_terminal_no_fill_in_live_path
```

### Continue verdict

`CONTINUE` only if:

```text
zero unknown orders
zero reconciliation drift
zero secret leakage
zero unresolved realized PnL
geoblock clean
time sync clean
fee schema clean
probability normalization clean
basis adjustment clean
tick-size-change guard clean
fill accounting clean
settlement classification works
realized PnL positive or near-flat OR shadow EV remains positive with clean execution evidence
```

### Blocked verdict

`BLOCKED` if:

```text
geoblock blocks live trading for the operator
geoblock status is unknown
geoblock endpoint cannot be checked before live order submission
```

Technical build may still receive an operational PASS if all non-live components work, but monetization is blocked for the operator.

### Kill verdict

`KILL` if:

```text
order ambiguity appears
reconciliation drift appears
geoblock blocks live trading and product cannot proceed for this operator
market rules cannot be reliably parsed
fee-adjusted edge disappears
fee schema conflicts block operation
tick-size-change events cause repeated stale-order blocks
fill rate < 20% after 20 attempts
repeated 400/401/403/429 errors block operation
settlement ambiguity blocks realized PnL
generic 400/no-fill classifier is unsafe
```

### Final monetization verdict file

`monetization_verdict.md` must include:

```text
verdict: CONTINUE | BLOCKED | KILL | PIVOT
operational verdict
monetization verdict
geoblock status
order-state cleanliness
reconciliation status
realized PnL
unrealized PnL
fees
gas
dust exposure
unknown order count
settlement classification status
shadow EV summary
live execution summary
top 5 failure risks
next recommendation
```

### Alpha Doctrine Overlay (Sprint 18)

Monetization verdict must use externally reconciled net PnL, not win-rate alone (see pdr.md §39):

```text
- monetization_verdict.md must include externally reconciled net PnL as the primary metric
- win-rate is a supporting diagnostic only; it must not be used as the sole CONTINUE/KILL criterion
- verdict inputs must include: fees, slippage, latency, no-fill rate, exit cost,
  settlement/refund classification, order-state cleanliness, regime evidence
- if any orders remain in UnknownTimeout or UnknownRequiresReconciliation, PnL is unknown;
  CONTINUE verdict is blocked until reconciled
- regime bucket evidence from Sprint 17 must be cited in the verdict
- dynamic sizing must remain disabled; verdict on sizing upgrade requires >= 100 settled fills
  with positive fee-adjusted PnL by regime
```

Hard rule:

```text
Win-rate ≠ monetization.
CONTINUE requires externally reconciled net PnL evidence, not a winning ratio.
```

### Confidence

```text
0.62 for monetization verdict
0.82 for operational verdict
```

---

## 10. Final Definition of Done

After Sprint 18, PMX-5M is complete for v1.0 if:

```text
1. CLOB V2 read/write path works
2. BTC 5m market discovery works
3. market-level fee/min-size/tick-size are read and persisted
4. fee schema conflicts reject trades
5. tick-size-change events are guarded
6. Chainlink/RTDS + CEX volatility snapshot works
7. sigma is handled in per-sqrt-second units
8. CL-ZScore model computes ambiguity-aware executable VWAP EV
9. risk gates decide deterministically before trade
10. FAK order can be sent with tiny live canary size when allowed
11. partial fill / no fill / timeout state machine works
12. known FAK no-match and generic 400 are separated
13. settlement and refund/50-50 ambiguity do not corrupt PnL
14. wallet reconciliation drift is detected
15. daily report gives clear monetization verdict
16. SPRINT_CURSOR.md proves Sprint 18 closed without unscheduled sprint expansion
```

The product is allowed to lose money.

It is not allowed to lose track of order state, money, geography, time, fees, or settlement.

---

## 11. Critical Build Risks

```text
1. Market rule extraction may be weak; Sprint 5–6 must close before strategy.
2. SDK/raw endpoint mismatch must be caught in Sprint 4, not execution.
3. Geoblock may prevent live canary for the operator.
4. Reference price / volatility quality may create fake certainty; Sprint 8–9 must use real capture artifacts.
5. Fee schema or tick size drift can silently break order validity; Sprint 6 and 11 must guard this.
6. Timeout reconciliation is a product-killer if incomplete; Sprint 14 is one of the hardest sprints.
7. PnL ledger mistakes make monetization verdict worthless; Sprint 15–18 must be strict.
8. Dynamic sizing must remain disabled until calibration; no exceptions.
```

---

## 12. Confidence and Caveats

### Confidence

```text
Sprint structure confidence: 0.91
Operational build feasibility confidence: 0.80
Test realism confidence if enforced exactly: 0.86
18-sprint completion confidence: 0.74
Live monetization confidence before canary evidence: 0.42
Overall sprint contract confidence: 0.87
```

### Key caveats

```text
This plan builds a product; it does not guarantee profit.
Geoblock can block live monetization.
API/SDK changes can force sprint repetition.
Sprint numbers do not advance when blocked.
Sprint 17–18 are the only valid edge verdict phases.
Dynamic sizing is not part of v1.0 live canary.
```
