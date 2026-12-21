#!/usr/bin/env bash
set -euo pipefail

# Per-user Linux installer for Runecall.
#
# Release archives contain a prebuilt `runecall` binary beside this script, so installing a
# GitHub release does not require Cargo or system build libraries. When run from a source
# checkout without a sibling binary, the release binary is built with Cargo first.
#
# System package installation runs by default; pass --skip-deps or --no-deps to skip it.

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="${RUNECALL_BIN_DIR:-$HOME/.local/bin}"
DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}"
CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}"
APP_DIR_NAME="runecall"
DESKTOP_FILE="$DATA_DIR/applications/$APP_DIR_NAME.desktop"
ICON_SVG="$DATA_DIR/icons/hicolor/scalable/apps/$APP_DIR_NAME.svg"
ICON_PNG_LEGACY="$DATA_DIR/icons/hicolor/256x256/apps/$APP_DIR_NAME.png"
AUTOSTART_FILE="$CONFIG_DIR/autostart/$APP_DIR_NAME.desktop"
PREBUILT_BIN="$SCRIPT_DIR/runecall"

DEPS_ONLY=0
WITH_DEPS=1
UNINSTALL=0
AUTO_YES=0
WITH_WAYLAND=0
WITH_X11=0

usage() {
  cat <<'EOF'
Usage: ./install.sh [options]

Installs a prebuilt Runecall binary from a release archive, or builds and installs from a
source checkout when no prebuilt binary sits beside this script.

Options:
  -h, --help         Show this help text and exit.
      --with-deps    Install system dependencies (default).
      --deps-only    Install dependencies only; do not build or install Runecall.
      --skip-deps    Do not install system packages; install only Runecall.
      --no-deps      Alias for --skip-deps.
      --wayland      Install Wayland runtime helpers (default on Wayland sessions).
      --x11          Install X11 runtime helpers (can be combined with --wayland).
  -y, --yes          Assume yes for package-manager prompts.
      --bin-dir DIR  Install the binary into DIR (default: ~/.local/bin).
      --uninstall    Remove the installed binary, desktop entry, icon, and autostart entry.
                     User config and data are kept.
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    -h|--help)
      usage
      exit 0
      ;;
    --with-deps)
      WITH_DEPS=1
      shift
      ;;
    --skip-deps|--no-deps)
      WITH_DEPS=0
      shift
      ;;
    --deps-only)
      DEPS_ONLY=1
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
  if command -v update-desktop-database >/dev/null 2>&1 && [[ -d "$DATA_DIR/applications" ]]; then
    update-desktop-database "$DATA_DIR/applications" >/dev/null 2>&1 || true
  fi
  if command -v gtk-update-icon-cache >/dev/null 2>&1 && [[ -d "$DATA_DIR/icons/hicolor" ]]; then
    gtk-update-icon-cache -f -t "$DATA_DIR/icons/hicolor" >/dev/null 2>&1 || true
  fi
}

desktop_exec_quote() {
  local value="$1"
  value="${value//%/%%}"
  if [[ "$value" =~ ^[A-Za-z0-9_./+-]+$ ]]; then
    printf '%s' "$value"
    return
  fi
  # Exec quoting layer, then double backslashes for the desktop-file string layer.
  value="${value//\\/\\\\}"
  value="${value//\"/\\\"}"
  value="${value//\`/\\\`}"
  value="${value//\$/\\\$}"
  value="${value//\\/\\\\}"
  printf '"%s"' "$value"
}

if [[ $UNINSTALL -eq 1 ]]; then
  if [[ -x "$BIN_DIR/runecall" ]]; then
    echo "Stopping Runecall if running..."
    "$BIN_DIR/runecall" quit 2>/dev/null || true
  fi

  echo "Removing installed Runecall files..."
  rm -f \
    "$BIN_DIR/runecall" \
    "$DESKTOP_FILE" \
    "$AUTOSTART_FILE" \
    "$ICON_SVG" \
    "$ICON_PNG_LEGACY"

  refresh_desktop_caches
  echo "Runecall uninstalled. User config and data were kept."
  exit 0
fi

# Detect whether we are installing a prebuilt release archive or building from a checkout.
REPO_ROOT=""
if [[ -f "$SCRIPT_DIR/../../Cargo.toml" && -f "$SCRIPT_DIR/../../src/main.rs" ]]; then
  REPO_ROOT="$(cd -- "$SCRIPT_DIR/../.." && pwd)"
fi

SOURCE_MODE=0
if [[ -f "$PREBUILT_BIN" ]]; then
  SOURCE_MODE=0
elif [[ -n "$REPO_ROOT" ]]; then
  SOURCE_MODE=1
elif [[ $DEPS_ONLY -eq 1 ]]; then
  # Standalone dependency helper: install runtime helpers without needing a checkout or binary.
  SOURCE_MODE=0
else
  echo "error: no runecall binary found next to install.sh, and no Cargo source checkout was detected." >&2
  exit 1
fi

