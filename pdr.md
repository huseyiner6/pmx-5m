# PMX-5M Strict Live Execution PDR v1.0

**Product:** PMX-5M  
**Purpose:** Small-capital, live Polymarket BTC 5-minute Up/Down quant execution engine  
**Primary language:** Rust  
**Target venue:** Polymarket CLOB V2  
**Document status:** Clean build contract for a new agent with no prior project context  
**Last updated:** 2026-05-13  
**Canonical companion document:** `sprints.md`

---

## 0. How to Use This Document

This file is the complete current Product Definition Record for PMX-5M.

A new build agent must treat this document as the only current product contract.

```text
Use this file as the only product source.
Do not preserve deprecated architecture.
Do not implement legacy V1 logic.
Do not fill missing details from memory.
If this document and external venue behavior conflict, stop and write BLOCKED_WITH_EVIDENCE.md.
```

The companion file `sprints.md` defines the exact 18-sprint execution contract and the `SPRINT_CURSOR.md` progress lock. This PDR defines the final product behavior, invariants, architecture, and acceptance standard.

---

## 1. Executive Definition

PMX-5M is a live execution product. It is not a dashboard, analyzer, paper-trading app, research notebook, or generic market scanner.

The product discovers active Polymarket BTC 5-minute Up/Down CLOB markets, validates market rules and fees, estimates settlement probability, computes fee/slippage/latency/settlement-risk-adjusted expected value, sends real orders only when all gates pass, tracks partial fills, handles settlement including 50/50 and refund-like outcomes, reconciles wallet/accounting deltas, and halts when edge or operational safety is invalid.

The engine is allowed to make money and allowed to lose money.

The engine is not allowed to:
- trade with unknown fees,
- trade with stale reference data,
- trade with ambiguous market rules,
- trade from blocked geography,
- lose order-state certainty,
- leak secrets,
- corrupt PnL,
- count unresolved positions as realized PnL.

### Prime Directive

```text
Measured edge or death.
No infrastructure without falsification.
No live order without market rules, fee, time sync, geoblock, risk, and reconciliation.
No unresolved order ambiguity.
No realized PnL before official resolution or observed redemption/refund.
The engine may lose money. It may not lose track of money.
```

### Product Verdict Target

Build PMX-5M as a strict Rust execution engine with:

```text
CLOB V2 venue integration
pUSD collateral awareness
market-level fee/min-size/tick-size fetch
strict BTC 5m market discovery
Chainlink/RTDS settlement reference
CEX high-frequency volatility estimator
CL-ZScore threshold probability model
orderbook adverse-selection gate
dynamic latency buffer
ambiguity-aware EV model
FAK execution with partial-fill accounting
FAK no-match vs generic 400 classification
full order state machine
dust accounting
gas-aware redemption workflow
NTP + Polymarket server-time synchronization
geoblock hard block/kill verdict
tick-size-change guard
fee schema conflict guard
directional BTC exposure limits
Kelly-lite sizing only after calibration
wallet/PnL reconciliation
audit tables for every critical decision
kill-switch-first operational design
```

---

## 2. External Source of Truth

The implementation must use official venue data whenever available. Static assumptions are allowed only in tests and documented fixtures.

### Required official references

| Area | Source |
|---|---|
| CLOB V2 migration, pUSD, order changes, match-time fees | https://docs.polymarket.com/v2-migration |
| Fee formula and category baseline | https://docs.polymarket.com/trading/fees |
| Geoblock pre-order validation | https://docs.polymarket.com/api-reference/geoblock |
| CLOB market info: fee details, minimum order size, tick size | https://docs.polymarket.com/api-reference/markets/get-clob-market-info |
| Polymarket server time | https://docs.polymarket.com/api-reference/data/get-server-time |
| Order types: FOK, FAK, marketable limit semantics | https://docs.polymarket.com/trading/orders/create |
| Order lifecycle | https://docs.polymarket.com/concepts/order-lifecycle |
| Prices and orderbook mechanics | https://docs.polymarket.com/concepts/prices-orderbook |
| Trading orderbook and tick-size-change events | https://docs.polymarket.com/trading/orderbook |
| Resolution and Unknown/50-50 outcome | https://docs.polymarket.com/concepts/resolution |
| CLOB authentication | https://docs.polymarket.com/api-reference/authentication |
| RTDS crypto price streams | https://docs.polymarket.com/market-data/websocket/rtds |
| Error codes and known FAK no-match behavior | https://docs.polymarket.com/resources/error-codes |
| Builder fees | https://docs.polymarket.com/builders/fees |
| Chainlink heartbeat/deviation update model | https://docs.chain.link/data-feeds |
| Chainlink historical heartbeat/deviation explanation | https://docs.chain.link/data-feeds/historical-data |

### Hard source rule

```text
If a value is available from venue API, read it.
If a market-specific rule is available from market metadata, persist it.
If a value is unknown, reject the trade.
If official docs and live API disagree, live API wins for that market, but log DOC_LIVE_MISMATCH.
If live API fields required by this PDR are unavailable or renamed, stop and write BLOCKED_WITH_EVIDENCE.md.
```

---

## 3. Hard Invariants

These are non-negotiable.

```text
No V1 SDK.
No USDC.e collateral logic.
No hardcoded feeRate in production decision logic.
No order without getClobMarketInfo(condition_id).
No order below market minimum order size.
No order without market resolution rules.
No strategy may treat 1 - up_ask as p_up.
No Chainlink sparse tick volatility estimator.
No annualized sigma used directly in live probability math.
No live order from blocked geography.
No VPN/proxy/workaround logic.
No live order when geoblock status is unknown.
No live order when NTP/server-time skew is unsafe.
No live order if key manager is unhealthy.
No live order if pUSD balance is insufficient.
No redemption if native Polygon gas is insufficient.
No assumption of no-fill after timeout.
No generic 400 classified as no-fill.
No duplicate order attempt for the same window key.
No stale tick size after tick_size_change event.
No fee schema conflict ignored.
No unresolved position counted as realized PnL.
No manual wallet delta included in trading PnL unless classified.
No secret may appear in logs, reports, errors, panic payloads, or test output.
```

---

## 4. Runtime Commands

The final binary must expose:

```bash
pmx5m setup
pmx5m doctor
pmx5m latency-probe
pmx5m shadow --windows 100
pmx5m run --profile canary
pmx5m panic
pmx5m reconcile --today
pmx5m report --today --format csv
pmx5m report --today --format markdown
pmx5m export-ledger --date YYYY-MM-DD
```

### Command behavior

| Command | Live orders | Private key access | Purpose |
|---|---:|---:|---|
| `setup` | No | Yes | Create config, derive signer/funder info, create encrypted local state if enabled |
| `doctor` | No | Yes | Validate environment, wallet, auth, approvals, gas, geoblock, time sync, venue health |
| `latency-probe` | No | No | Measure REST/WS latency and choose deployment profile |
| `shadow` | No | No by default | Score markets without submitting orders |
| `run --profile canary` | Yes | Yes | Live trading with canary limits |
| `panic` | Cancel only | Yes if cancel auth required | Halt, cancel open orders, write STOP_TRADING, flush journal |
| `reconcile` | No | No unless wallet reads require auth | Compare ledger, positions, trades, wallet deltas |
| `report` | No | No | Produce CSV/markdown daily report |
| `export-ledger` | No | No | Export raw accounting state |

---

## 5. Technology Stack

### Rust baseline

```toml
[dependencies]
tokio = { version = "1", features = ["full"] }
rust_decimal = "1"
rust_decimal_macros = "1"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
sqlx = { version = "0.8", features = ["sqlite", "runtime-tokio-rustls", "macros", "chrono", "uuid", "rust_decimal"] }
chrono = { version = "0.4", features = ["serde"] }
uuid = { version = "1", features = ["v4", "serde"] }
tracing = "0.1"
tracing-subscriber = "0.3"
secrecy = "0.10"
zeroize = "1"
thiserror = "2"
anyhow = "1"
reqwest = { version = "0.12", features = ["json", "rustls-tls"] }
tokio-tungstenite = "0.26"
```

### Polymarket SDK

```toml
polymarket_client_sdk_v2 = "=0.6.0-canary.1"
```

If this exact SDK version changes before implementation, the build agent must update only after a live compatibility review and test fixture update.

### Numeric rule

```text
Use Decimal for money, shares, prices, fees, EV, exposure, and PnL.
Use f64 only for statistical math internals such as ln, sqrt, normal_cdf.
Convert f64 outputs back to Decimal with explicit precision and bounds checks.
No float math for money.
```

