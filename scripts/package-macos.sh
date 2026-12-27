#!/bin/sh
# Packs the macOS release builds (Intel and Apple Silicon) into one Damast.app and zips it:
# dist/damast-macos.zip plus a .sha256 file. Runs on macOS (used by the release workflow).
set -eu

version=${1:?usage: scripts/package-macos.sh VERSION}

rm -rf dist
mkdir -p dist/universal

# One program for both processor types
lipo -create -output dist/universal/damast \
  target/x86_64-apple-darwin/release/damast \
  target/aarch64-apple-darwin/release/damast

# Damast builds its own app folder (Info.plist, icon), the same way `damast install` does
dist/universal/damast make-app dist
rm -rf dist/universal

# Ad-hoc signature: not from Apple, but required for apps on Apple Silicon
codesign --force --deep --sign - dist/Damast.app

cd dist
ditto -c -k --keepParent Damast.app damast-macos.zip
shasum -a 256 damast-macos.zip > damast-macos.zip.sha256
rm -rf Damast.app
echo "Damast $version for macOS:"
ls -l
