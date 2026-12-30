#!/bin/bash
# Makes the key that signs the Android app, once, and gives it to the release
# workflow as the repo's secrets. You choose the password; it is asked for here
# and never shown or written to a file. Run again, it uses the key that is there.
#   bash scripts/make-signing-key.sh [folder for the key]
set -euo pipefail
umask 077
repo=SaraVix1/HaloTagSmith
folder="${1:-$HOME/halo-tagsmith-signing}"
key="$folder/halo-tagsmith.jks"
command -v keytool > /dev/null || { echo "keytool is missing: it comes with Java." >&2; exit 1; }
gh auth status > /dev/null 2>&1 || { echo "Sign in to GitHub first: gh auth login" >&2; exit 1; }

if [ -e "$key" ]; then
    echo "Using the key that is there: $key"
    read -rsp "Its password: " KEY_PASSWORD; echo
else
    echo "Choose a password for the key, at least 8 characters. Write it down somewhere safe."
    read -rsp "Password: " KEY_PASSWORD; echo
    read -rsp "The same again: " again; echo
    [ "$KEY_PASSWORD" = "$again" ] || { echo "They differ. Nothing was made." >&2; exit 1; }
    [ ${#KEY_PASSWORD} -ge 8 ] || { echo "Too short. Nothing was made." >&2; exit 1; }
fi
export KEY_PASSWORD

if [ ! -e "$key" ]; then
    mkdir -p "$folder"
    keytool -genkeypair -storetype PKCS12 -keystore "$key" -alias tagsmith -keyalg RSA -keysize 4096 \
        -validity 10000 -dname "CN=Halo Tagsmith" -storepass:env KEY_PASSWORD 2> /dev/null
fi
keytool -list -keystore "$key" -alias tagsmith -storepass:env KEY_PASSWORD > /dev/null 2>&1 ||
    { echo "The password doesn't open the key. Nothing was sent." >&2; exit 1; }

base64 -w0 "$key" | gh secret set ANDROID_KEYSTORE_BASE64 --repo "$repo"
printf '%s' "$KEY_PASSWORD" | gh secret set ANDROID_KEYSTORE_PASSWORD --repo "$repo"
echo
echo "Done. The key: $key"
echo "Copy that file to another safe place too. Without it and its password, nobody can update the app."
