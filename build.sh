#!/usr/bin/env bash
set -euo pipefail

# Rweezy OS build entrypoint.
# The build system has been converted to Rust (crates/rweezy-build).
# This wrapper builds the orchestrator (if needed) and runs it.

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
export RWEEZY_ROOT="$ROOT"

if ! command -v cargo >/dev/null 2>&1; then
  echo "[ERROR] cargo/rustc is required to build Rweezy OS (Rust build system)." >&2
  echo "Install Rust via rustup: https://rustup.rs" >&2
  exit 1
fi

# Build the orchestrator in release mode for speed on repeated runs.
cargo build --release -p rweezy-build --manifest-path "$ROOT/Cargo.toml"

exec "$ROOT/target/release/rweezy-build" build
