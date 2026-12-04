#!/usr/bin/env bash
# Wraps a release bundle (the files of rustcraft-client-macos-arm64.zip) in
# Rustcraft.app inside a dmg. Keep executable code in Contents/MacOS and
# seal manifest and license files as ordinary resources.
#
# usage: packaging/macos.sh <bundle-dir> <version> <out.dmg>
set -euo pipefail

bundle=$1 version=$2 out=$3
here=$(cd "$(dirname "$0")" && pwd)
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

app="$stage/Rustcraft.app/Contents"
mkdir -p "$app/MacOS" "$app/Resources" "$(dirname "$out")"
cp -X "$bundle/rustcraft-client" "$app/MacOS/"
for lib in "$bundle"/*.dylib; do
    [ -f "$lib" ] || continue
    cp -X "$lib" "$app/MacOS/"
done
cp -X "$bundle"/OpenAL-Soft-*.txt "$app/Resources/"
# ICD library paths are relative to the manifest, now one directory over.
sed -E 's#("library_path"[[:space:]]*:[[:space:]]*)"[^"]*"#\1"../MacOS/libMoltenVK.dylib"#' \
    "$bundle/MoltenVK_icd.json" > "$app/Resources/MoltenVK_icd.json"
cp -X "$here/../rustcraft-client/assets/icon.icns" "$app/Resources/"
sed "s/@VERSION@/$version/g" "$here/macos/Info.plist" > "$app/Info.plist"
ln -s /Applications "$stage/Applications"

app_path="$stage/Rustcraft.app"
identity=${MACOS_SIGNING_IDENTITY:--}
# The release runner uses a fresh copy, but neither Finder metadata nor resource
# forks belong in a signed app. Keep all other attributes, including quarantine.
xattr -rd com.apple.FinderInfo "$app_path" 2>/dev/null || true
xattr -rd com.apple.ResourceFork "$app_path" 2>/dev/null || true

if [ "$identity" = "-" ]; then
    signing_flags=(--timestamp=none)
    echo "Ad-hoc signing for local testing (not notarized)."
else
    signing_flags=(--timestamp --options runtime)
    if [ -n "${MACOS_SIGNING_KEYCHAIN:-}" ]; then
        signing_flags+=(--keychain "$MACOS_SIGNING_KEYCHAIN")
    fi
fi

# Libraries are signed before the .app seals the contents. Avoid --deep when
# signing; use it only for verification.
for lib in "$app"/MacOS/*.dylib; do
    [ -f "$lib" ] || continue
    codesign --force --sign "$identity" "${signing_flags[@]}" "$lib"
done
codesign --force --sign "$identity" "${signing_flags[@]}" "$app_path"
codesign --verify --deep --strict --verbose=2 "$app_path"

/usr/libexec/PlistBuddy -c "Print :CFBundleExecutable" "$app/Info.plist"
test -x "$app/MacOS/rustcraft-client"

notarize() {
    xcrun notarytool submit "$1" --wait \
        --apple-id "$MACOS_NOTARY_APPLE_ID" \
        --team-id "$MACOS_NOTARY_TEAM_ID" \
        --password "$MACOS_NOTARY_PASSWORD"
}

if [ "$identity" != "-" ]; then
    # Staple the app separately so verification survives copying it out of the DMG.
    upload=$(mktemp -d)
    trap 'rm -rf "$stage" "$upload"' EXIT
    ditto -c -k --keepParent "$app_path" "$upload/Rustcraft.zip"
    notarize "$upload/Rustcraft.zip"
    xcrun stapler staple "$app_path"
    syspolicy_check distribution "$app_path"
fi

hdiutil create -volname Rustcraft -srcfolder "$stage" -format UDZO -ov "$out"
if [ "$identity" != "-" ]; then
    dmg_signing_flags=(--timestamp)
    if [ -n "${MACOS_SIGNING_KEYCHAIN:-}" ]; then
        dmg_signing_flags+=(--keychain "$MACOS_SIGNING_KEYCHAIN")
    fi
    codesign --force --sign "$identity" "${dmg_signing_flags[@]}" "$out"
    notarize "$out"
    xcrun stapler staple "$out"
    xcrun stapler validate "$out"
fi
hdiutil verify "$out"
