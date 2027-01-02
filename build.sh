#!/bin/sh
# Builds Fotarka for Linux: the package for Ubuntu and Debian (dist/fotarka_VERSION_amd64.deb),
# and the command-line program alone (dist/fotarka-VERSION-linux-x86_64.tar.gz)
# Needs Rust (https://rustup.rs) and a C compiler for linking (Ubuntu: sudo apt install gcc).
set -e
cd "$(dirname "$0")"
here=$(pwd)
(cd source/engine && cargo build --release --locked --bin fka)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' source/engine/Cargo.toml | head -1)
name=fotarka-$version-$(uname -s | tr '[:upper:]' '[:lower:]')-$(uname -m)
mkdir -p "dist/$name"
cp "${CARGO_TARGET_DIR:-$here/source/engine/target}/release/fka" LICENSE README.md setup/linux/copyright "dist/$name/"
strip "dist/$name/fka" 2>/dev/null || true
tar -C dist -czf "dist/$name.tar.gz" "$name"
echo "dist/$name.tar.gz"
if command -v dpkg-deb >/dev/null; then
    python3 setup/linux/deb.py "dist/$name/fka" dist
fi