if [[ $SOURCE_MODE -eq 0 ]]; then
  DESKTOP_SRC="$SCRIPT_DIR/runecall.desktop"
  ICON_SRC="$SCRIPT_DIR/runecall.svg"
else
  DESKTOP_SRC="$REPO_ROOT/packaging/linux/runecall.desktop"
  ICON_SRC="$REPO_ROOT/packaging/linux/runecall.svg"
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
  local -a build_pkgs=()
  local -a opt_pkgs=()
  local -a available_opt=()
  local -a flags=(--needed)
  [[ $AUTO_YES -eq 1 ]] && flags+=(--noconfirm)
  [[ $SOURCE_MODE -eq 1 ]] && build_pkgs=(wayland libxkbcommon fontconfig dbus pkgconf)

  opt_pkgs+=(
    dbus tesseract tesseract-data-eng libpulse wireplumber playerctl brightnessctl
    ddcutil librsvg imagemagick glib2 curl libsecret
  )
  if [[ $WITH_WAYLAND -eq 1 ]]; then
    opt_pkgs+=(wl-clipboard grim slurp hyprpicker wtype)
  fi
  if [[ $WITH_X11 -eq 1 ]]; then
    opt_pkgs+=(xclip maim xcolor grabc wmctrl xdotool)
  fi

  for pkg in "${opt_pkgs[@]}"; do
    if pacman -Si "$pkg" >/dev/null 2>&1; then
      available_opt+=("$pkg")
    else
      echo "note: optional package '$pkg' not found in pacman repositories; skipping."
    fi
  done

  local -a all_pkgs=("${build_pkgs[@]}")
  local pkg existing duplicate
  for pkg in "${available_opt[@]}"; do
    duplicate=0
    for existing in "${all_pkgs[@]}"; do
      if [[ "$existing" == "$pkg" ]]; then
        duplicate=1
        break
      fi
    done
    if [[ $duplicate -eq 0 ]]; then
      all_pkgs+=("$pkg")
    fi
  done
  if [[ ${#all_pkgs[@]} -eq 0 ]]; then
    echo "No packages to install."
    return 0
  fi
  echo "Installing Arch/CachyOS dependencies via pacman..."
  "${SUDO[@]}" pacman -S "${flags[@]}" "${all_pkgs[@]}" || return 1
}

install_deps_apt() {
  local -a build_pkgs=()
  local -a opt_pkgs=()
  local -a available_opt=()
  local -a flags=()
  [[ $AUTO_YES -eq 1 ]] && flags+=(-y)
  [[ $SOURCE_MODE -eq 1 ]] && build_pkgs=(libwayland-dev libxkbcommon-dev libfontconfig1-dev libdbus-1-dev pkg-config)

  opt_pkgs+=(
    libdbus-1-3 tesseract-ocr tesseract-ocr-eng pulseaudio-utils wireplumber playerctl
    brightnessctl ddcutil librsvg2-bin imagemagick libglib2.0-bin curl
    libsecret-tools
  )
  if [[ $WITH_WAYLAND -eq 1 ]]; then
    opt_pkgs+=(wl-clipboard grim slurp hyprpicker wtype)
  fi
  if [[ $WITH_X11 -eq 1 ]]; then
    opt_pkgs+=(xclip maim xcolor grabc wmctrl xdotool)
  fi

  echo "Updating apt package index..."
  "${SUDO[@]}" apt-get update || return 1

  for pkg in "${opt_pkgs[@]}"; do
    if apt-cache show "$pkg" >/dev/null 2>&1; then
      available_opt+=("$pkg")
    else
      echo "note: optional package '$pkg' not found in apt repositories; skipping."
    fi
  done

  if [[ ${#build_pkgs[@]} -gt 0 ]]; then
    echo "Installing Debian/Ubuntu build libraries via apt-get..."
    "${SUDO[@]}" apt-get install "${flags[@]}" "${build_pkgs[@]}" || return 1
  fi

  if [[ ${#available_opt[@]} -gt 0 ]]; then
    echo "Installing Debian/Ubuntu optional runtime helpers via apt-get..."
    "${SUDO[@]}" apt-get install "${flags[@]}" "${available_opt[@]}" || return 1
  fi
}

install_deps_dnf() {
  local -a build_pkgs=()
  local -a opt_pkgs=()
  local -a flags=()
  [[ $AUTO_YES -eq 1 ]] && flags+=(-y)
  [[ $SOURCE_MODE -eq 1 ]] && build_pkgs=(wayland-devel libxkbcommon-devel fontconfig-devel dbus-devel pkgconf-pkg-config)

  opt_pkgs+=(
    dbus-libs tesseract tesseract-langpack-eng pulseaudio-utils wireplumber playerctl
    brightnessctl ddcutil librsvg2-tools ImageMagick glib2 curl libsecret
  )
  if [[ $WITH_WAYLAND -eq 1 ]]; then
    opt_pkgs+=(wl-clipboard grim slurp hyprpicker wtype)
  fi
  if [[ $WITH_X11 -eq 1 ]]; then
    opt_pkgs+=(xclip maim xcolor grabc wmctrl xdotool)
  fi

  if [[ ${#build_pkgs[@]} -gt 0 ]]; then
    echo "Installing Fedora build libraries via dnf..."
    "${SUDO[@]}" dnf install "${flags[@]}" "${build_pkgs[@]}" || return 1
  fi

  if [[ ${#opt_pkgs[@]} -gt 0 ]]; then
    echo "Installing Fedora optional runtime helpers via dnf..."
    if ! "${SUDO[@]}" dnf install "${flags[@]}" --skip-unavailable "${opt_pkgs[@]}"; then
      echo "warning: some optional Fedora packages could not be installed." >&2
      return 1
    fi
  fi
}

install_deps() {
  if [[ ${EUID:-$(id -u)} -ne 0 && ${#SUDO[@]} -eq 0 ]]; then
    echo "error: installing system packages requires root or sudo." >&2
    return 1
  fi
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
  Build:   wayland, libxkbcommon, fontconfig, dbus headers, pkg-config (source builds only)
  Runtime: dbus runtime library (dbus / libdbus-1-3 / dbus-libs), tesseract (+ eng data),
           pactl/wpctl, playerctl, brightnessctl, ddcutil,
           rsvg-convert, imagemagick, gio/glib, curl, secret-tool
  Wayland: wl-clipboard, grim, slurp, hyprpicker (Hyprland), wtype
  X11:     xclip (or xsel), maim, xcolor (or grabc), wmctrl, xdotool
EOF
    return 1
  fi
}

if [[ $DEPS_ONLY -eq 1 ]]; then
  if ! install_deps; then
    echo "error: dependency installation failed." >&2
    exit 1
  fi
  echo "Dependency installation complete."
  exit 0
fi

if [[ $WITH_DEPS -eq 1 ]]; then
  if ! install_deps; then
    echo "error: dependency installation failed. Re-run with --skip-deps (or --no-deps) to install Runecall without system packages." >&2
    exit 1
  fi
fi

if [[ $SOURCE_MODE -eq 1 ]]; then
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
  "$CARGO" build --release --manifest-path "$REPO_ROOT/Cargo.toml" --target-dir "$REPO_ROOT/target"
  SOURCE_BIN="$REPO_ROOT/target/release/runecall"
else
  SOURCE_BIN="$PREBUILT_BIN"
fi

if [[ ! -f "$SOURCE_BIN" ]]; then
  echo "error: Runecall binary not found at $SOURCE_BIN" >&2
  exit 1
fi
if [[ ! -f "$DESKTOP_SRC" ]]; then
  echo "error: desktop entry template not found at $DESKTOP_SRC" >&2
  exit 1
fi

mkdir -p "$BIN_DIR"
BIN_DIR="$(cd -- "$BIN_DIR" && pwd)"
if [[ "$BIN_DIR/runecall" == *"="* ]]; then
  echo "error: the install path cannot contain '=' because desktop entries cannot represent it in Exec=." >&2
  exit 1
fi

if [[ -x "$BIN_DIR/runecall" ]]; then
  echo "Stopping existing Runecall instance..."
  "$BIN_DIR/runecall" quit 2>/dev/null || true
fi

TMP_BIN="$BIN_DIR/.runecall.new.$$"
TMP_DESKTOP="$DATA_DIR/applications/.runecall.desktop.$$"
TMP_ICON="$DATA_DIR/icons/hicolor/scalable/apps/.runecall.svg.$$"
cleanup_temps() {
  rm -f "$TMP_BIN" "$TMP_DESKTOP" "$TMP_ICON"
}
trap cleanup_temps EXIT

echo "Installing binary to $BIN_DIR/runecall..."
install -m755 "$SOURCE_BIN" "$TMP_BIN"
mv -f "$TMP_BIN" "$BIN_DIR/runecall"

echo "Installing desktop entry to $DESKTOP_FILE..."
mkdir -p "$DATA_DIR/applications"
EXEC_QUOTED="$(desktop_exec_quote "$BIN_DIR/runecall")"
while IFS= read -r line || [[ -n "$line" ]]; do
  line="${line%$'\r'}"
  if [[ "$line" == "Exec=runecall open" ]]; then
    printf 'Exec=%s open\n' "$EXEC_QUOTED"
  else
    printf '%s\n' "$line"
  fi
done < "$DESKTOP_SRC" > "$TMP_DESKTOP"
mv -f "$TMP_DESKTOP" "$DESKTOP_FILE"

if [[ -f "$ICON_SRC" ]]; then
  echo "Installing icon to $ICON_SVG..."
  mkdir -p "$(dirname -- "$ICON_SVG")"
  cp "$ICON_SRC" "$TMP_ICON"
  mv -f "$TMP_ICON" "$ICON_SVG"
else
  echo "warning: icon not found at $ICON_SRC; skipping icon installation." >&2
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
