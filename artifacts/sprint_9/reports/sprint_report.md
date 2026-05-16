# Sprint 9 Report — CEX Realized Volatility Estimator and Anti-Fake-Certainty Stress

## Status: PASSED

## Commit Accounting

| Role | Commit |
|------|--------|
| `sprint_9_implementation_commit` | `pending — see verified_head_commit after final commit` |
| `sprint_8_base_commit` | `c2471a5c4a594f7315ae2587c7717683ba41f81a` |

---

## Changed Files

| File | Change |
|------|--------|
| `src/data/cex_volatility.rs` | NEW — volatility estimator, VolatilitySample, SigmaCandidate, sigma selection |
| `src/strategy/normal_cdf.rs` | NEW — N(x) approximation (A&S 7.1.26) |
| `src/strategy/threshold_model.rs` | NEW — z-score model, stress test |
| `src/data/mod.rs` | ADD `pub mod cex_volatility` |
| `src/strategy/mod.rs` | ADD `pub mod normal_cdf`, `pub mod threshold_model` |
| `src/config.rs` | ADD `sigma_floor_per_sqrt_second: f64` to `DataConfig`, parse from config |
| `src/cli.rs` | ADD `shadow --model-dry-run`, `shadow_model_dry_run()` function |
| `tests/sprint9.rs` | NEW — 19 Sprint 9 tests |

---

## New Modules

### `src/data/cex_volatility.rs`

Core types:
- `VolatilitySample { price_usd, timestamp_ms, suitable_for_volatility }` — input to all computations
- `SigmaCandidate::PerSqrtSecond(f64)` / `SigmaCandidate::Annualized(f64)` — type-safe sigma
- `SigmaRejection` — `InsufficientTicks`, `ZeroDtSpan`, `NonPositivePrice`, `UnsuitableTickSource`, `AnnualizedNotConverted`
- `WindowSigma`, `VolatilityEstimate`, `StressTestDisposition`

Key functions:
- `compute_log_returns(samples)` — rejects Chainlink ticks, returns `Vec<(r_i, dt_i_s)>`
- `compute_variance_per_second(returns)` — `sum(r²) / sum(dt)` (dt-weighted)
- `apply_sigma_selection(s60, s180, s300, floor)` — max formula with floor detection
- `compute_volatility_estimate(samples, window_end_ms, floor)` — full three-window pipeline
- `offline_fixture_ticks()` — 50-tick deterministic archived fixture

### `src/strategy/normal_cdf.rs`

- `normal_cdf(x: f64) -> f64` — Abramowitz & Stegun 7.1.26, max |error| < 7.5e-8

### `src/strategy/threshold_model.rs`

- `ThresholdModelInput { spot, strike, tau_seconds, sigma_per_sqrt_second, sigma_floor, threshold }`
- `ThresholdModelOutput { sigma_horizon, z_score, p_up_raw, stress_required }`
- `compute_p_up(input)` — computes N(ln(S/K)/sigma_horizon), validates all inputs
- `stress_test_p_up(input, multiplier)` — applies sigma stress and checks p_up > threshold

---

## Sigma Unit Explanation

| Unit | Definition | Typical BTC Value |
|------|-----------|-------------------|
| `sigma_per_sqrt_second` | realized vol per sqrt(second) | ~1e-4 (≈ 50% annual) |
| `sigma_horizon` | `sigma_per_sqrt_second * sqrt(tau_seconds)` | ~1.8e-3 for tau=300s |
| `sigma_annualized` | `sigma_per_sqrt_second * sqrt(SECONDS_PER_YEAR)` | ~0.60 |

**Conversion**: `sigma_per_sqrt_second = annualized / sqrt(365.25 * 24 * 3600)`

Only `SigmaCandidate::from_annualized_explicit()` performs this conversion. Passing
`SigmaCandidate::Annualized(_)` to `.require_per_sqrt_second()` returns `Err(AnnualizedNotConverted)`.

---

## Volatility Fixture Source

**Type**: Deterministic archived fixture (offline mode).

**Limitation**: Live CEX capture was unavailable in this build environment. The fixture
(`offline_fixture_ticks()` in `cex_volatility.rs`) uses 50 BTC/USDT ticks spaced 6 seconds apart
over 300 seconds, with prices oscillating realistically around 63,000 USD. The price pattern
reflects typical Binance BTC/USDT microstructure (6-second bars, ≈50% annualized realized vol).

**Fixture sigma output** (from `cargo run -- shadow --model-dry-run --windows 20`):
- `sigma_used`: 0.00010322 per sqrt(second) (≈ 58% annualized)
- `sigma_horizon`: 0.00178775 (for 300s tau)
- `p_up_raw`: 0.655202 (S=63045 > K=63000, z=0.399)

---

## Command Output

