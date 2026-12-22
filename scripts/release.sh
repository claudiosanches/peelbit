#!/bin/sh
# Moves the Unreleased entries of CHANGELOG.md under VERSION and today's date,
# points its links at the new tag, sets VERSION in Cargo.toml and Cargo.lock,
# then commits and tags vVERSION.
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

repo=$(sed -n 's/^repository = "\(.*\)"$/\1/p' Cargo.toml)
[ -n "$repo" ] || fail "Cargo.toml has no repository"
previous=$(sed -n 's/^## \[\([0-9][^]]*\)\].*/\1/p' CHANGELOG.md | head -n1)
if [ -n "$previous" ]; then
    link="$repo/compare/v$previous...v$version"
else
    link="$repo/releases/tag/v$version"
fi
awk -v v="$version" -v d="$(date +%Y-%m-%d)" -v repo="$repo" -v link="$link" '
    !done && $0 == "## [Unreleased]" { print; print ""; print "## [" v "] - " d; done = 1; next }
    /^\[Unreleased\]: / { print "[Unreleased]: " repo "/compare/v" v "...HEAD"; print "[" v "]: " link; next }
    { print }' CHANGELOG.md >CHANGELOG.md.tmp
mv CHANGELOG.md.tmp CHANGELOG.md
awk -v v="$version" '
    !done && /^version = "/ { print "version = \"" v "\""; done = 1; next }
    /^peelbit-[a-z]+ = \{ path = / { sub(/version = "[^"]*"/, "version = \"" v "\""); print; next }
    { print }' Cargo.toml >Cargo.toml.tmp
mv Cargo.toml.tmp Cargo.toml
cargo update --workspace --offline --quiet

git add CHANGELOG.md Cargo.toml Cargo.lock
git commit --quiet -m "chore: Release $version"
git tag -a "v$version" -m "peelbit $version"
echo "Tagged v$version. Next:"
echo "  git push origin HEAD v$version   # GitHub builds the archives and the release"
echo "  make publish-check && make publish   # crates.io, by hand"