---

## 6. Configuration Contract

### `config.example.toml`

```toml
[mode]
profile = "canary"
allow_real_orders = false
enable_redemption = false
enable_dynamic_sizing = false

[venue]
clob_base_url = "https://clob.polymarket.com"
clob_ws_url = "wss://ws-subscriptions-clob.polymarket.com"
rtds_ws_url = "wss://ws-live-data.polymarket.com"
use_staging = false

[wallet]
key_mode = "env"
wallet_mode = "explicit"
signature_type = "EOA"
funder_address = ""
signer_address = ""
redact_logs = true

[market]
target_slug_prefix = "btc-updown-5m"
min_time_remaining_s = 60
max_time_remaining_s = 240
allow_late_window_if_edge_cents = 6.0
require_market_rules = true

[data]
primary_reference = "chainlink_rtds_btc_usd"
volatility_feed = "binance_btcusdt"
max_chainlink_age_ms = 2000
max_cex_tick_age_ms = 1000
max_basis_bps = 15
basis_mid_confidence_multiplier = 0.85
sigma_floor_per_sqrt_second = 0.000005

[latency]
max_median_rest_rtt_ms = 100
max_p95_rest_rtt_ms = 250
max_ws_gap_p95_ms = 750
max_decision_to_submit_ms = 250
max_submit_to_ack_ms = 500

[time]
max_server_offset_ms = 500
warn_server_offset_ms = 250
clock_sample_max_age_ms = 60000

[strategy]
min_edge_per_share = 0.03
min_expected_order_ev_usd = 0.03
target_edge_per_share = 0.05
base_latency_buffer = 0.005
model_error_buffer = 0.010
settlement_ambiguity_buffer = 0.001
default_ambiguous_50_50_probability = 0.001
default_refund_probability = 0.000
max_slippage = 0.01
min_expected_fill_ratio = 0.90
book_stability_min = 0.75

[execution]
order_type = "FAK"
one_order_per_window = true
no_top_up_after_partial = true
order_timeout_ms = 5000

[sizing]
base_order_usd = 5.00
max_order_usd = 5.00
max_edge_multiplier = 2.0
kelly_fraction_multiplier = 0.10
dynamic_sizing_min_settled_fills = 100

[risk]
max_daily_loss_usd = 25.00
max_open_unresolved_usd = 25.00
max_net_directional_exposure_usd = 10.00
max_gross_btc_exposure_usd = 25.00
max_same_side_consecutive_positions = 2
max_total_dust_exposure_usd = 5.00
max_dust_positions_per_day = 25
max_orders_per_day = 50
halt_on_unknown_order = true

[live_canary]
max_orders_day_1 = 10
max_live_canary_orders_before_manual_review = 10

[rate_limits]
public_rest_rps = 5
private_rest_rps = 2
burst_capacity = 5
max_read_retries = 2
max_order_retries = 0

[database]
path = "./pmx5m.sqlite"
wal = true
fsync_on_order_state_change = true
```

---

## 7. Venue Integration

### 7.1 CLOB V2 only

The venue layer must target CLOB V2. pUSD is the collateral token. V1 order structures, V1 SDKs, V1 signatures, USDC.e balance checks, and order-level fee fields are not allowed.

### 7.2 SDK-first rule

```text
Use polymarket_client_sdk_v2 for all supported auth, signing, order, and market operations.
Raw HTTP is allowed only when SDK coverage is missing.
All raw HTTP must live under src/venue/raw_endpoint.rs and be wrapped by typed interfaces.
All REST calls must pass through RateLimitedClient.
```

### 7.3 Required venue calls

```text
GET /time
GET /clob-markets/{condition_id}
GET orderbook / book endpoints
GET current positions / trades as needed
POST order
GET order by ID / trades for reconciliation
DELETE cancel order / cancel market orders
GET geoblock/auth eligibility endpoint
```

### 7.4 Market info requirement

Before every decision:

```text
clob_info = getClobMarketInfo(condition_id)
fee_rate_live = clob_info.fd.r or equivalent live fee field
fee_exponent = clob_info.fd.e if exposed
minimum_order_size = clob_info.mos
minimum_tick_size = clob_info.mts
```

If any required field is missing:

```text
NO_TRADE_MARKET_INFO_MISSING
```

### 7.5 Geoblock hard verdict

Before any live canary run:

```text
geoblock_status = geoblock_guard.check()
```

Allowed results:

```text
GEOBLOCK_ALLOWED
GEOBLOCK_BLOCKED
GEOBLOCK_UNKNOWN
GEOBLOCK_ENDPOINT_UNAVAILABLE
```

Rules:

```text
if GEOBLOCK_ALLOWED:
  continue preflight

if GEOBLOCK_BLOCKED:
  write STOP_TRADING
  block live canary
  verdict = BLOCKED_BY_OPERATOR_GEOGRAPHY
  no VPN/proxy/workaround logic allowed

if GEOBLOCK_UNKNOWN:
  block live canary
  verdict = BLOCKED_GEOBLOCK_UNKNOWN

if GEOBLOCK_ENDPOINT_UNAVAILABLE:
  block live canary unless cached allowed status is fresh and policy permits readonly-only continuation
```

Hard rule:

```text
Technical build may PASS while monetization verdict is BLOCKED/KILL for this operator if geoblock prevents live trading.

If geoblock returns blocked=true for the operator environment:
  do not attempt live canary
  do not suggest VPN/proxy/workaround
  write monetization_verdict.md with verdict = BLOCKED or KILL/PIVOT
  technical operational PASS may still be granted if all non-live components pass
```

### 7.6 Tick size change guard

The engine must subscribe to market WebSocket events for active token IDs.

If a `tick_size_change` event is observed for either token in the active window:

```text
mark token_tick_size_stale = true
persist old_tick_size
persist new_tick_size
persist event timestamp
```

Before order submission:

```text
if token_tick_size_stale == true:
  refresh getClobMarketInfo(condition_id)
  refresh token tick size if endpoint available
  recompute rounded limit_price
  recompute VWAP
  recompute fee
  recompute EV
  rerun all risk gates
```

If refresh fails:

```text
NO_TRADE_TICK_SIZE_STALE
```

Hard rule:

```text
No order may be submitted using a tick size older than the latest observed tick_size_change event.
```

### 7.7 Fee model input contract

Production fee model must use market-level live fee data.

```text
FeeModelInput {
  condition_id
  fee_schema_version
  fd_r
  fd_e
  fd_to
  tbf
  mbf
  fees_enabled
  fees_enabled_source
  builder_fee_bps
  builder_code_enabled
  source_payload_hash
  observed_at
}
```

Canary v1.0 defaults:

```text
builder_code_enabled = false
builder_fee_bps = 0
```

Fee authority order:

```text
1. If fd.r/fd.e/fd.to are present:
   use fd as the authoritative fee curve source.
   persist tbf and mbf for audit only.

2. If fd is missing but tbf is present:
   block production trading unless official SDK behavior or a captured venue fixture proves the exact conversion.
   reason = NO_TRADE_FEE_DETAILS_MISSING.

3. Do not compare fd.r directly against tbf or mbf unless a documented conversion exists.

4. Fee schema conflict means one of:
   - live API returns internally contradictory fee fields under a documented equivalence, OR
   - SDK-calculated estimated fee and locally calculated fee differ beyond tolerance using the same fd source.
```

`fees_enabled` source rule:

```text
Prefer market object feesEnabled when available.
Persist fees_enabled_source = MARKET_OBJECT | CLOB_INFO | SDK_DERIVED | UNKNOWN.

If fees_enabled is UNKNOWN and fd.r is present:
  allow fee calculation from fd
  persist FEES_ENABLED_UNKNOWN_WARN

If fees_enabled is UNKNOWN and fd.r is missing:
  NO_TRADE_FEE_SCHEMA_UNKNOWN
```

Fee rejection rules:

```text
if fee_details missing:
  NO_TRADE_FEE_DETAILS_MISSING

if fd_r missing and no documented alternative exists:
  NO_TRADE_FEE_RATE_MISSING

if documented fee equivalence conflicts beyond tolerance:
  NO_TRADE_FEE_SCHEMA_CONFLICT

if SDK fee estimate and local fee estimate differ beyond tolerance using the same fd source:
  NO_TRADE_FEE_SCHEMA_CONFLICT

if builder_code_enabled and builder_fee_bps missing:
  NO_TRADE_BUILDER_FEE_UNKNOWN
```

