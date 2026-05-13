.PHONY: verify fmt clippy test secret-test secret-scan help setup-dry-run doctor-offline

verify: fmt clippy test secret-test secret-scan

fmt:
	cargo fmt --check

clippy:
	cargo clippy --workspace -- -D warnings

test:
	cargo test --workspace

secret-test:
	RUST_LOG=debug cargo test secret -- --nocapture

secret-scan:
	./scripts/secret_scan.sh

help:
	cargo run -- --help

setup-dry-run:
	cargo run -- setup --dry-run

doctor-offline:
	cargo run -- doctor --offline
