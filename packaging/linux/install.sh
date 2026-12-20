#!/usr/bin/env bash
set -euo pipefail

# Per-user Linux installer for Runecall.
# Installs system build libraries and optional runtime helpers (Arch/CachyOS,
# Debian/Ubuntu, Fedora), builds the release binary, and installs the binary,
# desktop entry, and icon under XDG user directories.

REPO_ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
BIN_DIR="${RUNECALL_BIN_DIR:-$HOME/.local/bin}"
DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}"
CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}"

DEPS_ONLY=0
SKIP_DEPS=0
UNINSTALL=0
AUTO_YES=0
WITH_WAYLAND=0
WITH_X11=0

usage() {
  cat <<'EOF'
Usage: ./packaging/linux/install.sh [options]

Options:
  -h, --help         Show this help text and exit.
      --deps-only    Install system dependencies only (do not build or install Runecall).
      --skip-deps    Skip package-manager dependency installation.
      --wayland      Install Wayland runtime helpers.
      --x11          Install X11 runtime helpers (can be combined with --wayland).
  -y, --yes          Assume yes for package-manager prompts.
      --bin-dir DIR  Install the binary into DIR (default: ~/.local/bin).
      --uninstall    Remove the installed binary, .desktop entry, icon, and autostart entry.
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    -h|--help)
      usage
      exit 0
      ;;
    --deps-only)
      DEPS_ONLY=1
      shift
      ;;
    --skip-deps)
      SKIP_DEPS=1
      shift
      ;;
    --wayland)
      WITH_WAYLAND=1
      shift
      ;;
    --x11)
      WITH_X11=1
      shift
      ;;
    -y|--yes)
      AUTO_YES=1
      shift
      ;;
    --bin-dir)
      if [[ $# -lt 2 || -z "${2:-}" ]]; then
        echo "error: --bin-dir requires a directory argument." >&2
        exit 1
      fi
      BIN_DIR="$2"
      shift 2
      ;;
    --uninstall)
      UNINSTALL=1
      shift
      ;;
    *)
      echo "error: unknown option: $1" >&2
      usage >&2
      exit 1
      ;;
  esac
done

refresh_desktop_caches() {
  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$DATA_DIR/applications" >/dev/null 2>&1 || true
  fi
  if command -v gtk-update-icon-cache >/dev/null 2>&1 && [[ -d "$DATA_DIR/icons/hicolor" ]]; then
    gtk-update-icon-cache -f -t "$DATA_DIR/icons/hicolor" >/dev/null 2>&1 || true
  fi
}

if [[ $UNINSTALL -eq 1 ]]; then
  echo "Stopping Runecall if running..."
  "$BIN_DIR/runecall" quit 2>/dev/null || true

  echo "Removing installed Runecall files..."
  rm -f \
    "$BIN_DIR/runecall" \
    "$DATA_DIR/applications/runecall.desktop" \
    "$CONFIG_DIR/autostart/runecall.desktop" \
    "$DATA_DIR/icons/hicolor/256x256/apps/runecall.png"

  refresh_desktop_caches
  echo "Runecall uninstalled."
  exit 0
fi

# Auto-detect session type when neither --wayland nor --x11 is passed.
if [[ $WITH_WAYLAND -eq 0 && $WITH_X11 -eq 0 ]]; then
  if [[ "${XDG_SESSION_TYPE:-}" == "x11" ]] || { [[ -n "${DISPLAY:-}" ]] && [[ -z "${WAYLAND_DISPLAY:-}" ]]; }; then
    WITH_X11=1
  else
    WITH_WAYLAND=1
  fi
fi

SUDO=()
if [[ ${EUID:-$(id -u)} -ne 0 ]]; then
  if command -v sudo >/dev/null 2>&1; then
    SUDO=(sudo)
  fi
fi

install_deps_pacman() {
  local -a build_pkgs=(wayland libxkbcommon fontconfig dbus pkgconf)
  local -a opt_pkgs=()
  local -a available_opt=()
  local -a flags=(--needed)
  [[ $AUTO_YES -eq 1 ]] && flags+=(--noconfirm)

  if [[ $WITH_WAYLAND -eq 1 ]]; then
    opt_pkgs+=(
      wl-clipboard grim slurp hyprpicker tesseract tesseract-data-eng
      libpulse wireplumber playerctl brightnessctl ddcutil wtype
      librsvg imagemagick glib2 curl libsecret
    )
  fi
  if [[ $WITH_X11 -eq 1 ]]; then
    opt_pkgs+=(xclip maim xcolor wmctrl xdotool)
  fi

  for pkg in "${opt_pkgs[@]}"; do
    if pacman -Si "$pkg" >/dev/null 2>&1; then
      available_opt+=("$pkg")
    else
      echo "note: optional package '$pkg' not found in pacman repositories; skipping."
    fi
  done

  echo "Installing Arch/CachyOS dependencies via pacman..."
  "${SUDO[@]}" pacman -S "${flags[@]}" "${build_pkgs[@]}" "${available_opt[@]}"
}

