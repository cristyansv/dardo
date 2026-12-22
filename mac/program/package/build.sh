#!/bin/sh
# Builds Freefall.app into target/package: package/build.sh [--dmg]
#
#   --dmg   a disk image of it, too
#   PROFILE how cargo builds it: release, or quick, which takes seconds after a
#           change and makes a larger app
#   SIGN    how macOS knows it. It ties what you allow an app (your screen,
#           your keyboard, your microphone) to its signature.
#     adhoc    the default: with each build you have to allow it again
#     local    an identity that local-identity.sh makes, for this Mac only:
#              what you allowed stays
#     another  the name of one of yours, such as
#              "Developer ID Application: Name (TEAMID)" for other people's Macs
#   NOTARY_PROFILE   of `xcrun notarytool store-credentials`: with a Developer
#           ID, Apple checks it, and other Macs open it without a warning
set -eu
here="$(cd "$(dirname "$0")" && pwd -P)"
cd "$here/../../.."
out="$PWD/target/package"
app="$out/Freefall.app"
sign="${SIGN:-adhoc}"

# What this Mac calls its folders is nobody's business: not in the messages of
# Rust, nor in those of C.
CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
export MACOSX_DEPLOYMENT_TARGET=14.0
export CFLAGS="-ffile-prefix-map=$CARGO_HOME=cargo ${CFLAGS:-}"
export CXXFLAGS="-ffile-prefix-map=$CARGO_HOME=cargo ${CXXFLAGS:-}"
export RUSTFLAGS="--remap-path-prefix=$CARGO_HOME=cargo --remap-path-prefix=$PWD=freefall ${RUSTFLAGS:-}"
cargo build --profile "${PROFILE:=release}" --locked -p freefall-mac

rm -rf "${app:?}"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "target/$PROFILE/freefall-mac" "$app/Contents/MacOS/Freefall"
cp "$here/AppIcon.icns" "$app/Contents/Resources/"
cp "$here/Info.plist" "$app/Contents/Info.plist"
version="$(cargo pkgid --locked -p freefall-mac | sed 's/.*[#@]//')"
plutil -replace CFBundleShortVersionString -string "$version" "$app/Contents/Info.plist"
printf 'APPL????' > "$app/Contents/PkgInfo"
if grep -q -a -F "$HOME" "$app/Contents/MacOS/Freefall"; then
  echo "error: the name of your home folder is in the program" >&2
  exit 1
fi

# Which keychains macOS searches, one on each line.
known="$(security list-keychains -d user | sed -e 's/^ *"//' -e 's/" *$//')"
search() { printf '%s\n' "$1" | tr '\n' '\0' | xargs -0 security list-keychains -d user -s; }
case "$sign" in
  adhoc) identity=- time=--timestamp=none ;;
  local)
    identity="$("$here/local-identity.sh")" time=--timestamp=none
    # codesign finds an identity only in the keychains that are searched.
    trap 'search "$known"' EXIT
    search "$known
$HOME/Library/Keychains/freefall-signing.keychain-db"
    ;;
  *) identity="$sign" time=--timestamp ;;
esac
codesign --force --options runtime "$time" --entitlements "$here/Freefall.entitlements" --sign "$identity" "$app"
codesign --verify --strict "$app"

notarize() {
  [ -n "${NOTARY_PROFILE:-}" ] || return 0
  xcrun notarytool submit "$1" --keychain-profile "$NOTARY_PROFILE" --wait
  xcrun stapler staple "$2"
}
if [ -n "${NOTARY_PROFILE:-}" ]; then
  ditto -c -k --keepParent "$app" "$out/Freefall.zip"
  notarize "$out/Freefall.zip" "$app"
  rm "$out/Freefall.zip"
fi
echo "$app"

[ "${1:-}" = --dmg ] || exit 0
dmg="$out/Freefall.dmg"
rm -rf "${out:?}/dmg"
mkdir "$out/dmg"
ditto "$app" "$out/dmg/Freefall.app"
ln -s /Applications "$out/dmg/Applications"
hdiutil create -quiet -volname Freefall -srcfolder "$out/dmg" -fs APFS -format ULMO -ov "$dmg"
rm -r "${out:?}/dmg"
[ "$identity" = - ] || codesign --force "$time" --sign "$identity" "$dmg"
notarize "$dmg" "$dmg"
echo "$dmg"
