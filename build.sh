#!/bin/sh
# Builds Fotarka for Linux or macOS.
# Linux: the package for Ubuntu and Debian (dist/fotarka_VERSION_amd64.deb),
# and the command-line program alone (dist/fotarka-VERSION-linux-x86_64.tar.gz)
# macOS: the command-line program, for Apple and Intel processors in one (dist/fotarka-VERSION-macos.tar.gz),
# and the app for the processor of this Mac (dist/Fotarka.app and a .dmg), if Python has Pillow and PyInstaller
# Needs Rust (https://rustup.rs) and a C compiler for linking (Ubuntu: sudo apt install gcc; macOS: xcode-select --install).
set -e
cd "$(dirname "$0")"
here=$(pwd)
out=${CARGO_TARGET_DIR:-$here/source/engine/target}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' source/engine/Cargo.toml | head -1)
if [ "$(uname -s)" = Darwin ]; then
    name=fotarka-$version-macos
    rustup target add aarch64-apple-darwin x86_64-apple-darwin
    (cd source/engine && MACOSX_DEPLOYMENT_TARGET=11.0 cargo build --release --locked --bin fka --target aarch64-apple-darwin)
    (cd source/engine && MACOSX_DEPLOYMENT_TARGET=10.15 cargo build --release --locked --bin fka --target x86_64-apple-darwin)
    mkdir -p "dist/$name"
    lipo -create "$out/aarch64-apple-darwin/release/fka" "$out/x86_64-apple-darwin/release/fka" -output "dist/$name/fka"
    strip "dist/$name/fka"
    codesign --force --sign - "dist/$name/fka" # by nobody: Apple processors run nothing that isn't signed at all
else
    (cd source/engine && cargo build --release --locked --bin fka)
    name=fotarka-$version-$(uname -s | tr '[:upper:]' '[:lower:]')-$(uname -m)
    mkdir -p "dist/$name"
    cp "$out/release/fka" "dist/$name/"
    strip "dist/$name/fka" 2>/dev/null || true
fi
cp LICENSE README.md setup/linux/copyright "dist/$name/"
tar -C dist -czf "dist/$name.tar.gz" "$name"
echo "dist/$name.tar.gz"
if [ "$(uname -s)" = Darwin ] && python3 -c "import PIL, PyInstaller, tkinter" 2>/dev/null; then
    python3 setup/mac/app.py "dist/$name/fka" dist
fi
if command -v dpkg-deb >/dev/null; then
    python3 setup/linux/deb.py "dist/$name/fka" dist
fi
