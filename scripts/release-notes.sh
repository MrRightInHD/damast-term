#!/bin/sh
# Prints the CHANGELOG section of one version, followed by install instructions.
set -eu

version=${1:?usage: scripts/release-notes.sh VERSION}
name="damast-linux-x86_64"

awk -v heading="## $version" '
  $0 == heading { found = 1; next }
  found && /^## / { exit }
  found { print }
' CHANGELOG.md

cat <<EOF

## Install

\`\`\`
tar -xzf $name.tar.gz
cd $name
./damast install
\`\`\`

Then start Damast from the application menu. Linux x86_64 only for now.
Check the download: \`sha256sum -c $name.tar.gz.sha256\`
EOF
