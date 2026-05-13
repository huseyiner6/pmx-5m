# Sprint 1 Report

## 1. Changed Files

```text
.github/workflows/ci.yml
.gitignore
CHANGELOG.md
CODEOWNERS
CONTRIBUTING.md
Cargo.lock
Cargo.toml
Makefile
README.md
SPRINT_CURSOR.md
artifacts/sprint_1/reports/sprint_report.md
artifacts/sprint_1/test_output.txt
config.example.toml
docs/decisions/0001-sprint-governance.md
migrations/0001_init.sql
pdr.md
rustfmt.toml
scripts/secret_scan.sh
sprints.md
src/cli.rs
src/config.rs
src/lib.rs
src/main.rs
src/state/mod.rs
src/state/repositories.rs
src/state/sqlite.rs
tests/sprint1.rs
```

## 2. New Modules/Classes

```text
src/main.rs
src/lib.rs
src/cli.rs
  CliError
  REQUIRED_COMMANDS
  run
  help_text

src/config.rs
  Config
  ModeConfig
  WalletConfig
  DatabaseConfig
  ConfigError

src/state/sqlite.rs
  SqliteConnection
  SqliteError
  initialize_database
  migration_0001_sql

src/state/repositories.rs
  SprintStatus
  SprintCursor
  RepositoryError
  record_sprint_cursor
```

## 3. Command Output

Full captured command output is also stored at `artifacts/sprint_1/test_output.txt`.

```text
===== cargo fmt --check =====
exit_code=0

===== cargo clippy --workspace -- -D warnings =====
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.03s
exit_code=0

===== cargo test --workspace =====
    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.04s
     Running unittests src/lib.rs (target/debug/deps/pmx5m-8e1c20c266cac30b)

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running unittests src/main.rs (target/debug/deps/pmx5m-03902bad0f82e6c3)

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

     Running tests/sprint1.rs (target/debug/deps/sprint1-adc9ca02058261e6)

running 15 tests
test cli_exposes_all_required_commands ... ok
test sprint_cursor_blocks_unscheduled_sprint_numbers ... ok
test sprint_cursor_created_with_current_sprint_1 ... ok
test sprint_cursor_failed_sprint_does_not_advance ... ok
test sprint_cursor_passed_sprint_advances_to_next_required_sprint ... ok
test config_rejects_missing_required_sections ... ok
test config_rejects_allow_real_orders_true_without_explicit_env ... ok
test config_loads_example_toml ... ok
test no_unwrap_outside_tests_static_scan ... ok
test sqlite_migration_0001_is_idempotent ... ok
test raw_payload_index_table_created ... ok
test runs_table_created ... ok
test state_transitions_table_created ... ok
test sqlite_wal_enabled_when_configured ... ok
test sprint_cursor_history_repository_persists_rows ... ok

test result: ok. 15 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s

   Doc-tests pmx5m

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

exit_code=0

===== cargo run -- --help =====
PMX-5M strict live execution engine

Usage:
  pmx5m <COMMAND> [OPTIONS]

Commands:
  setup
  doctor
  latency-probe
  shadow
  run
  panic
  reconcile
  report
  export-ledger

Sprint 1 implemented commands:
  pmx5m setup --dry-run
  pmx5m doctor --offline

Future command stubs are exposed for contract compatibility and return structured NOT_IMPLEMENTED responses.
exit_code=0

===== cargo run -- setup --dry-run =====
{"status":"ok","command":"setup","dry_run":true,"config_source":"config.example.toml","actions":["validate_config_schema","plan_sqlite_migration_0001"],"writes":[]}
exit_code=0

===== cargo run -- doctor --offline =====
{"status":"fail","command":"doctor","offline":true,"checks":[{"name":"config","status":"pass","source":"config.example.toml"},{"name":"sqlite_config","status":"pass","path":"./pmx5m.sqlite","wal":true},{"name":"key_manager","status":"fail","reason":"NOT_IMPLEMENTED_UNTIL_SPRINT_2"},{"name":"time_authority","status":"fail","reason":"NOT_IMPLEMENTED_UNTIL_SPRINT_3"},{"name":"venue_readonly","status":"fail","reason":"NOT_IMPLEMENTED_UNTIL_SPRINT_4"}],"panic":false,"secrets_logged":false}
exit_code=1

===== git status =====
On branch sprint/001-foundations
Untracked files:
  (use "git add <file>..." to include in what will be committed)
	artifacts/

nothing added to commit but untracked files present (use "git add" to track)
exit_code=0

===== git log --oneline --decorate -n 10 =====
1d9971d (HEAD -> sprint/001-foundations) ci: add formatting clippy and test workflow
fada15f test: add sprint 1 invariant tests
ca10b92 feat: add rust cli config and sqlite foundations
f694fe8 chore: initialize repository hygiene
f6c5154 (origin/main, main) first commit
exit_code=0
```

## 4. Full Test Output

```text
running 15 tests
test cli_exposes_all_required_commands ... ok
test sprint_cursor_blocks_unscheduled_sprint_numbers ... ok
test sprint_cursor_created_with_current_sprint_1 ... ok
test sprint_cursor_failed_sprint_does_not_advance ... ok
test sprint_cursor_passed_sprint_advances_to_next_required_sprint ... ok
test config_rejects_missing_required_sections ... ok
test config_rejects_allow_real_orders_true_without_explicit_env ... ok
test config_loads_example_toml ... ok
test no_unwrap_outside_tests_static_scan ... ok
test sqlite_migration_0001_is_idempotent ... ok
test raw_payload_index_table_created ... ok
test runs_table_created ... ok
test state_transitions_table_created ... ok
test sqlite_wal_enabled_when_configured ... ok
test sprint_cursor_history_repository_persists_rows ... ok

test result: ok. 15 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s
```

## 5. Failed/Blocked Tests

```text
None.
```

## 6. Remaining Risks

```text
Doctor offline intentionally reports later-sprint dependency failures:
- key_manager: Sprint 2
- time_authority: Sprint 3
- venue_readonly: Sprint 4

Sprint 1 uses a minimal in-repo TOML parser and system SQLite C API wrapper to avoid network dependency risk. Future scheduled sprints may replace or extend these foundations only when required by their gates.
```

## 7. Next Sprint Recommendation

```text
Sprint 2.
```

## Final SPRINT_CURSOR.md

```text
current_sprint: 1
last_closed_sprint: 1
last_closed_commit: 1d9971dd501c04e40875b6078b1b1aa05af7e0ac
sprint_status: PASSED
next_required_sprint: 2
blocked_reason: NONE
blocked_evidence_file: NONE
```
