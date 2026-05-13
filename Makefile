.PHONY: verify fmt clippy test secret-scan help setup-dry-run doctor-offline

verify: fmt clippy test secret-scan

fmt:
	cargo fmt --check

clippy:
	cargo clippy --workspace -- -D warnings

test:
	cargo test --workspace

secret-scan:
	./scripts/secret_scan.sh

help:
	cargo run -- --help

setup-dry-run:
	cargo run -- setup --dry-run

doctor-offline:
	cargo run -- doctor --offline
