#!/usr/bin/env bash
# Build Freefall-x86_64.AppImage. Builds only; never uploads or publishes.
#
#   clients/linux/packaging/build-appimage.sh [--no-pipewire]
#
# On Linux x86_64. Needs: cargo, libpipewire-0.3-dev and clang (unless
# --no-pipewire), curl, sha256sum. What it downloads is pinned, and checked
# against its SHA-256 before use.
#
# Output: .scratch/appimage/Freefall-x86_64.AppImage
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../../.." && pwd)
HERE="$ROOT/clients/linux/packaging"
OUT="$ROOT/.scratch/appimage"
APPDIR="$OUT/Freefall.AppDir"
FEATURES=(--features pipewire)
[ "${1:-}" = "--no-pipewire" ] && FEATURES=()

if [ "$(uname -s)-$(uname -m)" != "Linux-x86_64" ]; then
  echo "build-appimage.sh runs on Linux x86_64 only" >&2
  exit 2
fi

# name|url|sha256
TOOL="appimagetool-1.9.1-x86_64.AppImage|https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage|ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0"
RUNTIME="runtime-20251108-x86_64|https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64|2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d"

fetch() { # spec -> prints the local path, once it is what was pinned
  local name url sum file
  IFS='|' read -r name url sum <<<"$1"
  file="$OUT/cache/$name"
  mkdir -p "$OUT/cache"
  if [ ! -f "$file" ]; then
    curl --fail --location --proto '=https' --silent --show-error -o "$file.part" "$url" && mv "$file.part" "$file"
  fi
  if ! echo "$sum  $file" | sha256sum --check --status; then
    echo "$file is not what was pinned: delete it and try again" >&2
    return 1
  fi
  echo "$file"
}

echo "1/2 the program"
# Panic locations name the checkout, the cargo registry and with them the
# home folder: all are mapped to neutral names. Whichever mapping wins for a
# path under two of them, no real one stays.
export RUSTFLAGS="--remap-path-prefix=$HOME=/build-home --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$ROOT=/freefall"
# Its own target dir: other RUSTFLAGS would build the normal one again.
export CARGO_TARGET_DIR="$OUT/target"
cargo build --locked --release --manifest-path "$ROOT/clients/Cargo.toml" -p freefall-linux "${FEATURES[@]}"

rm -rf "${APPDIR:?}"
install -D -m 0755 "$CARGO_TARGET_DIR/release/freefall-linux" "$APPDIR/usr/bin/freefall"
install -m 0755 "$HERE/AppRun" "$APPDIR/AppRun"
install -m 0644 "$HERE/freefall.desktop" "$HERE/freefall.svg" "$ROOT/LICENSE" "$APPDIR/"
if grep -rlF --binary-files=text -e "$HOME" -e "$ROOT" "$APPDIR"; then
  echo "these hold paths of this machine" >&2
  exit 1
fi

echo "2/2 the AppImage"
TOOL_PATH=$(fetch "$TOOL")
RUNTIME_PATH=$(fetch "$RUNTIME")
chmod +x "$TOOL_PATH"
# --appimage-extract-and-run: no FUSE needed on build machines.
ARCH=x86_64 "$TOOL_PATH" --appimage-extract-and-run --runtime-file "$RUNTIME_PATH" --no-appstream \
  "$APPDIR" "$OUT/Freefall-x86_64.AppImage"
sha256sum "$OUT/Freefall-x86_64.AppImage"
echo "built $OUT/Freefall-x86_64.AppImage (not published)"
