#!/bin/sh
# Genera la app en dist/. Requiere: rustup target add wasm32-unknown-unknown
set -e
cargo build --release --lib --target wasm32-unknown-unknown
rm -rf dist
cp -r web dist
cp target/wasm32-unknown-unknown/release/cherrypaint.wasm dist/
