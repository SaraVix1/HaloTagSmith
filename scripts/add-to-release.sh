#!/bin/bash
# Puts finished packages into the release and makes it public, if it isn't yet:
#   scripts/add-to-release.sh <tag> <release id> <file>...
# Called by the release workflow for each system as soon as its packages are
# ready. Run again, it replaces them.
set -euo pipefail
tag="$1" id="$2"
shift 2
ls -l "$@"
gh release upload "$tag" "$@" --repo "$GITHUB_REPOSITORY" --clobber
gh api -X PATCH "repos/$GITHUB_REPOSITORY/releases/$id" -F draft=false --silent
