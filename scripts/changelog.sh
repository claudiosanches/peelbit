#!/bin/sh
# Prints the entries of one CHANGELOG.md section, such as 0.2.0 or Unreleased.
set -eu
version=${1:?usage: scripts/changelog.sh VERSION}
cd "$(dirname "$0")/.."
awk -v v="$version" '
    /^## \[/ { if (found) exit; found = index($0, "## [" v "]") == 1; next }
    found && /^\[[^]]+\]: / { exit }
    found { lines[++n] = $0 }
    END {
        first = 1; while (first <= n && lines[first] == "") first++
        last = n; while (last >= first && lines[last] == "") last--
        for (i = first; i <= last; i++) print lines[i]
    }' CHANGELOG.md
