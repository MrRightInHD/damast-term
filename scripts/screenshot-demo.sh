#!/usr/bin/env bash
# Prepares a clean demo environment for README screenshots and starts Damast in it.
#
# Damast runs with its own home folder (~/damast-demo by default), so nothing from your
# own config, SSH hosts, hooks or shell history shows up, and nothing of yours is changed.
# The demo folder is recreated on every run, so every screenshot session starts the same.
#
# Usage:  scripts/screenshot-demo.sh            (uses the installed damast)
#         DAMAST_DEMO_SIZE=1600x900 scripts/screenshot-demo.sh
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEMO="${DAMAST_DEMO_DIR:-$HOME/damast-demo}"
SIZE="${DAMAST_DEMO_SIZE:-1400x860}"
BIN="${DAMAST_BIN:-$(command -v damast || true)}"
[[ -z $BIN ]] && BIN="$REPO/target/release/damast"
if [[ ! -x $BIN ]]; then
  echo "damast not found. Run 'damast install' first or build with 'cargo build --release'." >&2
  exit 1
fi

# Only ever delete a folder this script created
if [[ -e $DEMO && ! -e $DEMO/.damast-demo ]]; then
  echo "$DEMO exists and was not created by this script – not touching it." >&2
  exit 1
fi
rm -rf "$DEMO"
mkdir -p "$DEMO"/{.config/damast,.config/fastfetch,.local/state/damast,.local/share,.cache,.ssh,projects}
touch "$DEMO/.damast-demo"
# Real path (e.g. /var/home/… on Bazzite and Silverblue): new panes report their folder as the
# real path, so HOME must match it, otherwise the prompt shows the full path including your user name
DEMO="$(cd "$DEMO" && pwd -P)"
# Universal Blue (Bazzite etc.): no welcome text in the demo shells
touch "$DEMO/.config/no-show-user-motd"
chmod 700 "$DEMO/.ssh"

# --- Damast config -------------------------------------------------------------------------
cat > "$DEMO/.config/damast/config.toml" <<'EOF'
language = "en"
theme = "damast"
prompt = "damast"
font_size = 14
opacity = 1.0
restore_session = false
shell = "/bin/bash"
ai_provider = "ollama"
ai_preview = "never"
EOF

# --- SSH hosts (documentation addresses, they never connect) --------------------------------
cat > "$DEMO/.ssh/config" <<'EOF'
Host web-01
    HostName 198.51.100.21
    User deploy

Host db-01
    HostName 198.51.100.22
    User deploy

Host nas
    HostName 192.0.2.10
    User admin

Host pve-01
    HostName 192.0.2.11
    User root

Host pihole
    HostName 192.0.2.12
    User pi

Host backup
    HostName 203.0.113.5
    User borg
    Port 2222
EOF
chmod 600 "$DEMO/.ssh/config"

now=$(date +%s)
cat > "$DEMO/.local/state/damast/ssh.toml" <<EOF
[hosts."web-01"]
color = "red"
group = "Production"
favorite = true
last_used = $((now - 1800))

[hosts."db-01"]
color = "orange"
group = "Production"
last_used = $((now - 2 * 86400))

[hosts.nas]
color = "green"
group = "Homelab"
favorite = true
last_used = $((now - 3 * 3600))

[hosts."pve-01"]
color = "blue"
group = "Homelab"
last_used = $((now - 86400))

[hosts.pihole]
color = "cyan"
group = "Homelab"
last_used = $((now - 5 * 86400))

[hosts.backup]
last_used = $((now - 12 * 86400))
EOF

# --- Shell: history for suggestions --------------------------------------------------------
cat > "$DEMO/.bash_history" <<'EOF'
cd projects/webshop
git status
./build.sh
./test.sh
git add -A
git commit -m "Add checkout"
git push origin main
docker compose up -d
docker compose logs -f api
ssh web-01
ssh nas
fastfetch
EOF
cat > "$DEMO/.bashrc" <<'EOF'
# Demo shell for screenshots
export PATH="$PATH"
EOF