Hard rule:

```text
No hardcoded production fee rate.
No silent fallback to documented baseline fee.
Docs are fallback explanation only; live market info is decision source.
```

---

## 8. Authentication and Key Management

### 8.1 Auth model

The CLOB has L1 private-key signing and L2 API headers for authenticated trading endpoints. The implementation must treat both as secrets.

### 8.2 Supported key modes

```text
key_mode = env
key_mode = file_encrypted
key_mode = aws_kms
key_mode = hashicorp_vault
```

Canary default:

```text
env
```

Production preferred:

```text
aws_kms or hashicorp_vault
```

### 8.3 Wallet mode

```text
wallet_mode = explicit
signature_type = EOA | POLY_PROXY | POLY_1271
funder_address = configured explicitly
signer_address = configured explicitly
```

No silent inference is allowed.

If signer/funder/signature-type mismatch:

```text
DOCTOR_FAIL_WALLET_MISMATCH
```

### 8.4 Secret handling

```text
Private key must use SecretString or equivalent.
No Debug implementation may reveal secrets.
No error context may include raw private key, API secret, passphrase, or headers.
No panic payload may include config.
No report command may access private key.
No shadow command may access private key unless explicitly running authenticated shadow.
```

### 8.5 Redaction tests

CI must fail if logs contain:

```text
POLYMARKET_PRIVATE_KEY
POLY_SECRET
POLY_PASSPHRASE
0x + 64 hex chars
```

---

## 9. Time Authority

### 9.1 Clock principle

The bot must not trust local wall-clock time alone.

### 9.2 Clock sources

```text
1. Monotonic clock for durations
2. OS wall clock disciplined by NTP or chrony
3. Polymarket GET /time
4. HTTP Date header from CLOB responses
```

### 9.3 Startup requirements

`pmx5m doctor` fails if:

```text
NTP/chrony is not synchronized
abs(os_time - polymarket_server_time) > 250ms
abs(os_time - http_date_header_time) > 500ms
monotonic clock unavailable
```

### 9.4 Runtime rules

Every 60 seconds:

```text
fetch Polymarket server time
sample HTTP Date header
compute exchange_offset_ms
persist clock sample
```

Every order decision:

```text
exchange_now_ms = os_now_ms + median_recent_exchange_offset_ms
time_remaining_s = (market_end_time_ms - exchange_now_ms) / 1000
```

### 9.5 Hard gates

```text
if abs(exchange_offset_ms) > 500:
  HALT_CLOCK_DRIFT

if clock sample age > 60000ms:
  SKIP_WINDOW_CLOCK_STALE

if time_remaining_s < min_time_remaining_s:
  SKIP_WINDOW_CUTOFF
```

---

## 10. Market Discovery

### 10.1 Tradable market predicate

A market is tradable only if all pass:

```text
active == true
closed == false
archived == false
enableOrderBook == true
accepting_orders == true if exposed
condition_id present
question_id present if exposed
clob_token_ids length == 2
outcomes map to BTC Up/Down or Yes/No
title/slug/rules confirm BTC 5-minute Up/Down window
end_time present
resolution rules present
market info present
```

### 10.2 Window key

```text
window_key = sha256(
  condition_id
  + question_id
  + end_timestamp_ms
  + up_token_id
  + down_token_id
  + rules_hash
)
```

### 10.3 Token mapping

The engine must persist:

```text
up_token_id
down_token_id
up_outcome_label
down_outcome_label
token_mapping_confidence
```

If mapping is ambiguous:

```text
NO_TRADE_TOKEN_MAPPING_AMBIGUOUS
```

### 10.4 Market rule extraction

Persist:

```text
resolution_source_name
resolution_source_url
start_price_or_price_to_beat
window_start_time_ms
window_end_time_ms
up_condition
down_condition
tie_rule
unknown_or_50_50_rule
raw_rules_text
rules_hash
```

If threshold/start price is missing:

```text
NO_TRADE_THRESHOLD_MISSING
```

---

## 11. Market Data

### 11.1 Reference price

Use:

```text
S_chainlink = latest fresh Chainlink/RTDS BTC/USD reference
```

This is the settlement-aligned reference only if market rules confirm that Chainlink/RTDS is the relevant source.

If Chainlink reference is stale:

```text
NO_TRADE_REFERENCE_STALE
```

### 11.2 Volatility estimator

Volatility must not be estimated from sparse Chainlink settlement ticks alone.

Use high-frequency CEX ticks:

```text
S_cex = latest Binance/CEX BTC price
sigma_cex = realized volatility from CEX tick log returns
```

### 11.3 Basis monitor

```text
basis_bps = abs(S_cex - S_chainlink) / S_chainlink * 10000
```

Rules:

```text
basis_bps <= 5:
  no penalty

5 < basis_bps <= 15:
  apply probability confidence shrink toward 0.50
  basis_confidence_multiplier = 0.85 by default

basis_bps > 15:
  NO_TRADE_BASIS_TOO_WIDE
```

### 11.4 Volatility unit contract

All realized volatility estimators must output:

```text
sigma_per_sqrt_second
```

Tick log returns:

```text
r_i = ln(price_i / price_{i-1})
dt_i_seconds = timestamp_i - timestamp_i-1
```

Variance:

```text
variance_per_second = sum(r_i^2) / sum(dt_i_seconds)
sigma_per_sqrt_second = sqrt(variance_per_second)
```

Model horizon:

```text
sigma_horizon = sigma_per_sqrt_second * sqrt(tau_s)
```

Probability:

```text
z = ln(S_chainlink / K) / sigma_horizon
p_up_raw = normal_cdf(z)
```

Forbidden:

```text
annualized sigma used directly
per-window sigma used as per-second sigma
Chainlink sparse tick sigma
sigma without timestamp spacing
```

### 11.5 Volatility windows

Maintain realized volatility from CEX tick logs for:

```text
sigma_60s_per_sqrt_second
sigma_180s_per_sqrt_second
sigma_300s_per_sqrt_second
```

Use:

```text
sigma_used_per_sqrt_second = max(
  sigma_60s_per_sqrt_second,
  0.75 * sigma_180s_per_sqrt_second,
  0.50 * sigma_300s_per_sqrt_second,
  sigma_floor_per_sqrt_second
)
```

### 11.6 Anti-fake-certainty stress test

```text
if sigma_cex < sigma_floor_per_sqrt_second OR tick quality is weak:
  run low_sigma_model
  run high_sigma_model = max(sigma_cex, sigma_300s * 1.5)

  if edge remains positive under both:
    continue
  else:
    NO_TRADE_SIGMA_STRESS_FAIL

if sigma_cex >= sigma_floor_per_sqrt_second AND tick quality is strong:
  stress test is optional diagnostic only
  do not reject solely because stress test was not required
```

Hard rule:

```text
The stress test is a low-quality-data guard, not a mandatory rejection path for healthy volatility data.
```

---

## 12. Strategy Model

### 12.1 Model name

```text
CL-ZScore Threshold Model
```

### 12.2 Inputs

```text
S_chainlink
K = market threshold / start price / price-to-beat
tau_s = seconds to expiry using exchange-calibrated time
sigma_cex_per_sqrt_second
up_orderbook
down_orderbook
fee_rate_live
latency metrics
book stability metrics
settlement ambiguity assumptions
```

### 12.3 Probability

```text
sigma_horizon = sigma_cex_per_sqrt_second * sqrt(tau_s)
z = ln(S_chainlink / K) / sigma_horizon

p_up_raw = normal_cdf(z)

depth_imbalance =
  (down_ask_depth_1c - up_ask_depth_1c)
  /
  (down_ask_depth_1c + up_ask_depth_1c + 1e-9)

micro_adj = clamp(0.01 * depth_imbalance, -0.015, +0.015)

p_up_micro = clamp(p_up_raw + micro_adj, 0.01, 0.99)

if basis_bps <= 5:
  basis_confidence_multiplier = 1.00

if 5 < basis_bps <= 15:
  basis_confidence_multiplier = config.data.basis_mid_confidence_multiplier

if basis_bps > 15:
  NO_TRADE_BASIS_TOO_WIDE

p_up_binary = clamp(
  0.50 + (p_up_micro - 0.50) * basis_confidence_multiplier,
  0.01,
  0.99
)

p_down_binary = 1 - p_up_binary
```

### 12.4 Ambiguity-aware expected payout

