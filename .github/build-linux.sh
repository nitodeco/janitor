#!/usr/bin/env bash
set -euo pipefail

targets=(aarch64-unknown-linux-musl x86_64-unknown-linux-musl)
rustup target add "${targets[@]}"
mkdir -p target/dist

for target in "${targets[@]}"; do
  RUSTFLAGS="-C linker=rust-lld" cargo build --locked --release --target "$target"
  tar -czf "target/dist/janitor-$target.tar.gz" -C "target/$target/release" janitor
done