install_deps_apt() {
  local -a build_pkgs=(libwayland-dev libxkbcommon-dev libfontconfig1-dev libdbus-1-dev pkg-config)
  local -a opt_pkgs=()
  local -a available_opt=()
  local -a flags=()
  [[ $AUTO_YES -eq 1 ]] && flags+=(-y)

  if [[ $WITH_WAYLAND -eq 1 ]]; then
    opt_pkgs+=(
      wl-clipboard grim slurp tesseract-ocr tesseract-ocr-eng
      pulseaudio-utils wireplumber playerctl brightnessctl ddcutil wtype
      librsvg2-bin imagemagick libglib2.0-bin curl libsecret-tools
    )
  fi
  if [[ $WITH_X11 -eq 1 ]]; then
    opt_pkgs+=(xclip maim wmctrl xdotool)
  fi

  echo "Updating apt package index..."
  "${SUDO[@]}" apt-get update

  for pkg in "${opt_pkgs[@]}"; do
    if apt-cache show "$pkg" >/dev/null 2>&1; then
      available_opt+=("$pkg")
    else
      echo "note: optional package '$pkg' not found in apt repositories; skipping."
    fi
  done

  echo "Installing Debian/Ubuntu build libraries via apt-get..."
  "${SUDO[@]}" apt-get install "${flags[@]}" "${build_pkgs[@]}"

  if [[ ${#available_opt[@]} -gt 0 ]]; then
    echo "Installing Debian/Ubuntu optional runtime helpers via apt-get..."
    "${SUDO[@]}" apt-get install "${flags[@]}" "${available_opt[@]}"
  fi
}

install_deps_dnf() {
  local -a build_pkgs=(wayland-devel libxkbcommon-devel fontconfig-devel dbus-devel pkgconf-pkg-config)
  local -a opt_pkgs=()
  local -a flags=()
  [[ $AUTO_YES -eq 1 ]] && flags+=(-y)

  if [[ $WITH_WAYLAND -eq 1 ]]; then
    opt_pkgs+=(
      wl-clipboard grim slurp tesseract tesseract-langpack-eng
      pulseaudio-utils wireplumber playerctl brightnessctl ddcutil wtype
      librsvg2-tools ImageMagick glib2 curl libsecret
    )
  fi
  if [[ $WITH_X11 -eq 1 ]]; then
    opt_pkgs+=(xclip maim wmctrl xdotool)
  fi

  echo "Installing Fedora build libraries via dnf..."
  "${SUDO[@]}" dnf install "${flags[@]}" "${build_pkgs[@]}"

  if [[ ${#opt_pkgs[@]} -gt 0 ]]; then
    echo "Installing Fedora optional runtime helpers via dnf..."
    if ! "${SUDO[@]}" dnf install "${flags[@]}" --skip-unavailable "${opt_pkgs[@]}"; then
      echo "warning: some optional Fedora packages could not be installed; continuing." >&2
    fi
  fi
}

install_deps() {
  if command -v pacman >/dev/null 2>&1; then
    install_deps_pacman
  elif command -v apt-get >/dev/null 2>&1; then
    install_deps_apt
  elif command -v dnf >/dev/null 2>&1; then
    install_deps_dnf
  else
    cat >&2 <<'EOF'
warning: could not detect a supported package manager (pacman, apt-get, dnf).
Please install these dependencies manually:
  Build:   wayland, libxkbcommon, fontconfig, dbus, pkg-config headers
  Wayland: wl-clipboard, grim, slurp, hyprpicker (Hyprland), tesseract (+ eng data),
           pactl/wpctl, playerctl, brightnessctl, ddcutil, wtype,
           rsvg-convert, imagemagick, gio/glib, curl, secret-tool
  X11:     xclip (or xsel), maim, xcolor (or grabc), wmctrl, xdotool
EOF
  fi
}

if [[ $SKIP_DEPS -eq 0 ]]; then
  install_deps
fi

if [[ $DEPS_ONLY -eq 1 ]]; then
  echo "Dependency installation complete."
  exit 0
fi

# Locate cargo (PATH or default rustup install path).
if command -v cargo >/dev/null 2>&1; then
  CARGO="$(command -v cargo)"
elif [[ -x "$HOME/.cargo/bin/cargo" ]]; then
  CARGO="$HOME/.cargo/bin/cargo"
else
  cat >&2 <<'EOF'
error: cargo not found.
Install Rust via rustup first:
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
EOF
  exit 1
fi

echo "Building Runecall release binary..."
"$CARGO" build --release --manifest-path "$REPO_ROOT/Cargo.toml"

if [[ -x "$BIN_DIR/runecall" ]]; then
  echo "Stopping existing Runecall instance..."
  "$BIN_DIR/runecall" quit 2>/dev/null || true
fi

echo "Installing binary to $BIN_DIR/runecall..."
install -Dm755 "$REPO_ROOT/target/release/runecall" "$BIN_DIR/runecall"

echo "Installing desktop entry to $DATA_DIR/applications/runecall.desktop..."
mkdir -p "$DATA_DIR/applications"
sed "s|^Exec=runecall open$|Exec=$BIN_DIR/runecall open|" \
  "$REPO_ROOT/packaging/linux/runecall.desktop" \
  > "$DATA_DIR/applications/runecall.desktop"

if command -v magick >/dev/null 2>&1 && [[ -f "$REPO_ROOT/icons/icon.ico" ]]; then
  echo "Installing application icon to $DATA_DIR/icons/hicolor/256x256/apps/runecall.png..."
  mkdir -p "$DATA_DIR/icons/hicolor/256x256/apps"
  magick "$REPO_ROOT/icons/icon.ico[-1]" -resize 256x256 \
    "$DATA_DIR/icons/hicolor/256x256/apps/runecall.png" || true
fi

refresh_desktop_caches

echo "Runecall installed successfully."
case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *)
    echo "note: $BIN_DIR is not currently in your PATH. Add it to your shell profile to run 'runecall' directly."
    ;;
esac
echo "Launch it with: $BIN_DIR/runecall open"