Inputs:

```text
p_win_side
p_loss_side
p_ambiguous_50_50
p_refund
expected_refund_per_share
```

Default canary values before calibration:

```text
p_ambiguous_50_50 = 0.001
p_refund = 0.000
expected_refund_per_share = 0.00 unless observed/refund rule known
```

Normalization:

```text
binary_mass = 1.00 - p_ambiguous_50_50 - p_refund

Require:
  p_ambiguous_50_50 >= 0
  p_refund >= 0
  binary_mass >= 0

For UP side:
  p_win_side = p_up_binary * binary_mass
  p_loss_side = p_down_binary * binary_mass

For DOWN side:
  p_win_side = p_down_binary * binary_mass
  p_loss_side = p_up_binary * binary_mass

Require:
  abs(p_win_side + p_loss_side + p_ambiguous_50_50 + p_refund - 1.00) <= 1e-9
```

Forbidden:

```text
p_win_side = p_model_side while also adding p_ambiguous_50_50 or p_refund on top
probability mass greater than 1.00
negative ambiguity/refund probability
```

Expected payout:

```text
expected_payout_side =
  p_win_side * 1.00
  + p_ambiguous_50_50 * 0.50
  + p_refund * expected_refund_per_share
  + p_loss_side * 0.00
```

Net EV:

```text
net_ev_side_per_share =
  expected_payout_side
  - executable_vwap_price
  - fee_per_share
  - slippage_buffer
  - latency_buffer
  - model_error_buffer
  - settlement_ambiguity_buffer
```

Default:

```text
settlement_ambiguity_buffer = 0.001
```

Hard rule:

```text
Settlement ambiguity may be rare, but it cannot be invisible in EV.
```

### 12.5 Hard rejects

```text
K missing
tau_s outside allowed range
sigma unavailable
sigma unit ambiguous
Chainlink stale
CEX volatility stale
basis too wide
market rule ambiguous
book unstable
latency unsafe
fee schema conflict
tick size stale
settlement ambiguity parameters invalid
```

---

## 13. Orderbook and Adverse Selection

### 13.1 Book metrics

Track:

```text
best_ask_age_ms
best_bid_age_ms
book_lifetime_ms
cancel_rate_1s
replace_rate_1s
spread_widening_bps_1s
top_of_book_depth_delta_1s
mid_price_velocity_1s
orderbook_update_gap_ms
tick_size_event_seen
```

### 13.2 Book stability score

```text
book_stability_score =
  1.0
  - cancel_penalty
  - quote_age_penalty
  - spread_widen_penalty
  - depth_drop_penalty
```

Trade only if:

```text
book_stability_score >= 0.75
```

### 13.3 Adverse selection rejects

Reject if any pass:

```text
best_ask_age_ms > 750
cancel_rate_1s > configured threshold
top_of_book_depth_delta_1s < -50%
spread_widening_bps_1s > 100
mid_price moved against selected side in last 500ms
orderbook update gap > 500ms
tick_size_stale == true
```

### 13.4 Late-window rule

```text
Directional trades allowed when:
  60s <= time_remaining_s <= 240s

Trades with 45s <= time_remaining_s < 60s allowed only if:
  edge_per_share >= 0.06
  book_stability_score >= 0.90
  latency profile green
```

---

## 14. Fee, VWAP, and EV

### 14.1 Fee

```text
fee_per_share = fee_rate_live * executable_vwap_price * (1 - executable_vwap_price)
```

Pre-trade uses estimated fee from market info.

Ledger uses actual observed fee from fills if available.

### 14.2 VWAP

For a buy order:

```text
vwap_price = weighted_average_price_to_fill(order_usd, ask_book)
expected_fill_usd = min(order_usd, depth_available_until_limit)
expected_fill_ratio = expected_fill_usd / order_usd
slippage = vwap_price - best_ask
```

Reject if:

```text
expected_fill_ratio < 0.90
slippage > 0.01
order_usd < minimum_order_size
```

### 14.3 Dynamic latency buffer

```text
latency_buffer =
  base_latency_buffer
  + rtt_penalty
  + ws_gap_penalty
  + book_instability_penalty
```

Default:

```text
base_latency_buffer = 0.005
rtt_penalty = max(0, (p95_rest_rtt_ms - 100) / 10000)
```

### 14.4 Order EV

```text
expected_filled_shares = expected_fill_usd / executable_vwap_price
expected_order_ev = expected_filled_shares * net_ev_side_per_share
```

Trade allowed only if:

```text
net_ev_side_per_share >= 0.03
expected_order_ev >= 0.03
expected_fill_ratio >= 0.90
```

---

## 15. Position Sizing

### 15.1 Sizing modes

```text
fixed_canary
edge_scaled
fractional_kelly_lite
```

Default live mode:

```text
fixed_canary
```

Dynamic sizing is disabled until calibration gate passes.

### 15.2 Fixed canary

```text
order_usd = max(config.base_order_usd, clob_info.mos)
order_usd = min(order_usd, max_order_usd)
```

### 15.3 Edge-scaled sizing

```text
edge_ratio = clamp(
  net_ev_per_share / target_edge_per_share,
  0.0,
  max_edge_multiplier
)

order_usd = base_order_usd * edge_ratio
```

### 15.4 Kelly-lite sizing

```text
cost =
  vwap
  + fee_per_share
  + slippage_buffer
  + latency_buffer
  + model_error_buffer
  + settlement_ambiguity_buffer

p = p_model_side
q = 1 - p
b = (1 - cost) / cost

kelly_fraction = ((b * p) - q) / b
fractional_kelly = 0.10 * max(kelly_fraction, 0)
```

```text
kelly_order_usd = bankroll_usd * fractional_kelly

order_usd = min(
  kelly_order_usd,
  base_order_usd * max_edge_multiplier,
  max_order_usd,
  remaining_daily_loss_budget * 0.25,
  remaining_directional_exposure_budget
)
```

### 15.5 Dynamic sizing calibration gate

Dynamic sizing allowed only if all pass:

```text
settled_fills >= 100
realized_net_pnl > 0
unknown_order_count == 0
reconciliation_diff within tolerance
Brier score better than market baseline
median_fill_ratio >= 0.80
geoblock clean
time sync clean
```

Otherwise:

```text
FORCE_FIXED_CANARY
```

---

## 16. Execution

### 16.1 Order type

Live canary uses:

```text
FAK
```

Reason:

```text
FAK fills available immediate liquidity and cancels the rest.
Partial fill accounting is mandatory.
```

### 16.2 Limit price

```text
limit_price =
  min(
    best_ask + 0.01,
    expected_payout_side
      - min_edge_per_share
      - fee_per_share
      - latency_buffer
      - model_error_buffer
      - settlement_ambiguity_buffer
  )
```

If:

```text
limit_price < best_ask
```

then:

```text
NO_TRADE_LIMIT_BELOW_ASK
```

### 16.3 One-attempt rule

```text
One order attempt per window_key.
No top-up after partial fill.
No retry after unmatched.
No retry after timeout until full reconciliation.
```

### 16.4 Timeout handling

Forbidden:

```text
Assume no fill.
```

Required:

```text
If order submission times out:
  mark SUBMISSION_TIMEOUT_UNKNOWN
  query open orders
  query user trades
  query order by ID / metadata / client tag if available
  query positions/balances if needed
  persist order_reconciliation_attempts
  if still ambiguous:
    write STOP_TRADING
    halt new trading
```

### 16.5 Response handling

| Case | State | Action |
|---|---|---|
| Full match | ACK_MATCHED_FULL | Record fill, update ledger |
| Partial match | ACK_MATCHED_PARTIAL | Record fill, classify position |
| Known FAK no-match 400 | ACK_UNMATCHED_KNOWN_FAK_NO_MATCH | Record zero fill, terminal no-fill, no retry |
| Generic 400 bad request | ACK_REJECTED_GENERIC_400 | Persist body hash, block retry, require operator review if repeated |
| Market not ready 400 | ACK_REJECTED_MARKET_NOT_READY | Persist body hash, skip window |
| 401 auth | HALT_AUTH | Stop |
| 403 geo | HALT_GEOBLOCK | STOP_TRADING |
| 429 rate limit on read | RATE_LIMITED_READ | Backoff and retry within read retry budget |
| 429 rate limit on submit | SUBMISSION_STATUS_AMBIGUOUS | Enter reconciliation if order arrival cannot be disproven |
| 500 venue | VENUE_ERROR | Skip or halt after threshold |
| Timeout | SUBMISSION_TIMEOUT_UNKNOWN | Reconcile or halt |

