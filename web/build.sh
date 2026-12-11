#!/bin/sh
# builds the wasm package into web/pkg. needs the wasm32 target and a
# wasm-bindgen-cli that matches the wasm-bindgen version in Cargo.lock:
#   rustup target add wasm32-unknown-unknown
#   cargo install wasm-bindgen-cli --version <same as Cargo.lock>
set -e
cd "$(dirname "$0")/.."
cargo build --release --lib --target wasm32-unknown-unknown --features wasm
wasm-bindgen --target web --out-dir web/pkg target/wasm32-unknown-unknown/release/dosecore.wasm
echo "built web/pkg. serve it with: python3 -m http.server -d web 8000"
