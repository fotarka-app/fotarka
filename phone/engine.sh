#!/bin/sh
# For GitHub's Macs: the engine for the app, its tests and its simulator, kept in made.tar. It takes a quarter of an hour, and is only built again when it changed.
set -e
cd "$(dirname "$0")/.."
if [ ! -f made.tar ]; then
    cd source/engine
    cargo test --release --locked -p fotarka_phone 2>&1 | tail -8
    cargo build --release --locked --bin fka 2>&1 | tail -2
    export IPHONEOS_DEPLOYMENT_TARGET=16.0
    for t in aarch64-apple-darwin aarch64-apple-ios aarch64-apple-ios-sim; do
        rustup target add $t
        cargo build --release --locked -q -p fotarka_phone --target $t
    done
    cd ../..
    tar -cf made.tar source/engine/target/*/release/libfotarka_phone.a source/engine/target/release/fka
fi
tar -xf made.tar