Known FAK no-match classification is allowed only if response body matches the documented FAK no-match signature.

Generic 400 must never be silently reclassified as no-fill.

No submitted order can remain outside known terminal state unless the engine is HALTED.

---

## 17. Rate Limiting and Backoff

### 17.1 Required client

All REST calls must go through:

```text
RateLimitedClient
```

### 17.2 Budgets

```text
public_rest_rps = 5
private_rest_rps = 2
burst_capacity = 5
```

### 17.3 Endpoint priority

```text
Priority 0:
  cancel orders
  reconcile unknown order
  geoblock/auth check

Priority 1:
  submit order
  fetch order/trade status

Priority 2:
  orderbook refresh
  market info

Priority 3:
  discovery
  reporting
```

### 17.4 429 behavior

```text
on 429:
  backoff = min(30s, 500ms * 2^attempt + jitter)
```

Read endpoints:

```text
retry max 2
```

Order submission:

```text
retry max 0 unless idempotency and non-arrival are proven
```

Order submit 429 with ambiguity:

```text
SUBMISSION_STATUS_AMBIGUOUS
reconcile
```

---

## 18. State Machine

```text
DISCOVERED
MARKET_INFO_FETCHED
RULES_VALIDATED
SNAPSHOT_CAPTURED
DECISION_NO_TRADE
DECISION_TRADE
SIZE_COMPUTED
RISK_APPROVED
SUBMITTED
ACK_MATCHED_FULL
ACK_MATCHED_PARTIAL
ACK_UNMATCHED_KNOWN_FAK_NO_MATCH
ACK_REJECTED_GENERIC_400
ACK_REJECTED_MARKET_NOT_READY
SUBMISSION_STATUS_AMBIGUOUS
SUBMISSION_TIMEOUT_UNKNOWN
RECONCILED_NO_FILL
RECONCILED_FILL
FILLED_UNRESOLVED
RESOLUTION_PENDING
RESOLUTION_DELAYED
RESOLUTION_DISPUTED
RESOLVED_WIN
RESOLVED_LOSE
RESOLVED_50_50
RESOLVED_VOID_REFUND
ADMIN_REFUND_DETECTED
RESOLUTION_AMBIGUOUS
REDEMPTION_PENDING
REDEMPTION_BLOCKED_GAS
REDEEMABLE
REDEEMED
RECONCILIATION_DRIFT
HALT_AUTH
HALT_GEOBLOCK
HALT_CLOCK_DRIFT
HALTED
```

Every order state change must write a `state_transitions` row.

---

## 19. Position Classification

```text
ZERO_FILL
FULL_POSITION
PARTIAL_POSITION
DUST_POSITION
```

### Dust definition

```text
dust_position =
  filled_notional_usd < clob_info.mos
  OR gross_shares < min_sellable_shares
```

### Dust policy

```text
Never sell dust.
Never top-up dust.
Hold dust until resolution.
Track dust separately.
Dust counts toward unresolved exposure.
Dust does not block next market unless total dust exposure exceeds limit.
```

Dust limits:

```text
max_total_dust_exposure_usd = 5.00
max_dust_positions_per_day = 25
```

---

## 20. Settlement and Resolution

### 20.1 Resolution types

```text
RESOLVED_WIN
RESOLVED_LOSE
RESOLVED_50_50
RESOLVED_VOID_REFUND
ADMIN_REFUND_DETECTED
RESOLUTION_AMBIGUOUS
```

### 20.2 Accounting rules

```text
RESOLVED_WIN:
  payout = gross_shares * 1.00
  realized_pnl = payout - fill_cost_usd

RESOLVED_LOSE:
  payout = 0
  realized_pnl = 0 - fill_cost_usd

RESOLVED_50_50:
  payout = gross_shares * 0.50
  realized_pnl = payout - fill_cost_usd

RESOLVED_VOID_REFUND:
  payout = observed_refund_amount
  realized_pnl = observed_refund_amount - fill_cost_usd

ADMIN_REFUND_DETECTED:
  payout = observed_wallet_credit
  realized_pnl = observed_wallet_credit - fill_cost_usd
```

### 20.3 No forced zero-PnL refund

```text
Refund PnL equals zero only if observed_refund_amount == fill_cost_usd.
```

### 20.4 Resolution classification

When market is closed but outcome is not normal win/loss:

```text
check umaResolutionStatus
check resolvedBy
check final outcome prices
check redeemable value
check wallet/token delta
check official market payload
persist raw resolution payload hash
```

If unresolved after max wait:

```text
RESOLUTION_AMBIGUOUS
halt new trading
do not write realized PnL
```

---

## 21. PnL Accounting

### 21.1 Fill cost

```text
trade_value_usd = sum(fill_price_i * shares_i)
fee_usd = sum(actual_fee_i)
gas_usd = observed gas cost if redemption/approval action is performed
fill_cost_usd = trade_value_usd + fee_usd + gas_usd
gross_shares = sum(shares_i)
cost_per_share = fill_cost_usd / gross_shares
```

### 21.2 Unrealized PnL

```text
unrealized_pnl =
  gross_shares * current_mark_price - fill_cost_usd
```

Unrealized PnL is never realized PnL.

### 21.3 Realized PnL

Realized PnL exists only after one of:

```text
official resolution outcome known
50/50 outcome known
observed refund amount known
redemption completed
```

### 21.4 Wallet reconciliation

```text
trading_wallet_delta =
  wallet_delta
  - deposits
  - withdrawals
  - manual transfers
  - non-trading credits
```

Tolerance:

```text
abs(ledger_pnl - trading_wallet_delta) <= max(0.01, 0.001 * filled_notional)
```

If exceeded:

```text
RECONCILIATION_DRIFT
halt new trading
```

---

## 22. Redemption and Gas

### 22.1 Gas gate

Required if any are enabled:

```text
approval automation
redemption automation
on-chain wallet reconciliation
```

### 22.2 Native token requirement

```text
native_token_symbol = POL or MATIC depending provider naming
native_balance >= estimated 10 redemptions + 2 approvals
```

If insufficient:

```text
DOCTOR_FAIL_GAS_INSUFFICIENT
```

### 22.3 Redemption failure

If redemption fails because native token is insufficient:

```text
REDEMPTION_BLOCKED_GAS
```

Do not mark reconciliation drift solely because redemption is gas-blocked.

---

## 23. Risk Engine

### 23.1 Risk gate order

First block stops evaluation.

```text
1. STOP_TRADING file exists
2. ALLOW_REAL_ORDERS != true
3. key_manager unavailable
4. geoblock_guard blocked
5. geoblock status unknown/unavailable
6. NTP / clock sync failed
7. Polymarket server-time offset > 500ms
8. wallet/signature/funder mismatch
9. pUSD balance insufficient
10. POL/MATIC gas insufficient if approval/redemption enabled
11. token approvals missing
12. market rules missing
13. resolution source missing/mismatch
14. threshold/start price missing
15. duplicate window_key
16. Chainlink reference stale
17. CEX volatility feed stale
18. sigma unit invalid/unknown
19. Chainlink/CEX basis too wide
20. orderbook stale
21. tick size stale after tick_size_change
22. fee details missing
23. fee schema conflict
24. book instability/adverse selection gate failed
25. latency profile failed
26. rate limiter saturated
27. minimum order size not met
28. expected fill ratio < 90%
29. slippage > 1c
30. net EV/share < 3c
31. expected order EV < 3c
32. dynamic sizing rejected / below min size
33. projected net BTC directional exposure exceeded
34. same-side stacking limit exceeded
35. daily realized loss exceeded
36. unresolved exposure exceeded
37. dust exposure exceeded
38. unknown order exists
39. ambiguous resolution state exists
40. max orders per day exceeded
41. live canary day-1 order cap exceeded
```

### 23.2 Capital limits

```text
max_order_usd = 5.00 canary
max_daily_loss_usd = 25.00
max_open_unresolved_usd = 25.00
max_orders_per_day = 50
max_orders_day_1 = 10 during Sprint 18 live canary
```

### 23.3 Kill/block conditions

Immediate halt/block if:

```text
one unknown order cannot be reconciled
geoblock blocked
geoblock unknown
fee rate missing
fee schema conflict
tick size stale and cannot refresh
resolution rules missing
threshold/start price missing
clock drift unsafe
wallet/signature mismatch
reconciliation drift exceeded
3 rejected orders in 30 minutes
fill rate < 20% after 20 attempts
realized net EV negative after 50 settled fills
daily loss cap hit
ambiguous resolution exists
```

