#!/bin/sh
# Adds to the version inside .deb packages; their file names stay:
#   scripts/number-deb.sh '~preview.7' <file.deb>...
# "0.1.2~preview.7" is older than "0.1.2" to Debian.
set -eu
add="${1:?Usage: scripts/number-deb.sh <text> <file.deb>...}"
shift
for deb in "$@"; do
    dir=$(mktemp -d)
    dpkg-deb -R "$deb" "$dir/p"
    sed -i "s/^Version: .*/&$add/" "$dir/p/DEBIAN/control"
    dpkg-deb --root-owner-group -b "$dir/p" "$deb" > /dev/null
    rm -r "$dir"
    dpkg-deb -f "$deb" Version | grep -qF -- "$add" || { echo "Can't number $deb" >&2; exit 1; }
done
