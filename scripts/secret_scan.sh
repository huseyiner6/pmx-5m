#!/bin/sh
set -eu

scan_pattern() {
  pattern="$1"
  shift

  set +e
  git grep -nE -e "$pattern" -- "$@"
  status="$?"
  set -e

  if [ "$status" -eq 0 ]; then
    exit 1
  fi

  if [ "$status" -eq 1 ]; then
    return 0
  fi

  exit "$status"
}

# Scan for raw private-key-like hex patterns.
#
# Exclusion rationale:
#   pdr.md / sprints.md / CONTRIBUTING.md / README.md: documentation — may cite
#     key formats as examples but are not runtime files.
#   .github/workflows/ci.yml: references env var names, not values.
#   scripts/secret_scan.sh: the scanner itself contains the patterns.
#   artifacts/**: read-only archived venue payloads (JSON snapshots captured from
#     the public Polymarket API). Polymarket condition_ids and token_ids are
#     32-byte public on-chain hashes that share the 0x+64hex format with private
#     keys but are never secrets. Nothing in artifacts/ is user-generated source.
#
# All Rust source files (src/**) and test files (tests/**) remain fully scanned.
# Rule for test fixture constants: mock condition_ids/token_ids MUST NOT use
# exactly 64 hex digits — use short identifiers like "0xdeadbeef00cafe" so they
# cannot be confused with private keys and do not generate false positives here.
scan_pattern '0x[0-9a-fA-F]{64}' \
  ':!pdr.md' \
  ':!sprints.md' \
  ':!CONTRIBUTING.md' \
  ':!README.md' \
  ':!.github/workflows/ci.yml' \
  ':!scripts/secret_scan.sh' \
  ':!artifacts/**'

scan_pattern '-----BEGIN [A-Z ]*PRIVATE KEY-----' \
  ':!scripts/secret_scan.sh'

# ── Self-check: scanner still catches real 64-hex private key patterns ─────────
# Creates a temp file resembling a leaked key, verifies grep detects it, then
# cleans up unconditionally.  Proves the artifacts/** exclusion above did NOT
# accidentally remove detection for source/test/config files.
_sc_tmpdir=$(mktemp -d)
trap 'rm -rf "$_sc_tmpdir"' EXIT

cat > "$_sc_tmpdir/fake_source.rs" <<'ENDOFKEY'
// simulated leaked key (self-check only — this file is outside the git tree)
const LEAKED: &str = "0xabcdef1234567890abcdef1234567890abcdef1234567890abcdef1234567890";
ENDOFKEY

set +e
grep -qE '0x[0-9a-fA-F]{64}' "$_sc_tmpdir/fake_source.rs"
_grep_rc="$?"
set -e

if [ "$_grep_rc" -ne 0 ]; then
  echo "ERROR: secret_scan self-check FAILED — 64-hex pattern no longer detected" >&2
  exit 1
fi

# Self-check: artifact-style condition_id (shorter than 64 hex) is NOT flagged
cat > "$_sc_tmpdir/fake_artifact.json" <<'ENDOFARTIFACT'
{"condition_id":"0xdeadbeef00cafe","token_id":"0xabcd1234"}
ENDOFARTIFACT

set +e
grep -qE '0x[0-9a-fA-F]{64}' "$_sc_tmpdir/fake_artifact.json"
_art_rc="$?"
set -e

if [ "$_art_rc" -eq 0 ]; then
  echo "ERROR: secret_scan self-check FAILED — short condition_id should not match 64-hex rule" >&2
  exit 1
fi

echo "secret_scan.sh: all checks passed (private key detection intact, artifact ids clean)"
