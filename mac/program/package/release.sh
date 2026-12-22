#!/bin/sh
# Publishes the version of Cargo.toml as a release on GitHub, from a clean main
# that is pushed: package/release.sh NOTES.md [--publish]
#
#   NOTES.md    what is new
#   --publish   does it. Without that it only says what it would do
#   SIGN, NOTARY_PROFILE   a Developer ID and its profile, as for build.sh
#
# The app goes out twice, and every one that is out takes the one that is signed
# as itself, within minutes:
#   Freefall-for-Mac.zip   by SIGN, and checked by Apple: for everybody
#   Freefall.zip           by local-identity.sh: for whoever has one from before
#                          Apple checked them. macOS ties what they allowed to it
set -eu
fail() { echo "error: $1" >&2; exit 1; }
[ -s "${1:-}" ] || fail "which file says what is new? release.sh NOTES.md [--publish]"
notes="$(realpath "$1")"
publish="${2:-}"
case "$publish" in "" | --publish) ;; *) fail "there is no $publish, only --publish" ;; esac
[ -n "${SIGN:-}" ] && [ -n "${NOTARY_PROFILE:-}" ] || fail "Apple needs both SIGN and NOTARY_PROFILE"

here="$(cd "$(dirname "$0")" && pwd -P)"
cd "$here/../../.."
repository=https://github.com/manurueda/dardo
out=target/package
version="$(cargo pkgid --locked -p freefall-mac | sed 's/.*[#@]//')"
commit="$(git rev-parse HEAD)"

[ "$(git branch --show-current)" = main ] || fail "a release comes from main"
[ -z "$(git status --porcelain)" ] || fail "something here is not committed"
[ "$(git ls-remote "$repository" refs/heads/main | cut -f 1)" = "$commit" ] || fail "this is not the main that GitHub has"
last="$(gh release view --repo "$repository" --json tagName --jq .tagName)"
newest="$(printf '%s\n' "$last" "v$version" | sort -V | tail -n 1)"
[ "v$version" != "$last" ] && [ "v$version" = "$newest" ] || fail "$version is not newer than $last"
[ -z "$(git ls-remote "$repository" "refs/tags/v$version")" ] || fail "there is a tag v$version already"

# Whoever has this app takes that one.
takes() {
  requirement="$(codesign -d -r- "$1" 2>/dev/null | sed -n 's/^designated => //p')"
  codesign --verify --deep --strict -R="$requirement" "$2"
}
run() {
  echo "$*"
  [ -z "$publish" ] || "$@"
}
# pack FILE SIGN NOTARY_PROFILE: that app, once the last one like it takes it.
pack() {
  run env PROFILE=release SIGN="$2" NOTARY_PROFILE="$3" "$here/build.sh"
  run ditto -c -k --keepParent "$out/Freefall.app" "$out/$1"
  run rm -rf "${out:?}/last"
  run gh release download "$last" --repo "$repository" --pattern "$1" --dir "$out/last"
  run ditto -x -k "$out/last/$1" "$out/last"
  run takes "$out/last/Freefall.app" "$out/Freefall.app"
}
pack Freefall-for-Mac.zip "$SIGN" "$NOTARY_PROFILE"
pack Freefall.zip local ""
# The release is there with its files and its tag, or not at all.
run gh release create "v$version" "$out/Freefall-for-Mac.zip" "$out/Freefall.zip" --repo "$repository" --target "$commit" \
  --title "Freefall $version" --notes-file "$notes" --latest
[ -n "$publish" ] || echo "Nothing was done. --publish does it."
