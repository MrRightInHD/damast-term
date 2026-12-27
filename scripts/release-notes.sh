#!/bin/sh
# Prints the CHANGELOG section of one version, followed by install instructions.
set -eu

version=${1:?usage: scripts/release-notes.sh VERSION}
base="https://github.com/MrRightInHD/damast-term/releases/latest/download"

awk -v heading="## $version" '
  $0 == heading { found = 1; next }
  found && /^## / { exit }
  found { print }
' CHANGELOG.md

cat <<EOF

## Install

**Linux** (x86_64, glibc 2.35 or newer):

\`\`\`
curl -LO $base/damast-linux-x86_64.tar.gz
tar -xzf damast-linux-x86_64.tar.gz
cd damast-linux-x86_64
./damast install
\`\`\`

**macOS** (10.15 or newer, Intel and Apple Silicon):

\`\`\`
curl -LO $base/damast-macos.zip
unzip -q damast-macos.zip
Damast.app/Contents/MacOS/damast install
\`\`\`

Then start Damast from the application menu (Linux) or from Spotlight (macOS).
Downloaded with a browser on macOS? The app isn't signed by Apple, see the README.
Check a download: \`sha256sum -c FILE.sha256\` (macOS: \`shasum -a 256 -c FILE.sha256\`)
EOF