# --- Demo project ---------------------------------------------------------------------------
P="$DEMO/projects/webshop"
mkdir -p "$P/src" "$P/tests"
cat > "$P/README.md" <<'EOF'
# webshop
A tiny demo shop.
EOF
cat > "$P/src/app.js" <<'EOF'
export function total(cart) {
  return cart.reduce((sum, item) => sum + item.price * item.qty, 0);
}
EOF
cat > "$P/src/db.js" <<'EOF'
export async function connect() {
  return pg.connect({ host: "127.0.0.1", port: 5432 });
}
EOF
cat > "$P/package.json" <<'EOF'
{ "name": "webshop", "version": "1.4.0", "type": "module" }
EOF
cat > "$P/build.sh" <<'EOF'
#!/usr/bin/env bash
steps=("Resolving dependencies" "Compiling src/app.js" "Compiling src/db.js" "Bundling assets" "Writing dist/")
for s in "${steps[@]}"; do printf '  \e[36m›\e[0m %s\n' "$s"; sleep 0.3; done
printf '\e[32m✓ Built webshop 1.4.0 in 1.5s\e[0m\n'
EOF
cat > "$P/test.sh" <<'EOF'
#!/usr/bin/env bash
echo "Running 12 tests"
for t in "cart adds items" "cart removes items" "total sums prices" "total handles quantity" \
         "coupon applies 10%" "coupon rejects expired" "search finds products" "search is case-insensitive" \
         "login accepts valid user" "login rejects wrong password" "order history is sorted"; do
  printf '  \e[32m✓\e[0m %s\n' "$t"; sleep 0.05
done
printf '  \e[31m✗ checkout saves order\e[0m\n'
printf '    Error: connect ECONNREFUSED 127.0.0.1:5432\n'
printf '      at Database.connect (src/db.js:2:13)\n'
printf '      at Checkout.save (src/checkout.js:41:9)\n'
printf '\n\e[32m11 passed\e[0m, \e[31m1 failed\e[0m\n'
exit 1
EOF
chmod +x "$P/build.sh" "$P/test.sh"
(
  cd "$P"
  g() { git -c user.name="Demo" -c user.email="demo@example.com" -c init.defaultBranch=main "$@" >/dev/null; }
  g init
  g add README.md package.json && g commit -m "Initial commit"
  g add src/app.js && g commit -m "Add cart total"
  g add src/db.js && g commit -m "Connect to database"
  g add build.sh && g commit -m "Add build script"
  g add test.sh && g commit -m "Add tests"
)

# --- fastfetch with the Damast logo (shown via the Kitty graphics protocol) -----------------
cp "$REPO/assets/icon/damast-256.png" "$DEMO/damast.png"
cat > "$DEMO/.config/fastfetch/config.jsonc" <<EOF
{
  "logo": { "type": "kitty-direct", "source": "$DEMO/damast.png", "width": 22, "height": 10,
            "padding": { "top": 1, "left": 1, "right": 3 } },
  "modules": ["os", "kernel", "shell", "terminal", "cpu", "gpu", "memory", "break", "colors"]
}
EOF

echo "Demo ready in $DEMO – starting Damast (${SIZE})."
cd "$DEMO"
# English program output too (git, ls, …), independent of the system language
exec env -u LANGUAGE -u LC_MESSAGES LANG=C.UTF-8 LC_ALL=C.UTF-8 HOME="$DEMO" \
  XDG_CONFIG_HOME="$DEMO/.config" XDG_STATE_HOME="$DEMO/.local/state" \
  XDG_DATA_HOME="$DEMO/.local/share" XDG_CACHE_HOME="$DEMO/.cache" \
  HISTFILE="$DEMO/.bash_history" \
  DAMAST_PROMPT_HOST="demo@damast" DAMAST_WINDOW_SIZE="$SIZE" \
  "$BIN"
