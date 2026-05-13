# PMX-5M

PMX-5M is a strict Rust execution engine for Polymarket BTC 5-minute Up/Down markets.

This repository is governed by:

- [pdr.md](/Users/huseyineryilmaz/Desktop/pmx-5m/pdr.md)
- [sprints.md](/Users/huseyineryilmaz/Desktop/pmx-5m/sprints.md)
- [SPRINT_CURSOR.md](/Users/huseyineryilmaz/Desktop/pmx-5m/SPRINT_CURSOR.md)

Sprint 1 implements only repository, CLI, config, SQLite, audit, and failure-culture foundations.
Venue access, secrets, time authority, strategy, order execution, reconciliation, and reporting remain
future scheduled sprint work.

## Commands

```bash
cargo run -- --help
cargo run -- setup --dry-run
cargo run -- doctor --offline
```

`doctor --offline` emits structured failures for dependencies that are intentionally not implemented
until later sprints. It must not panic and must not log secrets.

## Verification

```bash
make verify
```

## Live Order Guard

`allow_real_orders = true` is rejected unless the operator explicitly sets:

```bash
PMX5M_ALLOW_REAL_ORDERS_EXPLICIT=YES_I_ACCEPT_LIVE_ORDER_RISK
```

Sprint 1 does not implement any live order path.