BLOCKED if:

```text
geoblock blocks live trading for the operator
geoblock status is unknown
geoblock endpoint cannot be checked before live order submission
```

KILL/PIVOT if:

```text
the project requires live Polymarket execution and the operator cannot legally/technically place orders from the current geography
```

---

## 24. Directional Exposure

### 24.1 Fields

```text
window_key
side
filled_usd
gross_shares
p_model_at_entry
seconds_to_expiry
direction_sign
directional_exposure_usd
expiry_bucket
```

### 24.2 Direction sign

```text
UP = +1
DOWN = -1
```

### 24.3 Net exposure

```text
net_btc_directional_exposure_usd =
  sum(direction_sign * filled_usd for FILLED_UNRESOLVED BTC 5m positions)
```

### 24.4 Gross exposure

```text
gross_btc_directional_exposure_usd =
  sum(abs(filled_usd) for FILLED_UNRESOLVED BTC 5m positions)
```

### 24.5 Hard gates

```text
max_net_directional_exposure_usd = 10.00
max_gross_btc_exposure_usd = 25.00
max_same_side_consecutive_positions = 2
max_same_side_exposure_ratio = 0.70
```

### 24.6 Projected order rule

```text
projected_net =
  current_net_btc_directional_exposure_usd
  + new_order_direction_sign * expected_fill_usd

if abs(projected_net) > max_net_directional_exposure_usd:
  reject DIRECTIONAL_EXPOSURE_LIMIT
```

### 24.7 Same-side stacking rule

```text
If last N unresolved positions are same side:
  require edge_per_share >= 2x normal threshold
```

---

## 25. SQLite Schema

Migrations may be introduced incrementally by sprint, but the final schema must support these tables.

### `runs`

```text
run_id PRIMARY KEY
profile
mode
started_at
stopped_at
git_commit
config_hash
binary_version
operator_verdict
created_at
```

### `market_windows`

```text
window_key PRIMARY KEY
condition_id
question_id
slug
title
up_token_id
down_token_id
start_time_ms
end_time_ms
threshold_price
resolution_source_name
resolution_source_url
raw_rules_text
rules_hash
fee_rate_live
fee_exponent
minimum_order_size
tick_size
fees_enabled
fees_enabled_source
created_at
```

### `reference_snapshots`

```text
id PRIMARY KEY
run_id
window_key
chainlink_price
chainlink_ts_ms
cex_price
cex_ts_ms
server_time_ms
chainlink_age_ms
cex_age_ms
basis_bps
sigma_60s_per_sqrt_second
sigma_180s_per_sqrt_second
sigma_300s_per_sqrt_second
sigma_used_per_sqrt_second
clock_offset_ms
created_at
```

### `book_snapshots`

```text
id PRIMARY KEY
run_id
window_key
up_best_ask
down_best_ask
up_depth_1c
down_depth_1c
best_ask_age_ms
cancel_rate_1s
replace_rate_1s
spread_widening_bps_1s
depth_delta_1s
book_stability_score
tick_size_stale
created_at
```

### `decisions`

```text
id PRIMARY KEY
run_id
window_key
side_candidate
p_up_raw
p_up_binary
p_down_binary
p_ambiguous_50_50
p_refund
binary_mass
expected_payout_side
best_ask
vwap_price
fee_rate_live
fee_per_share
slippage_buffer
latency_buffer
model_error_buffer
settlement_ambiguity_buffer
net_ev_per_share
expected_order_ev
expected_fill_ratio
order_usd
decision
reject_reason
created_at
```

### `orders`

```text
order_id
client_order_tag
run_id
window_key
side
token_id
order_type
limit_price
order_usd
status
submitted_at
ack_at
error_code
error_body_hash
```

### `fills`

```text
fill_id
order_id
run_id
window_key
side
token_id
fill_price
shares
trade_value_usd
fee_usd
match_time
raw_trade_json_hash
```

### `pnl_ledger`

```text
ledger_id
run_id
window_key
order_id
position_status
gross_shares
fill_cost_usd
cost_per_share
current_mark_price
unrealized_pnl
resolution_type
resolution_outcome
payout_per_share
observed_refund_amount
observed_redeemable_amount
realized_pnl
redeemed_value
reconciliation_diff
updated_at
```

### `dust_positions`

```text
id PRIMARY KEY
run_id
window_key
order_id
is_dust
dust_reason
filled_notional_usd
gross_shares
minimum_sell_notional
sellable
dust_unrealized_pnl
dust_realized_pnl
created_at
```

### `non_trading_ledger_events`

```text
id PRIMARY KEY
run_id
event_type
amount_usd
asset
tx_hash
wallet_address
reason
created_at
```

### `clock_samples`

```text
id PRIMARY KEY
run_id
os_time_ms
polymarket_server_time_ms
http_date_time_ms
exchange_offset_ms
ntp_sync_status
created_at
```

### `state_transitions`

```text
id PRIMARY KEY
run_id
entity_type
entity_id
window_key
from_state
to_state
reason
raw_payload_hash
created_at
```

### `risk_gate_evaluations`

```text
id PRIMARY KEY
run_id
decision_id
window_key
gate_number
gate_name
pass_fail
observed_value
threshold_value
reject_reason
created_at
```

### `wallet_snapshots`

```text
id PRIMARY KEY
run_id
wallet_address
p_usd_balance
native_balance
unresolved_position_value
manual_delta_detected
timestamp_ms
raw_payload_hash
created_at
```

### `raw_payload_index`

```text
id PRIMARY KEY
run_id
source
endpoint_or_stream
condition_id
token_id
payload_hash
file_path
created_at
```

### `order_reconciliation_attempts`

```text
id PRIMARY KEY
run_id
order_id
client_order_tag
attempt_number
query_open_orders_result_hash
query_trades_result_hash
query_positions_result_hash
query_balances_result_hash
resolved_state
still_ambiguous
created_at
```

### `fee_snapshots`

```text
id PRIMARY KEY
run_id
window_key
condition_id
fd_r
fd_e
fd_to
tbf
mbf
fees_enabled
fees_enabled_source
builder_fee_bps
builder_code_enabled
fee_schema_version
source_payload_hash
created_at
```

### `tick_size_events`

```text
id PRIMARY KEY
run_id
window_key
condition_id
token_id
old_tick_size
new_tick_size
event_timestamp_ms
raw_payload_hash
created_at
```

---

## 26. Module Layout

```text
src/
  main.rs
  cli.rs
  config.rs

  venue/
    polymarket_client.rs
    raw_endpoint.rs
    market_discovery.rs
    market_rules.rs
    clob_market_info.rs
    orderbook.rs
    orders.rs
    trades.rs
    positions.rs
    geoblock.rs
    approvals.rs
    server_time.rs
    tick_size_guard.rs
    fee_schema.rs

  wallet/
    key_manager.rs
    secret_redaction.rs
    gas_balance.rs
    signer_health.rs

  time/
    ntp_monitor.rs
    exchange_time.rs
    clock_skew_guard.rs
    monotonic_clock.rs

  data/
    chainlink_reference.rs
    cex_tick_stream.rs
    cex_volatility.rs
    basis_monitor.rs
    reference_snapshot.rs

  strategy/
    threshold_model.rs
    normal_cdf.rs
    fee_model.rs
    vwap.rs
    ev_model.rs
    ambiguity_model.rs
    sizing.rs
    decision.rs

  execution/
    rate_limited_client.rs
    adverse_selection.rs
    book_momentum.rs
    latency_probe.rs
    order_builder.rs
    fak_executor.rs
    timeout_reconciler.rs
    lifecycle.rs
    response_classifier.rs

  risk/
    gate_engine.rs
    kill_switch.rs
    capital_limits.rs
    stale_guard.rs
    duplicate_guard.rs
    loss_limit.rs
    exposure_limit.rs
    directional_exposure.rs
    dust_limit.rs

  settlement/
    resolution_watcher.rs
    outcome_parser.rs
    refund_classifier.rs
    redemption_status.rs
    redemption_executor.rs

  state/
    sqlite.rs
    migrations/
    repositories.rs
    dust_positions.rs
    non_trading_ledger_events.rs

  reporting/
    daily_report.rs
    monetization_report.rs
    reconciliation_report.rs
    csv_export.rs
```

---

## 27. Test Contract

