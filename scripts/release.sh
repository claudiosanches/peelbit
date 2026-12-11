#!/bin/sh
# Moves the Unreleased entries of CHANGELOG.md under VERSION and today's date,
# sets VERSION in Cargo.toml and Cargo.lock, then commits and tags vVERSION.
set -eu
version=${1:?usage: scripts/release.sh VERSION}
cd "$(dirname "$0")/.."
fail() {
    echo "release: $*" >&2
    exit 1
}
case $version in
    [0-9]*.[0-9]*.[0-9]*) ;;
    *) fail "the version must look like 1.2.3, not $version" ;;
esac
[ -z "$(git status --porcelain)" ] || fail "commit or stash the changes first"
! git rev-parse -q --verify "refs/tags/v$version" >/dev/null || fail "the tag v$version exists"
[ -n "$(scripts/changelog.sh Unreleased)" ] || fail "CHANGELOG.md has nothing under Unreleased"

awk -v v="$version" -v d="$(date +%Y-%m-%d)" '
    !done && $0 == "## [Unreleased]" { print; print ""; print "## [" v "] - " d; done = 1; next }
    { print }' CHANGELOG.md >CHANGELOG.md.tmp
mv CHANGELOG.md.tmp CHANGELOG.md
awk -v v="$version" '
    !done && /^version = "/ { print "version = \"" v "\""; done = 1; next }
    { print }' Cargo.toml >Cargo.toml.tmp
mv Cargo.toml.tmp Cargo.toml
cargo update --workspace --offline --quiet

git add CHANGELOG.md Cargo.toml Cargo.lock
git commit --quiet -m "chore: Release $version"
git tag -a "v$version" -m "peelbit $version"
echo "Tagged v$version. Push with: git push origin HEAD v$version"
