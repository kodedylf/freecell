#!/usr/bin/env bash
# Builds FreeCell and adds it to your app launcher (current user only).
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release
data="${XDG_DATA_HOME:-$HOME/.local/share}"
install -Dm755 target/release/freecell "$HOME/.local/bin/freecell"
install -Dm644 assets/freecell.svg "$data/icons/hicolor/scalable/apps/freecell.svg"
mkdir -p "$data/applications"
cat > "$data/applications/freecell.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=FreeCell
Comment=FreeCell card game
Exec="$HOME/.local/bin/freecell"
Icon=freecell
Categories=Game;CardGame;
StartupWMClass=freecell
EOF
echo "Installed. Run 'freecell' or find it in your launcher."