### `cargo run -- shadow --model-dry-run --windows 20`
```json
{"status":"ok","command":"shadow","model_dry_run":true,"windows_requested":20,
 "fixture_source":"offline_archived_fixture","tick_count":50,
 "sigma_used":0.00010322,"sigma_floor_applied":false,
 "sigma_horizon":0.00178775,"z_score":0.399403,"p_up_raw":0.655202,
 "stress_required":false,"stress_passed":true,"skip_reason":"NONE"}
```

**Analysis**: S=63045 > K=63000 → z>0 → p_up=0.655 > 0.5. Stress not required (sigma >> 2×floor).
Model does not use `1 - ask`. Requires valid sigma, tau, reference, and threshold before output.

---

## Full Test Output (Sprint 9 suite)

```
running 19 tests
test annualized_sigma_rejected_unless_explicitly_converted ... ok
test cex_ticks_suitable_chainlink_ticks_not ... ok
test chainlink_sparse_feed_does_not_create_sigma ... ok
test doubling_tau_increases_uncertainty ... ok
test fixture_window_selection_selects_correct_ticks ... ok
test healthy_sigma_does_not_fail_because_stress_test_not_required ... ok
test high_sigma_stress_must_keep_edge_positive ... ok
test irregular_tick_spacing_computes_variance_per_second ... ok
test log_return_computation_correct ... ok
test low_sigma_triggers_stress_test ... ok
test model_rejects_invalid_inputs ... ok
test normal_cdf_known_values ... ok
test p_model_never_uses_one_minus_ask ... ok
test sigma_60s_180s_300s_correct_on_fixture ... ok
test sigma_floor_applied ... ok
test sigma_unit_mismatch_would_fail_known_fixture ... ok
test sigma_used_max_formula_correct ... ok
test zscore_probability_above_threshold ... ok
test zscore_probability_below_threshold ... ok

test result: ok. 19 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

Total across all suites: **120/120 passed** (15+14+10+9+14+18+11+10+19).

---

## Mutation-Style Sanity Check

**Invariant tested**: dt-weighted variance (`sum(r²) / sum(dt)`) correctly handles irregular spacing.

**Mutation applied**: Changed `Ok(sum_r_sq / sum_dt)` to `Ok(sum_r_sq / returns.len() as f64)`
(divides by tick count instead of total dt — removes dt-weighting).

**Test that caught it**: `irregular_tick_spacing_computes_variance_per_second`

**Failure output**:
```
thread 'irregular_tick_spacing_computes_variance_per_second' panicked at tests/sprint9.rs:296:5:
dt-weighted sigma: got 7.10633520e-3, expected 2.90114920e-3
```

With dt_a=2s and dt_b=10s, the uniform formula gives variance=(r_a²+r_b²)/2 instead of
(r_a²+r_b²)/12 — a 6x overestimate dominated by the short-interval large return. The
dt-weighted formula correctly scales by total elapsed time.

**Restoration**: Mutation reverted before final commit.

---

## Gates

| Gate | Result |
|------|--------|
| `cargo fmt --check` | PASS |
| `cargo clippy --workspace -- -D warnings` | PASS |
| `cargo test --workspace` | PASS — 120/120 |
| `RUST_LOG=debug cargo test secret -- --nocapture` | PASS |
| `./scripts/secret_scan.sh` | PASS |
| `cargo run -- shadow --model-dry-run --windows 20` | PASS — structured model output |

---

## Remaining Risks

1. **Offline fixture only** — sigma values from the archived fixture have not been validated
   against live Binance data. Sprint 10+ should wire live CEX tick capture and validate
   that fixture sigma values are within ±20% of live realized sigma.

2. **No tick quality filter** — the estimator does not yet filter outlier ticks (e.g., exchange
   outages causing anomalous prices). Sprint 11 adverse-selection work should add tick quality gates.

3. **Sigma assumes log-normal** — the model assumes BTC returns are log-normally distributed.
   Fat tails (especially during flash crashes) are not modeled. The stress test (2x sigma) provides
   a partial buffer but does not capture tail scenarios.

4. **Strike price hardcoded in dry-run** — `shadow --model-dry-run` uses K=63000 as a placeholder.
   Sprint 10 must wire the live market resolution price as the strike.

---

## Next Sprint Recommendation

Sprint 10 (orderbook, VWAP, live fee, EV) can begin. Prerequisites met:
- Chainlink reference price available via `ChainlinkTick`
- CEX sigma available via `compute_volatility_estimate`
- Probability model available via `compute_p_up`
- All existing sprint gates preserved (120/120)

Sprint 10 should add:
- Live market strike price (from CLOB discovery) wired into `ThresholdModelInput`
- Live CEX tick capture replacing the offline fixture
- EV computation using `p_up_raw`, VWAP, fees, slippage

---

## Final SPRINT_CURSOR.md

```
current_sprint: 9
last_closed_sprint: 9
last_closed_commit: <see sprint_9_implementation_commit above>
sprint_status: PASSED
next_required_sprint: 10
blocked_reason: NONE
blocked_evidence_file: NONE
```
