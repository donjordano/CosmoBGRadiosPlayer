#!/usr/bin/env bash
# Installs the latest CosmoBGRadiosPlayer release for the current user and adds it to the COSMIC panel.
# Usage: curl -fsSL https://raw.githubusercontent.com/donjordano/CosmoBGRadiosPlayer/main/install.sh | bash
# Remove: curl -fsSL https://raw.githubusercontent.com/donjordano/CosmoBGRadiosPlayer/main/install.sh | bash -s -- --uninstall
set -euo pipefail

REPO="donjordano/CosmoBGRadiosPlayer"
BIN="cosmo-bg-radios-player"
APP_ID="io.github.CosmoBGRadiosPlayer"
BIN_DIR="$HOME/.local/bin"
APPS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
PANEL_CFG="${XDG_CONFIG_HOME:-$HOME/.config}/cosmic/com.system76.CosmicPanel.Panel/v1/plugins_wings"
DEPS=(libxkbcommon0 gstreamer1.0-tools gstreamer1.0-plugins-good gstreamer1.0-plugins-bad
      gstreamer1.0-plugins-ugly gstreamer1.0-libav pulseaudio-utils curl)

say() { printf '\033[1;35m📻 %s\033[0m\n' "$*"; }
die() { printf '\033[1;31m✗ %s\033[0m\n' "$*" >&2; exit 1; }

if [ "${1:-}" = --uninstall ]; then
  rm -f "$BIN_DIR/$BIN" "$APPS_DIR/$APP_ID.desktop"
  rm -rf "${XDG_CONFIG_HOME:-$HOME/.config}/$BIN"
  if [ -f "$PANEL_CFG" ] && grep -q "\"$APP_ID\"" "$PANEL_CFG"; then
    cp "$PANEL_CFG" "$PANEL_CFG.bak"
    sed -i "/^ *\"$APP_ID\",\$/d" "$PANEL_CFG"
  fi
  pkill -x cosmic-panel 2>/dev/null || true
  say "Uninstalled. System packages were left in place."
  exit 0
elif [ -n "${1:-}" ]; then
  die "Unknown option '$1'. Usage: install.sh [--uninstall]"
fi

# The prebuilt binary targets x86_64 with glibc >= 2.39 (Ubuntu / Pop!_OS 24.04+).
[ "$(uname -m)" = x86_64 ] || die "Prebuilt binary is x86_64 only. Build from source: https://github.com/$REPO#b-build-from-source"
glibc=$(ldd --version 2>/dev/null | head -1 | grep -oE '[0-9]+\.[0-9]+$' || echo 0.0)
[ "$(printf '%s\n2.39\n' "$glibc" | sort -V | head -1)" = 2.39 ] \
  || die "glibc $glibc is too old (need 2.39+). Build from source: https://github.com/$REPO#b-build-from-source"

if command -v dpkg >/dev/null && command -v apt-get >/dev/null; then
  missing=()
  for p in "${DEPS[@]}"; do dpkg -s "$p" >/dev/null 2>&1 || missing+=("$p"); done
  if [ ${#missing[@]} -gt 0 ]; then
    say "Installing system packages: ${missing[*]}"
    sudo apt-get install -y "${missing[@]}"
  fi
else
  say "Not a Debian/Ubuntu system: make sure GStreamer (good/bad/ugly/libav), pactl and curl are installed."
fi

# The latest-release page redirects to .../tag/<version>; no API token or jq needed.
tag=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/$REPO/releases/latest")
tag=${tag##*/}
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "Could not find the latest release (got '$tag')."
name="$BIN-$tag-x86_64-linux"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
say "Downloading $tag"
curl -fsSL -o "$tmp/$name.tar.gz" "https://github.com/$REPO/releases/download/$tag/$name.tar.gz"
curl -fsSL -o "$tmp/SHA256SUMS" "https://github.com/$REPO/releases/download/$tag/SHA256SUMS"
(cd "$tmp" && sha256sum -c --quiet SHA256SUMS) || die "Checksum mismatch, aborting."
tar xzf "$tmp/$name.tar.gz" -C "$tmp"

say "Installing to $BIN_DIR"
install -Dm755 "$tmp/$name/$BIN" "$BIN_DIR/$BIN"
mkdir -p "$APPS_DIR"
# Absolute Exec path: the panel doesn't always have ~/.local/bin in its PATH.
sed "s|^Exec=.*|Exec=$BIN_DIR/$BIN|" "$tmp/$name/$APP_ID.desktop" > "$APPS_DIR/$APP_ID.desktop"

if [ -f "$PANEL_CFG" ] && grep -q "\"$APP_ID\"" "$PANEL_CFG"; then
  say "Already in the panel."
elif [ -f "$PANEL_CFG" ] && grep -q '^], \[$' "$PANEL_CFG"; then
  cp "$PANEL_CFG" "$PANEL_CFG.bak"
  # First item of the right-hand wing, i.e. left of the system tray icons.
  sed -i "0,/^], \[\$/s//], [\n    \"$APP_ID\",/" "$PANEL_CFG"
  say "Added to the top panel (previous config saved as plugins_wings.bak)."
else
  say "Add it yourself: Settings → Desktop → Panel → Applets → Add applet → BG Radios"
fi

# Restart the panel so it loads the new binary (cosmic-session brings it straight back).
pkill -x cosmic-panel 2>/dev/null || true
say "Done! Look for the radio icon in your top bar."