### 27.1 Math and strategy tests

```text
normal_cdf_known_values
zscore_probability_above_threshold
zscore_probability_below_threshold
p_model_never_uses_one_minus_ask
basis_adjustment_shrinks_toward_half_without_directional_bias
ambiguity_probability_mass_normalizes_to_one
fee_model_uses_live_fd_r_not_hardcoded
fee_model_matches_fee_formula
fee_schema_conflict_rejects_trade
builder_fee_enabled_requires_explicit_fee
ev_positive_only_after_fee_buffers
ev_includes_50_50_ambiguity_haircut
ev_changes_when_ambiguity_probability_changes
ambiguity_haircut_cannot_be_negative
vwap_sweeps_depth_correctly
rejects_expected_fill_ratio_below_90
rejects_slippage_above_1c
basis_too_wide_rejects_trade
sigma_uses_cex_ticks_not_chainlink_ticks
sigma_unit_mismatch_would_fail_known_fixture
doubling_tau_increases_uncertainty
annualized_sigma_rejected_unless_explicitly_converted
irregular_tick_spacing_computes_variance_per_second
chainlink_sparse_feed_does_not_create_fake_sigma
sigma_floor_requires_stress_test
healthy_sigma_does_not_require_stress_rejection
```

### 27.2 Venue tests

```text
clob_market_info_required_before_trade
minimum_order_size_enforced
tick_size_enforced
tick_size_change_forces_market_info_refresh
stale_tick_size_blocks_order
price_rounding_after_tick_change_preserves_ev_threshold
order_rejected_if_tick_size_refresh_fails
geoblock_blocked_halts
geoblock_unknown_blocks_live_orders
market_rules_missing_rejects
resolution_source_mismatch_rejects
token_mapping_ambiguous_rejects
```

### 27.3 Time tests

```text
ntp_unsynced_blocks_live_orders
polymarket_server_time_offset_blocks_live_orders
http_date_header_offset_warns_or_halts
monotonic_clock_used_for_rtt
exchange_time_used_for_expiry
clock_sample_stale_skips_window
```

### 27.4 Execution tests

```text
fak_partial_fill_recorded
fak_unmatched_recorded
known_fak_no_match_400_classified_as_terminal_no_fill
generic_400_not_classified_as_no_fill
market_not_ready_400_skips_window
submit_429_ambiguous_enters_reconciliation
timeout_unknown_enters_reconciliation
timeout_unknown_unreconciled_halts
order_submit_429_enters_reconciliation_if_ambiguous
rate_limiter_backs_off_on_429
duplicate_window_blocks_second_order
```

### 27.5 Adverse selection tests

```text
best_ask_age_above_limit_rejects_trade
cancel_rate_spike_rejects_trade
spread_widening_rejects_trade
depth_drop_rejects_trade
late_window_requires_higher_edge
book_stability_score_required
```

### 27.6 PnL and settlement tests

```text
partial_fill_pnl_correct
resolved_win_pnl_correct
resolved_loss_pnl_correct
unknown_50_50_resolution_pays_half_per_share
resolved_50_50_pnl_not_forced_to_zero
admin_refund_pnl_uses_observed_refund_amount
ambiguous_resolution_halts_new_trading
uma_resolution_status_persisted
wallet_reconciliation_drift_halts
```

### 27.7 Dust, gas, and keys

```text
dust_position_classified_correctly
dust_not_sold_below_min_size
dust_exposure_limit_halts
gas_insufficient_blocks_redemption_not_trading_pnl
private_key_never_logged
report_command_cannot_access_private_key
secret_redaction_catches_hex_private_key_pattern
```

### 27.8 Sizing and exposure

```text
fixed_canary_forced_before_100_settled_fills
edge_scaled_sizing_respects_max_multiplier
kelly_lite_negative_fraction_blocks_trade
kelly_lite_size_capped_by_daily_loss_budget
order_size_never_below_mos
net_directional_exposure_blocks_same_side_stack
gross_unresolved_exposure_blocks_trade
same_side_consecutive_positions_require_double_edge
prob_weighted_exposure_reported_correctly
```

### 27.9 Audit tests

```text
audit_tables_created_by_migration
state_transition_written_for_every_order_state_change
risk_gate_evaluation_persists_first_failure
wallet_snapshot_cannot_include_private_key_material
raw_payload_index_points_to_existing_artifact_file
order_reconciliation_attempts_written_on_timeout
fee_snapshot_required_before_decision_trade
tick_size_event_persisted_and_blocks_stale_order
```

---

## 28. Live Falsification Plan

Live falsification is governed only by the 18-sprint contract in `sprints.md`.

```text
Sprint 1–16: build operational product
Sprint 17: 100-window real shadow falsification
Sprint 18: live canary + settlement/reconciliation/monetization verdict
```

No day-based shortcut overrides sprint gates.

No compressed timeline may skip:

```text
market info
market rules
geoblock
fee schema validation
tick-size-change guard
time sync
risk gates
timeout reconciliation
PnL ledger
wallet reconciliation
```

---

## 29. Release Checklist

### Venue

```text
CLOB V2 only
pUSD collateral logic
getClobMarketInfo per market
fee/min-size/tick-size persisted
fee schema conflict guard
tick-size-change guard
geoblock checked
market rules persisted
token IDs mapped
```

### Data

```text
Chainlink/RTDS reference
CEX volatility
sigma_per_sqrt_second units
basis monitor
staleness gates
clock samples
latency profile
```

### Strategy

```text
CL-ZScore model
ambiguity-aware EV
VWAP execution price
live fee model
latency/slippage/model-error/settlement buffers
adverse-selection gate
dynamic sizing disabled until calibration
```

### Execution

```text
FAK live canary
known FAK no-match vs generic 400 classification
partial-fill accounting
one order per window
no top-up
timeout reconciliation
rate-limited client
panic cancels open orders
```

### Risk

```text
39 risk gates implemented
directional exposure limits
dust exposure limits
daily loss limit
unresolved exposure limit
ambiguous resolution halt
STOP_TRADING first
```

### Accounting

```text
unrealized vs realized separated
WIN/LOSE/50-50/REFUND supported
gas-aware redemption status
wallet delta normalized
reconciliation tolerance enforced
CSV daily report
```

### Security

```text
key manager implemented
secrets redacted
report cannot access private key
logs grepped for secrets in CI
no raw env dump
```

### Build quality

```text
cargo fmt --check
cargo clippy --workspace -- -D warnings
cargo test --workspace
no unwrap outside tests
no panic outside tests
SQLite WAL enabled
all migrations deterministic
```

---

## 30. Build-Agent Contract

```text
You are building PMX-5M v1.0, a live Rust execution bot for Polymarket BTC 5-minute Up/Down markets.

This is not a dashboard.
This is not paper trading.
This is not a generic analyzer.
This is a real-money execution product with strict risk gates.

You must implement:
- CLOB V2 venue integration
- market-level fee/min-size/tick-size fetch
- market rule extraction
- Chainlink/RTDS settlement reference
- CEX volatility estimator with sigma_per_sqrt_second units
- CL-ZScore Threshold Model
- ambiguity-aware VWAP + fee + latency + slippage adjusted EV
- fee schema conflict guard
- tick-size-change guard
- geoblock hard block/kill verdict
- FAK execution
- FAK no-match vs generic 400 response classification
- partial-fill accounting
- timeout reconciliation
- 50/50 and refund-like resolution accounting
- dust tracking
- gas-aware redemption state
- NTP + Polymarket server-time guard
- key manager and redaction
- directional exposure gates
- SQLite state and audit tables
- daily monetization report

You must not implement:
- any production decision using 1 - up_ask as p_up
- any production hardcoded fee rate
- any order without market info
- any order without market rules
- any order in blocked geography
- any order with unknown geoblock status
- any order with stale reference or stale book
- any order with stale tick size
- any order under fee schema conflict
- any assumption of no-fill after timeout
- any generic 400 classified as no-fill
- any realized PnL before resolution/refund/redemption evidence
- any secret logging
```

---

## 31. Final Definition of Done

PMX-5M is shippable only when:

```text
1. doctor passes all venue, wallet, gas, time, fee, tick-size, and geoblock checks
2. shadow mode scores at least 100 windows with full journals
3. live canary sends FAK orders only after all risk gates pass
4. every submitted order reaches a terminal known state or engine halts
5. every fill is reflected in SQLite ledger
6. settlement watcher classifies WIN/LOSE/50-50/REFUND/AMBIGUOUS
7. unresolved positions are never realized PnL
8. wallet reconciliation stays within tolerance
9. STOP_TRADING halts the engine immediately
10. daily report shows realized PnL, unrealized PnL, dust, exposure, fees, gas, and reconciliation diff
```

