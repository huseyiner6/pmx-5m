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

scan_pattern '0x[0-9a-fA-F]{64}' \
  ':!pdr.md' \
  ':!sprints.md' \
  ':!CONTRIBUTING.md' \
  ':!README.md' \
  ':!.github/workflows/ci.yml' \
  ':!scripts/secret_scan.sh'

scan_pattern '-----BEGIN [A-Z ]*PRIVATE KEY-----' \
  ':!scripts/secret_scan.sh'
