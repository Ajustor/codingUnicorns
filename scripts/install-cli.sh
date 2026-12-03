#!/usr/bin/env bash
#
# Installs the "cu" CLI alias for Coding Unicorns.
#
# Creates a symlink so you can open the IDE from any terminal:
#
#     cu .              # open current directory
#     cu path/to/folder # open a specific folder
#
# The script looks for coding-unicorns in:
#   1. ~/.cargo/bin  (cargo install)
#   2. /usr/local/bin
#   3. Anywhere in PATH
#   4. The macOS app (/Applications or ~/Applications, installed from the .dmg)
#   5. The Linux AppImage (~/Applications, ~/Downloads, ~/Téléchargements, ~)
#
# Or pass the binary / AppImage to link:  scripts/install-cli.sh ~/Apps/coding-unicorns-linux-x64.AppImage
#
# The folder of the link is added to the shell's PATH (bash, zsh, fish) when it
# isn't on it yet; NO_MODIFY_PATH=1 leaves the shell's startup file alone.
#
set -euo pipefail

# --- Locate the binary -------------------------------------------------------
BIN=""
LINK_DIR=""
if [ $# -gt 0 ]; then
  if [ ! -f "$1" ]; then
    echo "Error: $1 not found." >&2
    exit 1
  fi
  chmod +x "$1"
  BIN="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
  LINK_DIR="$HOME/.local/bin"
fi
[ -n "$BIN" ] || for candidate in "$HOME/.cargo/bin/coding-unicorns" "/usr/local/bin/coding-unicorns"; do
  if [ -x "$candidate" ]; then
    BIN="$candidate"
    break
  fi
done

if [ -z "$BIN" ]; then
  BIN="$(command -v coding-unicorns 2>/dev/null || true)"
fi

if [ -z "$BIN" ]; then
  for app in "/Applications/Coding Unicorns.app" "$HOME/Applications/Coding Unicorns.app"; do
    if [ -x "$app/Contents/MacOS/coding-unicorns" ]; then
      BIN="$app/Contents/MacOS/coding-unicorns"
      # Never inside the bundle (it would break its signature): /usr/local/bin
      # when writable, else ~/.local/bin.
      if [ -w /usr/local/bin ]; then LINK_DIR=/usr/local/bin; else LINK_DIR="$HOME/.local/bin"; fi
      break
    fi
  done
fi

if [ -z "$BIN" ] && [ "$(uname -s)" = Linux ]; then
  for dir in "$HOME/Applications" "$HOME/Apps" "$HOME/.local/bin" "$HOME/Downloads" "$HOME/Téléchargements" "$HOME"; do
    for app in "$dir"/coding-unicorns*.AppImage; do
      if [ -f "$app" ]; then
        chmod +x "$app"
        BIN="$app"
        LINK_DIR="$HOME/.local/bin"
        break 2
      fi
    done
  done
fi

if [ -z "$BIN" ]; then
  echo "Error: coding-unicorns not found. Install the app first (cargo install --path .),
  or pass the path of the AppImage: $0 path/to/coding-unicorns-linux-x64.AppImage." >&2
  exit 1
fi

BIN_DIR="${LINK_DIR:-$(dirname "$BIN")}"
mkdir -p "$BIN_DIR"

# --- Create symlink -----------------------------------------------------------
LINK="$BIN_DIR/cu"
if [ -L "$LINK" ] || [ -e "$LINK" ]; then
  echo "Updating existing $LINK"
  rm -f "$LINK"
fi

ln -s "$BIN" "$LINK"
echo "Created symlink: $LINK -> $BIN"

# --- Verify PATH --------------------------------------------------------------
# Not on the PATH: add it in the startup file of the user's shell, once (as the
# app does itself, src/cli_link.rs).
add_to_path() {
  local line rc
  line="export PATH=\"$BIN_DIR:\$PATH\""
  case "$(basename "${SHELL:-}")" in
    zsh) rc="$HOME/.zshrc" ;;
    bash) if [ "$(uname -s)" = Darwin ]; then rc="$HOME/.bash_profile"; else rc="$HOME/.bashrc"; fi ;;
    fish) rc="$HOME/.config/fish/conf.d/coding-unicorns.fish"; line="fish_add_path --global \"$BIN_DIR\"" ;;
    *) return 1 ;;
  esac
  if [ ! -f "$rc" ] || ! grep -qxF "$line" "$rc"; then
    mkdir -p "$(dirname "$rc")"
    printf '\n# Added by Coding Unicorns: the `cu` command\n%s\n' "$line" >> "$rc"
  fi
  echo "Added $BIN_DIR to the PATH in $rc: open a new terminal, then run:  cu <path>"
}

case ":$PATH:" in
  *":$BIN_DIR:"*) echo "Done! You can now run:  cu <path>" ;;
  *)
    if [ "${NO_MODIFY_PATH:-0}" = 1 ] || ! add_to_path; then
      echo ""
      echo "Warning: '$BIN_DIR' is not in your PATH."
      echo "Add this to your shell profile (~/.bashrc, ~/.zshrc, etc.):"
      echo ""
      echo "    export PATH=\"$BIN_DIR:\$PATH\""
      echo ""
    fi
    ;;
esac
