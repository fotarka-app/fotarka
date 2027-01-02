#!/bin/sh
# Builds the iPhone and iPad app on a Mac with Xcode and Rust. Everything goes to dist/phone.
#   phone/build.sh check      the part without a screen, as a program for this Mac (tests/phone_app.py tries it)
#   phone/build.sh simulator  the app for simulated devices
#   phone/build.sh ipa        the app for real ones, not signed: whoever installs it signs it
set -eu
cd "$(dirname "$0")/.."
here=$(pwd)
out=$here/dist/phone
mkdir -p "$out"
target=${CARGO_TARGET_DIR:-$here/source/engine/target}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' source/engine/Cargo.toml | head -1)
export IPHONEOS_DEPLOYMENT_TARGET=16.0
engine() {
    [ -n "${ENGINE_READY:-}" ] && [ -f "$target/$1/release/libfotarka_phone.a" ] && return
    rustup target add "$1" >/dev/null 2>&1 || true
    (cd source/engine && cargo build --release --locked -q -p fotarka_phone --target "$1")
}
case "${1:-}" in
types)  # only looks for mistakes, without the engine
    set +e
    swiftc -swift-version 5 -typecheck -target arm64-apple-macos13.0 -import-objc-header phone/engine.h phone/Core/*.swift phone/Check/main.swift
    for f in "" "-D TRY"; do
        xcrun --sdk iphonesimulator swiftc -swift-version 5 -typecheck $f -target arm64-apple-ios16.0-simulator -import-objc-header phone/engine.h -module-name Fotarka -parse-as-library phone/Core/*.swift phone/App/*.swift
    done
    ;;
check)
    engine aarch64-apple-darwin
    xcrun --sdk macosx swiftc -swift-version 5 -O -target arm64-apple-macos13.0 -import-objc-header phone/engine.h \
        -L "$target/aarch64-apple-darwin/release" -lfotarka_phone phone/Core/*.swift phone/Check/main.swift -o "$out/check"
    ;;
simulator|ipa)
    if [ "$1" = ipa ]; then
        sdk=iphoneos rust=aarch64-apple-ios triple=arm64-apple-ios16.0 flags=
    else
        sdk=iphonesimulator rust=aarch64-apple-ios-sim triple=arm64-apple-ios16.0-simulator flags="-D TRY"
    fi
    engine $rust
    rm -rf "${out:?}/${sdk:?}"
    top=$out/$sdk/Payload
    app=$top/Fotarka.app
    mkdir -p "$app"
    xcrun --sdk $sdk swiftc -swift-version 5 -O -whole-module-optimization $flags -target $triple -import-objc-header phone/engine.h \
        -L "$target/$rust/release" -lfotarka_phone -module-name Fotarka -parse-as-library phone/Core/*.swift phone/App/*.swift -o "$app/Fotarka"
    python3 phone/bundle.py "$app" "$version" $sdk
    if [ "$1" = ipa ]; then
        (cd "$out/$sdk" && zip -qry "$out/fotarka-$version.ipa" Payload)
        echo "dist/phone/fotarka-$version.ipa"
    else
        codesign --force --sign - "$app"
    fi
    ;;
*)
    sed -n '2,5p' "$0"
    ;;
esac
