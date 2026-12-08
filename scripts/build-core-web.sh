#!/usr/bin/env bash
set -euo pipefail
rustup target add wasm32-unknown-unknown
if ! command -v wasm-bindgen >/dev/null || [ "$(wasm-bindgen --version)" != 'wasm-bindgen 0.2.130' ]; then
  cargo install wasm-bindgen-cli --version 0.2.130 --locked
fi
RUSTFLAGS='--cfg getrandom_backend="wasm_js"' cargo build --locked --release -p tektalk-client-core --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir clients/web/core target/wasm32-unknown-unknown/release/tektalk_client_core.wasm
