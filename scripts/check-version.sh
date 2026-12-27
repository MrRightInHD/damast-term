#!/bin/sh
# Prints the version from Cargo.toml. In a tag build (GITHUB_REF_NAME = v…) it fails
# when the tag doesn't match, so a release can't go out with the wrong version.
set -eu

version=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
case "${GITHUB_REF_NAME:-}" in
  v*)
    if [ "v$version" != "$GITHUB_REF_NAME" ]; then
      echo "Tag $GITHUB_REF_NAME does not match version $version in Cargo.toml" >&2
      exit 1
    fi
    ;;
esac
echo "$version"
