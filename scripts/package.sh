#!/bin/sh
# Packs the release build into dist/damast-linux-x86_64.tar.gz plus a .sha256 file.
# The name has no version, so .../releases/latest/download/damast-linux-x86_64.tar.gz always works.
# Used by the release workflow; also works locally after `cargo build --release`.
set -eu

version=${1:?usage: scripts/package.sh VERSION}
name="damast-linux-x86_64"

rm -rf dist
mkdir -p "dist/$name"
cp target/release/damast "dist/$name/"
strip "dist/$name/damast" 2>/dev/null || true
cp README.md CHANGELOG.md LICENSE-MIT LICENSE-APACHE "dist/$name/"
echo "$version" > "dist/$name/VERSION"

cd dist
tar -czf "$name.tar.gz" "$name"
sha256sum "$name.tar.gz" > "$name.tar.gz.sha256"
rm -rf "$name"
ls -l
