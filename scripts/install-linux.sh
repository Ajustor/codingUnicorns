#!/usr/bin/env bash
#
# Install (or update) Coding Unicorns on Linux (x86_64) from the terminal:
#
#     curl -fsSL https://ajustor.github.io/codingUnicorns/install-linux.sh | bash
#
# What it does:
#   1. reads the latest release from the download site (latest.json),
#   2. downloads the AppImage and checks its SHA-256,
#   3. puts it in ~/Applications (CU_INSTALL_DIR to change it), where the app
#      updates itself in place afterwards,
#   4. adds Coding Unicorns to the applications menu (a .desktop entry),
#   5. puts the `cu` command on the PATH, the way the app itself does
#      (src/cli_link.rs): a link in ~/.local/bin, added to the shell's startup
#      file when missing.
#
# Run it again to update; the in-app updater keeps it current afterwards.
set -euo pipefail

BASE_URL="${CU_BASE_URL:-https://ajustor.github.io/codingUnicorns}"
INSTALL_DIR="${CU_INSTALL_DIR:-$HOME/Applications}"
ASSET="coding-unicorns-linux-x64.AppImage"
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
# Same marker as src/cli_link.rs, so the app recognises the line and never adds it twice.
PROFILE_MARKER='# Added by Coding Unicorns: the `cu` command'

say() { printf '\033[1m==>\033[0m %s\n' "$*"; }
die() { printf 'Error: %s\n' "$*" >&2; exit 1; }

[ "$(uname -s)" = Linux ] || die "this script is for Linux (macOS: install-macos.sh)."
[ "$(uname -m)" = x86_64 ] || die "only x86_64 is supported."
command -v curl > /dev/null || die "curl is required."
command -v sha256sum > /dev/null || die "sha256sum is required."

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# --- Find the latest release -------------------------------------------------
say "Looking for the latest version"
curl -fsSL "$BASE_URL/latest.json" -o "$work/latest.json" ||
  die "could not reach $BASE_URL/latest.json"
# latest.json is written by jq, one field per line: no jq or python needed.
version=$(sed -n 's/^ *"version": *"\([^"]*\)".*/\1/p' "$work/latest.json" | head -n1)
[ -n "$version" ] || die "latest.json has no version"
read -r url sha < <(awk -v asset="$ASSET" '
  $0 ~ "\"name\": *\"" asset "\"" { found = 1; next }
  found && /"url":/    { u = $0; sub(/.*"url": *"/, "", u); sub(/".*/, "", u) }
  found && /"sha256":/ { s = $0; sub(/.*"sha256": *"/, "", s); sub(/".*/, "", s) }
  found && /}/         { print u, s; exit }
' "$work/latest.json") || true
[ -n "${url:-}" ] && [ -n "${sha:-}" ] || die "version $version has no $ASSET"

# --- Download and check ------------------------------------------------------
say "Downloading Coding Unicorns $version"
curl -fL --progress-bar "$url" -o "$work/$ASSET"
actual=$(sha256sum "$work/$ASSET" | cut -d' ' -f1)
[ "$actual" = "$sha" ] || die "checksum mismatch for $ASSET (expected $sha, got $actual)"

# --- Install the AppImage ----------------------------------------------------
if pgrep -x coding-unicorns > /dev/null 2>&1; then
  say "Coding Unicorns is running: restart it to use the new version"
fi
app="$INSTALL_DIR/$ASSET"
say "Installing into $app"
mkdir -p "$INSTALL_DIR"
chmod +x "$work/$ASSET"
# mv over the old file: a running copy keeps its (now unlinked) image.
mv -f "$work/$ASSET" "$app"

# --- Applications menu -------------------------------------------------------
icon_dir="$DATA_HOME/icons/hicolor/256x256/apps"
apps_dir="$DATA_HOME/applications"
mkdir -p "$icon_dir" "$apps_dir"
curl -fsSL "$BASE_URL/icon.png" -o "$icon_dir/coding-unicorns.png" ||
  say "Could not fetch the icon: the menu entry will have none"
cat > "$apps_dir/coding-unicorns.desktop" << EOF
[Desktop Entry]
Type=Application
Name=Coding Unicorns
GenericName=Code Editor
Comment=Lightweight IDE with an integrated terminal, Git and Claude
Exec="$app" %F
Icon=coding-unicorns
Terminal=false
Categories=Development;IDE;
StartupWMClass=coding-unicorns
EOF
command -v update-desktop-database > /dev/null && update-desktop-database "$apps_dir" 2> /dev/null || true

# --- Put `cu` on the PATH ----------------------------------------------------
bin_dir="$HOME/.local/bin"
mkdir -p "$bin_dir"
link="$bin_dir/cu"
# Like src/cli_link.rs: a `cu` that isn't ours (a file, or a live link to
# another program) is never replaced.
ours=true
if [ -L "$link" ]; then
  case "$(basename "$(readlink "$link")")" in
    coding-unicorns*) ;;
    *) [ -e "$link" ] && ours=false ;;
  esac
elif [ -e "$link" ]; then
  ours=false
fi
if $ours; then
  ln -sfn "$app" "$link"
  say "Linked $link -> $app"
else
  say "$link belongs to another program: left as is (cu not installed)"
fi

case ":$PATH:" in
  *":$bin_dir:"*) ;;
  *)
    case "$(basename "${SHELL:-}")" in
      zsh) profile="$HOME/.zshrc" line="export PATH=\"$bin_dir:\$PATH\"" ;;
      bash) profile="$HOME/.bashrc" line="export PATH=\"$bin_dir:\$PATH\"" ;;
      fish) profile="$HOME/.config/fish/conf.d/coding-unicorns.fish"
        line="fish_add_path --global \"$bin_dir\"" ;;
      *) profile="" line="" ;;
    esac
    if [ -z "$profile" ]; then
      say "Add $bin_dir to your PATH to use cu"
    elif ! grep -qxF "$line" "$profile" 2> /dev/null; then
      mkdir -p "$(dirname "$profile")"
      printf '\n%s\n%s\n' "$PROFILE_MARKER" "$line" >> "$profile"
      say "Added $bin_dir to the PATH in $profile (open a new terminal)"
    fi
    ;;
esac

# AppImages need FUSE 2 to start.
ldconfig=$(command -v ldconfig || echo /sbin/ldconfig)
# No `grep -q` here: it closes the pipe early and pipefail reports ldconfig's SIGPIPE.
if [ -x "$ldconfig" ] && ! "$ldconfig" -p 2> /dev/null | grep 'libfuse\.so\.2' > /dev/null; then
  say "FUSE 2 seems missing: install it if the app does not start"
  say "  (Debian/Ubuntu: sudo apt install libfuse2, or libfuse2t64 on Ubuntu 24.04+ — Fedora: sudo dnf install fuse)"
fi

say "Done. Open Coding Unicorns from the applications menu, or run: cu ."
