#!/usr/bin/env bash
# Disable tracing before reading credentials, including when invoked with bash -x.
set +x
set -euo pipefail
# This script must never run under `set -x`, so a failure otherwise reports only
# a tool's message with no indication of which command produced it. Report the
# line number, which is safe: it reveals no credential material.
set -E
trap 'printf "sign-macos.sh: failed at line %d\n" "$LINENO" >&2' ERR
source "$(dirname -- "$0")/common.sh"
[[ $# -ge 3 ]] || fail 'Usage: bash sign-macos.sh VERSION UNSIGNED_APP OUTPUT_DIR [EXECUTABLE...]'
version_check "$1"
[[ $(uname -s) == Darwin ]] || fail 'macOS required'
[[ -d $2 && -d $3 ]] || fail 'App and existing output directory required'
# Executables shipped outside the app, signed in place: sheprd-relay-agent's
# Mac builds, which Sheprd copies onto other Macs over SSH.
standalone=("${@:4}")
for executable in ${standalone[@]+"${standalone[@]}"}; do
    [[ -f $executable && ! -L $executable ]] || fail "Regular executable required: $executable"
done
for name in MACOS_CERTIFICATE_P12_BASE64 MACOS_CERTIFICATE_PASSWORD APPLE_API_PRIVATE_KEY APPLE_API_KEY_ID APPLE_API_ISSUER_ID MACOS_SIGNING_IDENTITY; do
    [[ -n ${!name:-} ]] || fail "Required environment variable: $name"
done
[[ $MACOS_SIGNING_IDENTITY == 'Developer ID Application: '* ]] || fail 'A Developer ID Application identity is required'
apple_retry_delay=${APPLE_RETRY_DELAY:-30}
[[ $apple_retry_delay =~ ^[0-9]{1,3}$ ]] || fail 'APPLE_RETRY_DELAY must be whole seconds'
command -v jq >/dev/null || fail 'jq required'
out=$(cd -- "$3" && pwd)/Sheprd-$1-universal-apple-darwin.dmg
update=${out%/*}/sheprd-$1-macos-universal.app.tar.gz
new_output "$out"
new_output "$update"
umask 077
tmp=$(mktemp -d "${out%/*}/.herdr-sign.XXXXXX")
keychain=$tmp/signing.keychain-db
search_list_touched=0
original_keychains=()
cleanup_keychain() {
    local failed=0
    if [[ $search_list_touched == 1 ]]; then
        security list-keychains -d user -s "${original_keychains[@]}" || failed=1
    fi
    if [[ -e $keychain ]]; then
        security delete-keychain "$keychain" >/dev/null 2>&1 || failed=1
    fi
    return "$failed"
}
cleanup() {
    status=$?
    trap - EXIT
    cleanup_keychain || status=1
    rm -rf -- "$tmp" || status=1
    exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
# Creation may add the keychain to the user search list on some macOS versions,
# and may not. Set the list explicitly below so the signing keychain is present
# exactly once; cleanup_keychain restores the original list.
search_list=$(security list-keychains -d user)
while IFS= read -r line; do
    [[ -z $line ]] && continue
    [[ $line =~ ^[[:space:]]*\"(.*)\"[[:space:]]*$ ]] || fail 'Cannot parse keychain search list'
    original_keychains+=("${BASH_REMATCH[1]}")
done <<< "$search_list"
password=$(openssl rand -hex 32)
printf '%s' "$MACOS_CERTIFICATE_P12_BASE64" | base64 -D > "$tmp/certificate.p12"
printf '%s\n' "$APPLE_API_PRIVATE_KEY" > "$tmp/AuthKey.p8"
unset MACOS_CERTIFICATE_P12_BASE64 APPLE_API_PRIVATE_KEY
search_list_touched=1
security create-keychain -p "$password" "$keychain"
# codesign does not honour --keychain for identity lookup on macOS 15: it searches
# the user keychain search list, so the signing keychain must be in it. Verified on
# a macos-15 runner, where an identity that `security find-identity` reports as
# valid is otherwise rejected with "The specified item could not be found in the
# keychain". cleanup_keychain restores the original list.
security list-keychains -d user -s "${original_keychains[@]}" "$keychain"
security set-keychain-settings -lut 21600 "$keychain"
security unlock-keychain -p "$password" "$keychain"
security import "$tmp/certificate.p12" -k "$keychain" -P "$MACOS_CERTIFICATE_PASSWORD" -T /usr/bin/codesign >/dev/null
unset MACOS_CERTIFICATE_PASSWORD
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$keychain" >/dev/null
unset password
rm "$tmp/certificate.p12"
mkdir "$tmp/image"
app=$tmp/image/Sheprd.app
ditto "$2" "$app"
[[ $(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist") == "$1" ]] || fail 'App version mismatch'
[[ $(plutil -extract CFBundleVersion raw "$app/Contents/Info.plist") == "$1" ]] || fail 'App build version mismatch'
[[ $(plutil -extract LSMinimumSystemVersion raw "$app/Contents/Info.plist") == 14.2 ]] || fail 'App minimum OS mismatch'
[[ $(plutil -extract CFBundleExecutable raw "$app/Contents/Info.plist") == sheprd ]] || fail 'App executable mismatch'
[[ $(plutil -extract CFBundleIdentifier raw "$app/Contents/Info.plist") == so.pen.herdr-gpui ]] || fail 'App signing identity mismatch'
# Sign each binary once. The bundle signature seals the legacy links.
for helper in acp remote-control automate nearby; do
    alias_path=$app/Contents/MacOS/herdr-$helper
    [[ -L $alias_path && $(readlink "$alias_path") == "sheprd-$helper" ]] || fail "Invalid legacy helper link: herdr-$helper"
done
helpers=(sheprd-acp sheprd-remote-control sheprd-automate sheprd-notify sheprd-nearby herdr-core)
for executable in sheprd "${helpers[@]}"; do
    [[ -f $app/Contents/MacOS/$executable && ! -L $app/Contents/MacOS/$executable ]] || fail "Regular executable required: $executable"
    for arch in arm64 x86_64; do
        lipo "$app/Contents/MacOS/$executable" -verify_arch "$arch"
    done
done
# Nested code is signed before the app that seals it. sheprd-acp, a command
# line program, sheprd-remote-control, the remote control daemon,
# sheprd-automate, the automation daemon, sheprd-notify, the notification
# daemon, sheprd-nearby, the Bluetooth helper
# (the app is not sandboxed, so Bluetooth needs no entitlement; the app's
# usage description covers it), and herdr-core, the Herdr 2 daemon (fetched
# pinned, re-signed here so the bundle notarizes), need none of the app's
# entitlements.
# codesign --timestamp contacts Apple's timestamp server, which can drop
# connections briefly; retry those calls before failing the release.
sign_with_timestamp() {
    local attempt
    for attempt in 1 2 3 4 5; do
        codesign "$@" && return 0
        ((attempt < 5)) || break
        echo "codesign failed (attempt $attempt of 5); retrying in ${apple_retry_delay}s" >&2
        sleep "$apple_retry_delay"
    done
    return 1
}
for executable in "${helpers[@]}"; do
    sign_with_timestamp --force --sign "$MACOS_SIGNING_IDENTITY" --keychain "$keychain" --options runtime --timestamp "$app/Contents/MacOS/$executable"
done
if [[ -d "$app/Contents/PlugIns/SheprdShare.appex" ]]; then
    for arch in arm64 x86_64; do
        lipo "$app/Contents/PlugIns/SheprdShare.appex/Contents/MacOS/SheprdShare" -verify_arch "$arch"
    done
    sign_with_timestamp --force --sign "$MACOS_SIGNING_IDENTITY" --keychain "$keychain" --options runtime --entitlements "$release_root/assets/macos/SheprdShare.entitlements" --timestamp "$app/Contents/PlugIns/SheprdShare.appex"
fi
sign_with_timestamp --force --sign "$MACOS_SIGNING_IDENTITY" --keychain "$keychain" --options runtime --entitlements "$release_root/assets/macos/Sheprd.entitlements" --timestamp "$app/Contents/MacOS/sheprd"
sign_with_timestamp --force --sign "$MACOS_SIGNING_IDENTITY" --keychain "$keychain" --options runtime --entitlements "$release_root/assets/macos/Sheprd.entitlements" --timestamp "$app"
codesign --verify --deep --strict --verbose=2 "$app"
# The same identity and hardened runtime, and no entitlements. They are never
# quarantined, as they reach a Mac over SSH, so they are not notarized.
for executable in ${standalone[@]+"${standalone[@]}"}; do
    # A fixed identifier, not one from the versioned file name, so macOS
    # knows every release's build as the same program.
    sign_with_timestamp --force --sign "$MACOS_SIGNING_IDENTITY" --keychain "$keychain" --identifier "org.sheprd.$(basename "$executable" | sed -E 's/^sheprd-//; s/-[0-9]{8}\.[0-9]+-.*$//')" --options runtime --timestamp "$executable"
    codesign --verify --strict --verbose=2 "$executable"
done
# Apple's notary and ticket services drop connections now and then ("The
# network connection was lost"). Retry those calls; a rejected submission
# still fails below, because notarytool exits 0 and jq checks the status.
apple() {
    local attempt
    for attempt in 1 2 3 4 5 6 7 8 9 10; do
        xcrun "$@" && return 0
        ((attempt < 10)) || break
        echo "xcrun $1 $2 failed (attempt $attempt of 10); retrying in ${apple_retry_delay}s" >&2
        sleep "$apple_retry_delay"
    done
    return 1
}
notarize() {
    apple notarytool submit "$1" --key "$tmp/AuthKey.p8" --key-id "$APPLE_API_KEY_ID" --issuer "$APPLE_API_ISSUER_ID" --wait --output-format json > "$tmp/notary.json"
    jq -e -s 'length == 1 and (.[0] | type == "object" and .status == "Accepted")' "$tmp/notary.json" >/dev/null || fail 'Notarization did not return Accepted'
}
ditto -c -k --keepParent "$app" "$tmp/Sheprd.zip"
notarize "$tmp/Sheprd.zip"
apple stapler staple "$app"
apple stapler validate "$app"
codesign --verify --deep --strict --verbose=2 "$app"
spctl --assess --type execute --verbose=2 "$app"
ln -s /Applications "$tmp/image/Applications"
# hdiutil now and then finds a disk image device still busy ("create
# failed - Resource busy"); a later attempt succeeds.
for attempt in 1 2 3 4 5; do
    hdiutil create -volname Sheprd -srcfolder "$tmp/image" -format UDZO -imagekey zlib-level=9 -ov "$tmp/Sheprd.dmg" && break
    ((attempt < 5)) || fail 'hdiutil could not create the disk image'
    echo "hdiutil create failed (attempt $attempt of 5); retrying in ${apple_retry_delay}s" >&2
    sleep "$apple_retry_delay"
done
# Match sheprd-updater's per-asset limit before notarization and after stapling.
check_dmg_size() {
    local size
    size=$(wc -c < "$tmp/Sheprd.dmg" | tr -d ' ')
    ((size <= 1024 * 1024 * 1024)) || fail "Disk image exceeds the updater's 1 GiB limit ($size bytes)"
}
check_dmg_size
sign_with_timestamp --force --sign "$MACOS_SIGNING_IDENTITY" --keychain "$keychain" --timestamp "$tmp/Sheprd.dmg"
notarize "$tmp/Sheprd.dmg"
apple stapler staple "$tmp/Sheprd.dmg"
apple stapler validate "$tmp/Sheprd.dmg"
check_dmg_size
codesign --verify --strict --verbose=2 "$tmp/Sheprd.dmg"
spctl --assess --type open --context context:primary-signature --verbose=2 "$tmp/Sheprd.dmg"
# Package the signed, stapled copy, never the caller's unsigned assembly.
python3 "$release_root/scripts/update-manifest.py" package-macos "$app" "$tmp/update.tar.gz"
chmod 644 "$tmp/Sheprd.dmg"
chmod 644 "$tmp/update.tar.gz"
cleanup_keychain
search_list_touched=0
mv "$tmp/Sheprd.dmg" "$out"
mv "$tmp/update.tar.gz" "$update"
printf '%s\n' "$out"
