# Sprint 4 Report

## 1. Changed Files

- `SPRINT_CURSOR.md`
- `Cargo.toml`
- `Cargo.lock`
- `src/cli.rs`
- `src/lib.rs`
- `src/execution/mod.rs`
- `src/execution/rate_limited_client.rs`
- `src/state/repositories.rs`
- `src/venue/error_map.rs`
- `src/venue/mod.rs`
- `src/venue/polymarket_client.rs`
- `src/venue/raw_endpoint.rs`
- `src/venue/server_time.rs`
- `tests/sprint3.rs`
- `tests/sprint4.rs`
- `artifacts/sprint_4/test_output.txt`
- `artifacts/sprint_4/reports/sprint_report.md`

## 2. New Modules/Classes

- `pmx5m::execution`
- `pmx5m::execution::rate_limited_client`
- `pmx5m::venue::error_map`
- `pmx5m::venue::polymarket_client`
- `pmx5m::venue::raw_endpoint`
- `RateLimitedClient`
- `CurlTransport`
- `RestRequest`
- `RestResponse`
- `VenueError`
- `VenueErrorKind`
- `PolymarketReadonlyClient`
- `RawEndpointClient`
- `TypedRawEndpoint`
- `ServerTimeEndpoint`
- `RawPayloadIndexRecord`

## 3. Command Output

Full command output is captured in `artifacts/sprint_4/test_output.txt`.

Summary:

- `cargo fmt --check`: passed
- `cargo clippy --workspace -- -D warnings`: passed
- `cargo test --workspace`: passed, 48 integration tests passed
- `cargo run -- doctor --venue-readonly`: passed with structured live-readonly-disabled warning
- Raw HTTP boundary scan: only `src/execution/rate_limited_client.rs` contains `Command::new("curl")`
- `./scripts/secret_scan.sh`: passed

## 4. Full Test Output

```text
$ cargo fmt --check
exit code: 0
(no output)

$ cargo clippy --workspace -- -D warnings
exit code: 0
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.28s

$ cargo test --workspace
exit code: 0
    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.25s
     Running unittests src/lib.rs (target/debug/deps/pmx5m-a69748ccfa02b495)

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running unittests src/main.rs (target/debug/deps/pmx5m-f83e549574765042)

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running tests/sprint1.rs (target/debug/deps/sprint1-6601801b144a0412)

running 15 tests
test sprint_cursor_blocks_unscheduled_sprint_numbers ... ok
test cli_exposes_all_required_commands ... ok
test sprint_cursor_created_with_current_sprint_1 ... ok
test sprint_cursor_failed_sprint_does_not_advance ... ok
test sprint_cursor_passed_sprint_advances_to_next_required_sprint ... ok
test config_rejects_missing_required_sections ... ok
test config_loads_example_toml ... ok
test config_rejects_allow_real_orders_true_without_explicit_env ... ok
test no_unwrap_outside_tests_static_scan ... ok
test sqlite_migration_0001_is_idempotent ... ok
test raw_payload_index_table_created ... ok
test state_transitions_table_created ... ok
test runs_table_created ... ok
test sqlite_wal_enabled_when_configured ... ok
test sprint_cursor_history_repository_persists_rows ... ok

test result: ok. 15 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s

     Running tests/sprint2.rs (target/debug/deps/sprint2-0f2d8257e4be5bca)

running 14 tests
test invalid_private_key_fails_doctor ... ok
test missing_key_fails_doctor ... ok
test secret_redaction_removes_0x_64_hex_pattern ... ok
test env_key_loaded_as_secretstring ... ok
test report_command_cannot_initialize_key_manager ... ok
test shadow_command_does_not_access_private_key_by_default ... ok
test secret_redaction_removes_env_private_key ... ok
test panic_creates_stop_trading_file ... ok
test wallet_snapshot_cannot_include_private_key_material ... ok
test secret_not_visible_in_debug_output ... ok
test stop_trading_file_blocks_run ... ok
test stop_trading_events_table_created ... ok
test wallet_snapshots_table_created ... ok
test sqlite_migration_0002_security_is_idempotent ... ok

test result: ok. 14 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s

     Running tests/sprint3.rs (target/debug/deps/sprint3-aaef81d742b85b2f)

running 10 tests
test live_readonly_server_time_hits_time_when_enabled ... ok
test clock_sample_stale_blocks_order ... ok
test exchange_time_used_for_expiry ... ok
test http_date_header_offset_warns_or_halts ... ok
test monotonic_clock_used_for_rtt ... ok
test ntp_unsynced_blocks_live_orders ... ok
test server_time_offset_computed_correctly ... ok
test server_time_parser_accepts_seconds_and_millis ... ok
test time_remaining_uses_exchange_offset ... ok
test clock_sample_persisted ... ok

test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s

     Running tests/sprint4.rs (target/debug/deps/sprint4-958d021843712b51)

running 9 tests
test backoff_429_computed_with_jitter_bounds ... ok
test raw_endpoint_rejects_unregistered_url ... ok
test raw_endpoint_requires_typed_request_response ... ok
test rate_limited_client_executes_registered_raw_endpoint ... ok
test sdk_version_locked ... ok
test venue_errors_mapped_to_internal_error_enum ... ok
test all_rest_calls_go_through_rate_limited_client ... ok
test raw_payload_index_points_to_existing_artifact_file ... ok
test client_initializes_readonly ... ok

test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s

   Doc-tests pmx5m

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

$ cargo run -- doctor --venue-readonly
exit code: 0
   Compiling hyper v1.9.0
   Compiling alloy-network-primitives v1.8.3
   Compiling alloy-consensus-any v1.8.3
   Compiling alloy-rpc-types-eth v1.8.3
   Compiling hyper-util v0.1.20
   Compiling hyper-rustls v0.27.9
   Compiling reqwest v0.13.3
   Compiling alloy-rpc-types-any v1.8.3
   Compiling alloy-network v1.8.3
   Compiling alloy-signer-local v1.8.3
   Compiling alloy v1.8.3
   Compiling polymarket_client_sdk_v2 v0.6.0-canary.1
   Compiling pmx5m v0.1.0 (/Users/huseyineryilmaz/Desktop/pmx-5m)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 6.90s
     Running `target/debug/pmx5m doctor --venue-readonly`
{"status":"warn","command":"doctor","venue_readonly":true,"sdk_version":"0.6.0-canary.1","client_initialized":true,"server_time_status":"skipped","reason":"LIVE_READONLY_DISABLED","base_url":"https://clob.polymarket.com"}

$ rg -n 'reqwest::|Command::new\("curl"\)' src
exit code: 0
src/execution/rate_limited_client.rs:58:        let output = Command::new("curl")

$ ./scripts/secret_scan.sh
exit code: 0
(no output)
```

## 5. Failed/Blocked Tests

None.

## 6. Remaining Risks

- Live server-time smoke remains environment gated by `PMX5M_LIVE_READONLY=1`; the default doctor command initializes the read-only client and emits a structured skip without making a live network call.
- Venue API availability and upstream response shape remain external risks, handled by structured venue/raw endpoint errors.

## 7. Next Sprint Recommendation

Sprint 5.
