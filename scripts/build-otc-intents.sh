#!/bin/sh
# Build immutable direct and swap variants from the same reviewed source.
set -eu
cd "$(dirname "$0")/../contracts/otc-intents"
dir=target/wasm32-unknown-unknown/release
for mode in direct swap; do
    features=''
    if [ "$mode" = swap ]; then features=swap; fi
    cargo build --locked --release --target wasm32-unknown-unknown --features "$features"
    cp "$dir/otc_intents.wasm" "target/otc-$mode.wasm"
done
