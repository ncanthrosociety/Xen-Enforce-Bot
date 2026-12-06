#!/usr/bin/env bash
# Checks the Rust program in a container: formatting, clippy with warnings as errors, then tests.
# Needs only Docker. Usage: ./tests/rust.sh [extra cargo test arguments]
set -euo pipefail
cd "$(dirname "$0")/.."

IMAGE="rust:$(sed -n 's/^channel = "\(.*\)"/\1/p' app/rust-toolchain.toml)-slim"

# Named volumes keep downloaded crates, the toolchain and build output between runs.
docker run --rm \
    -v "$PWD/app:/app" \
    -v xeb-cargo:/usr/local/cargo/registry \
    -v xeb-rustup:/usr/local/rustup \
    -v xeb-target:/app/target \
    -w /app "$IMAGE" sh -euc '
        cargo fmt --check
        cargo clippy --all-targets --locked -- -D warnings
        cargo test --locked "$@"
        # Files made as root inside the container belong to the caller outside.
        chown -R --reference=/app/Cargo.toml /app/Cargo.lock 2>/dev/null || true
    ' sh "$@"