The engine is allowed to lose money. It is not allowed to lose track of money.

---

## 32. Confidence and Caveats

### Confidence

```text
Product architecture confidence: 0.88
Mathematical coherence confidence after sigma/ambiguity patch: 0.84
Operational safety confidence if implemented as specified: 0.86
Live monetization confidence before canary evidence: 0.42
Overall readiness confidence: 0.87
```

### Key caveats

```text
The edge is unproven until settled live fills reconcile.
Dynamic sizing must remain disabled until calibration.
Geoblock restrictions may prevent live trading depending on operator location.
Market rules must be read per market, not inferred from title alone.
Chainlink/RTDS reference freshness and CEX volatility quality are central failure points.
Venue API/SDK behavior can change; doctor and integration tests must catch drift.
A single unreconciled order or reconciliation drift must halt the engine.
```

---

## 33. Executive Alpha Overlay

Source document: `PMX-5M_Executive_Alpha_Handoff_v1.1.md`

This overlay injects execution doctrine into the existing PDR. It does not replace, renumber, or weaken any existing section.

Priority order for resolving conflicts:

```text
1. Current repository state
2. SPRINT_CURSOR.md
3. This PDR (pdr.md)
4. sprints.md
5. Existing artifacts and sprint reports
6. PMX-5M_Executive_Alpha_Handoff_v1.1.md as strategic overlay only
```

Core doctrine from overlay:

```text
Truth first.
Execution second.
Conflict filtering third.
EV only after fees/slippage/latency/exit/reconciliation.
Live canary only after preflight.
Monetization verdict only after externally reconciled evidence.
```

Seven-part edge candidate:

```text
1. Truth edge — no phantom fills, no fake PnL, no unreconciled balance delta
2. Execution edge — fresh book, valid tick, known fee, valid depth, FAK semantics understood
3. Conflict edge — modules must agree; disagreement means SKIP_INTERNAL_CONFLICT
4. Timing edge — entry bucket, seconds-to-expiry, latency, spread near expiry
5. Regime edge — BTC 5m markets are not homogeneous; bad regimes must be disabled
6. Exit edge — hold-to-resolution only if hold EV > exit EV after risk haircuts
7. Reconciliation edge — ledger must account for fill/fee/gas/dust/realized PnL/wallet delta
```

---

## 34. Order Truth Doctrine

Source: Executive Alpha Handoff §11.

This is the most important product standard.

```text
Submitted ≠ Filled
Acked ≠ Filled
Timeout ≠ Filled
Bot log ≠ Exchange truth
Internal counter ≠ PnL truth
```

Canonical order truth state enum (target for Sprint 14):

```rust
enum OrderTruthState {
    Submitted,
    Acked,
    PartiallyFilled,
    Filled,
    Cancelled,
    Rejected,
    Expired,
    UnknownTimeout,
    ReconciledNoFill,
    ReconciledFill,
}
```

Canonical position truth state enum (target for Sprint 14–15):

```rust
enum PositionTruthState {
    NoPosition,
    Open,
    PartiallyOpen,
    Closing,
    Closed,
    SettledWin,
    SettledLoss,
    SettledTieOrRefund,
    UnknownRequiresReconciliation,
}
```

Timeout rule:

```text
If order confirmation times out:
- mark UnknownTimeout
- do not count win-rate
- do not count PnL
- do not open internal position
- trigger reconciliation
- block new order attempts until reconciled or halted
```

Acceptance rule:

```text
If the bot cannot prove a real fill externally, it did not trade.
If it cannot reconcile balance and position, PnL is unknown.
```

---

## 35. Risk Gate Enforcement Doctrine

Source: Executive Alpha Handoff §12.

Risk gates must return typed verdicts, not only log messages.

Canonical risk gate verdict enum (target for Sprint 12):

```rust
enum RiskGateVerdict {
    Allow,
    BlockTradingHours,
    BlockWeekend,
    BlockLossStreak,
    BlockDailyLoss,
    BlockDrawdown,
    BlockTotalLoss,
    BlockGeography,
    BlockUnknownOrderState,
    BlockUnreconciledPosition,
    BlockFeedUntrusted,
    BlockFeeSchemaMissing,
    EmergencyHalt,
}
```

Hard rule:

```text
RiskGateVerdict::Allow is the only path to order placement.
Every other verdict blocks placement.
```

Geoblock special rule:

```text
If blocked geography:
- do not place order
- do not retry via proxy/VPN
- emit BLOCKED_GEOGRAPHY
- halt live execution
```

Risk logging rule:

```text
Writing a warning is not enforcement.
A risk pause must block the order path.
```

---

## 36. Conflict Detector Doctrine

Source: Executive Alpha Handoff §9.

The brain must not blindly average module outputs.

Core logic (target for Sprint 10 decision fields; full multi-module brain in later sprints):

```text
p_values = [p_reference, p_microstructure, p_momentum]

confidence = weighted_average(p_values)
strength   = average(module_strengths)
spread     = max(p_values) - min(p_values)

if spread > max_conflict_spread:
    SKIP_INTERNAL_CONFLICT
```

Skip conditions:

```text
SKIP_INTERNAL_CONFLICT
SKIP_LOW_CONFIDENCE
SKIP_LOW_STRENGTH
SKIP_INVALID_MICROSTRUCTURE
SKIP_REFERENCE_STALE
SKIP_FEE_SCHEMA_UNKNOWN
SKIP_LATENCY_UNSAFE
SKIP_EXIT_PATH_WEAK
SKIP_FEE_OR_EXECUTION_KILLS_EDGE
```

Hard rule:

```text
Conflict detector is a pre-order filter, not a prediction gimmick.
Weighted average of contradictory signals is forbidden.
```

---

## 37. Exit Engine Doctrine

Source: Executive Alpha Handoff §13.

PMX-5M is a position lifecycle engine, not only an entry bot.

Canonical exit verdict enum (target for post-Sprint 14 sprints):

```rust
enum ExitVerdict {
    HoldToResolution,
    TakeProfitEarly,
    CutLossEvInvalidated,
    CutLossMaxAdverseMove,
    TimeStopLowLiquidity,
    CancelRestingOrder,
    ReplaceOrder,
    EmergencyExit,
    HaltAmbiguousResolution,
}
```

Every position update must evaluate:

```text
current mark-to-market PnL
exit PnL at best bid
exit PnL through depth
FAK expected fill
hold-to-resolution EV
time-to-expiry risk
spread widening
reference drift
settlement ambiguity
```

Hard rule:

```text
Hold-to-resolution is not default.
Hold only if hold EV > exit EV after risk haircuts.
```

---

## 38. Regime Tracker Doctrine

Source: Executive Alpha Handoff §15.

BTC 5-minute markets must be bucketed by regime.

Track per settled trade (target for Sprint 17 shadow reports and Sprint 18 verdict):

```text
seconds_to_expiry
spread
depth
volatility
reference_latency
orderbook_imbalance
conflict_spread
confidence
strength
side
hour_utc
weekday_weekend
exit_type
fee_paid
slippage
fill_rate
no_fill_rate
PnL
```

Required reports:

```text
WR by bucket
net PnL by bucket
fee paid by bucket
slippage by bucket
fill rate by bucket
no-fill rate by bucket
exit success by bucket
up/down symmetry
```

Rules:

```text
Bad regime disable.
Good regime promote only after sufficient sample.
Do not declare improvement under 100 trades.
Do not declare monetizable edge under 300 trades.
Do not size up before fee-adjusted PnL is positive by regime.
```

---

## 39. Hard Non-Goals

Source: Executive Alpha Handoff §18.

The implementation must not build:

```text
wallet-copy live execution
generic market scanner
market making now
ladder bot now
100–300 websocket spam
Python live rewrite
indicator explosion
dashboard-first sprint
AI prediction-only backtest
win-rate-only success metric
timeout = fill
averaging contradictory signals into confidence
old PDR archaeology
```

The monetization verdict must use externally reconciled net PnL, not win-rate alone.

Dynamic sizing must remain disabled until all calibration gates pass.

No live order without:

```text
geoblock allowed
fee schema valid
tick size fresh
time sync clean
wallet/auth healthy
risk verdict = Allow
```
