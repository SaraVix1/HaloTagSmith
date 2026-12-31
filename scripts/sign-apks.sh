#!/bin/sh
# Signs the APKs of one folder into another:
#   scripts/sign-apks.sh <unsigned> <signed>
# with the keystore in ANDROID_KEYSTORE_BASE64 and ANDROID_KEYSTORE_PASSWORD.
# ANDROID_BUILD_TOOLS is the SDK's build-tools folder.
set -eu
umask 077
from="${1:?Usage: scripts/sign-apks.sh <unsigned> <signed>}"
to="${2:?Usage: scripts/sign-apks.sh <unsigned> <signed>}"
key=$(mktemp)
trap 'rm -f "$key"' EXIT
printf '%s' "$ANDROID_KEYSTORE_BASE64" | base64 -d > "$key"
mkdir -p "$to"
for apk in "$from"/*.apk; do
    "$ANDROID_BUILD_TOOLS/apksigner" sign --ks "$key" --ks-pass env:ANDROID_KEYSTORE_PASSWORD --v4-signing-enabled false \
        --out "$to/$(basename "$apk")" "$apk"
    "$ANDROID_BUILD_TOOLS/apksigner" verify --print-certs "$to/$(basename "$apk")" | grep 'certificate SHA-256'
done
chmod 644 "$to"/*.apk
ls -l "$to"
