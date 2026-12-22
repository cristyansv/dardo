#!/bin/sh
# Publishes the version of Cargo.toml as a release on GitHub, from a clean main
# that is pushed: package/release.sh NOTES.md [--publish]
#
#   NOTES.md    what is new
#   --publish   does it. Without that it only says what it would do
#   SIGN, NOTARY_PROFILE   as for build.sh, but here SIGN=local is the default
#
# Every app that is out takes the release within minutes, if it is signed as the
# last one was.
set -eu
fail() { echo "error: $1" >&2; exit 1; }
[ -s "${1:-}" ] || fail "which file says what is new? release.sh NOTES.md [--publish]"
notes="$(realpath "$1")"
publish="${2:-}"
case "$publish" in "" | --publish) ;; *) fail "there is no $publish, only --publish" ;; esac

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
run env PROFILE=release SIGN="${SIGN:-local}" "$here/build.sh" --dmg
run ditto -c -k --keepParent "$out/Freefall.app" "$out/Freefall.zip"
run rm -rf "${out:?}/last"
run gh release download "$last" --repo "$repository" --pattern Freefall.zip --dir "$out/last"
run ditto -x -k "$out/last/Freefall.zip" "$out/last"
run takes "$out/last/Freefall.app" "$out/Freefall.app"
# The release is there with its files and its tag, or not at all.
run gh release create "v$version" "$out/Freefall.zip" "$out/Freefall.dmg" --repo "$repository" --target "$commit" \
  --title "Freefall $version" --notes-file "$notes" --latest
[ -n "$publish" ] || echo "Nothing was done. --publish does it."
