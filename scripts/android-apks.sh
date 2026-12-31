#!/bin/sh
# Builds the release APK for each kind of processor given, not signed yet:
#   scripts/android-apks.sh <folder> arm64-v8a armeabi-v7a
# arm64-v8a (ARMv8) is for nearly every phone of today, armeabi-v7a (ARMv7)
# for old 32-bit ones.
set -eu
cd "$(dirname "$0")/.."
out="${1:?Usage: scripts/android-apks.sh <folder> <abi>...}"
shift
[ $# -gt 0 ] || { echo "Which processors? arm64-v8a armeabi-v7a" >&2; exit 1; }
mkdir -p "$out"
out=$(cd "$out" && pwd)
version=$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
apk=app/build/outputs/apk/release/app-release-unsigned.apk
cd android
for abi in "$@"; do
    rm -f "$apk"
    sh ./gradlew :app:assembleRelease --console=plain "-Pabis=$abi"
    # Core for this processor, and nothing for another.
    libs=$(unzip -Z1 "$apk" 'lib/*' | cut -d/ -f2 | sort -u)
    [ "$libs" = "$abi" ] || { echo "The APK for $abi has libraries for: $libs" >&2; exit 1; }
    unzip -Z1 "$apk" | grep -qx "lib/$abi/libtagsmith_ffi.so" || { echo "The APK for $abi lacks core" >&2; exit 1; }
    cp "$apk" "$out/halo-tagsmith_${version}_android-$abi.apk"
done
ls -l "$out"
