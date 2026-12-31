#!/bin/sh
# Build immutable direct and swap variants from the same reviewed source.
# Pass "testnet" to produce the testnet harness variants (otc-*-testnet.wasm).
set -eu
cd "$(dirname "$0")/../otc/contracts/near"
dir=target/wasm32-unknown-unknown/release
variant=${1:-mainnet}
cargo=${CARGO_BIN:-cargo}
case "$variant" in
    mainnet) suffix=''; prefix='' ;;
    testnet) suffix='-testnet'; prefix='testnet' ;;
    *) echo "usage: $0 [mainnet|testnet]" >&2; exit 2 ;;
esac
for mode in direct swap; do
    features=$prefix
    if [ "$mode" = swap ]; then
        features="${features:+$features,}swap"
    fi
    if [ -n "$features" ]; then
        "$cargo" build --locked --release --target wasm32-unknown-unknown --features "$features"
    else
        "$cargo" build --locked --release --target wasm32-unknown-unknown
    fi
    cp "$dir/otc_intents.wasm" "target/otc-$mode$suffix.wasm"
done
if [ "$variant" = testnet ]; then
    "$cargo" build --locked --release --target wasm32-unknown-unknown \
        --manifest-path test-contracts/Cargo.toml --target-dir target
fi
