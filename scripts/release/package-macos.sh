#!/usr/bin/env bash
set -euo pipefail
source "$(dirname -- "$0")/common.sh"
[[ $# == 5 ]] || fail 'Usage: bash package-macos.sh VERSION ARM64_BINARY X86_64_BINARY OUTPUT_DIR THIRD_PARTY_NOTICES'
version_check "$1"
[[ $(uname -s) == Darwin ]] || fail 'macOS required'
[[ -f $2 && -f $3 && -d $4 ]] || fail 'Two binary files and an existing output directory required'
[[ -f $5 && -s $5 ]] || fail 'Nonempty third-party notices file required'
# The app starts chats with the sheprd-acp beside its executable, runs the
# sheprd-remote-control beside it as a user service, runs automations in the
# sheprd-automate there, posts notifications while it is closed through the
# sheprd-notify there, starts sheprd-nearby (nearby pairing over Bluetooth)
# while its pairing dialog is open, and runs Herdr 2 terminals in the
# herdr-core there; each build leaves all six beside its sheprd
# (herdr-core fetched pinned).
companions=(sheprd-acp sheprd-remote-control sheprd-automate sheprd-notify sheprd-nearby herdr-core)
for companion in "${companions[@]}"; do
    [[ -f $(dirname -- "$2")/$companion && -f $(dirname -- "$3")/$companion ]] || fail "A $companion beside each binary required"
done
# herdr-core's notices, which fetch-herdr-core.py leaves beside it; both
# architectures' releases carry the same ones.
core_licenses=$(dirname -- "$2")/herdr-core-licenses.txt
[[ -s $core_licenses && -s $(dirname -- "$3")/herdr-core-licenses.txt ]] || fail 'herdr-core licenses beside each binary required'
cmp -s "$core_licenses" "$(dirname -- "$3")/herdr-core-licenses.txt" || fail 'herdr-core licenses differ between architectures'
out=$(cd -- "$4" && pwd)/Sheprd.app
new_output "$out"
icons=$(python3 "$release_root/scripts/release/build-icon.py" macos "$2" "$3")
icns=${icons%$'\n'*}
catalog=${icons##*$'\n'}
[[ -f $icns && -f $catalog ]] || fail 'Could not select the macOS icons'
[[ $(lipo -archs "$2") == arm64 ]] || fail 'First binary must be arm64 only'
[[ $(lipo -archs "$3") == x86_64 ]] || fail 'Second binary must be x86_64 only'
for companion in "${companions[@]}"; do
    [[ $(lipo -archs "$(dirname -- "$2")/$companion") == arm64 ]] || fail "First $companion must be arm64 only"
    [[ $(lipo -archs "$(dirname -- "$3")/$companion") == x86_64 ]] || fail "Second $companion must be x86_64 only"
done
tmp=$(mktemp -d "${out%/*}/.herdr-assembly.XXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
app=$tmp/Sheprd.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create "$2" "$3" -output "$app/Contents/MacOS/sheprd"
for companion in "${companions[@]}"; do
    lipo -create "$(dirname -- "$2")/$companion" "$(dirname -- "$3")/$companion" -output "$app/Contents/MacOS/$companion"
done
for executable in sheprd "${companions[@]}"; do
    for arch in arm64 x86_64; do
        lipo "$app/Contents/MacOS/$executable" -verify_arch "$arch"
    done
    # Rust/linker outputs can contain ad-hoc signatures; distribution signing is separate.
    if codesign -d "$app/Contents/MacOS/$executable" 2>/dev/null; then
        codesign --remove-signature "$app/Contents/MacOS/$executable"
    fi
    chmod 755 "$app/Contents/MacOS/$executable"
done
# Saved service definitions still address the legacy helper filenames. Never
# alias the main executable: the deployed bridge rejects two app executables.
# Relative links keep both the DMG and updater archive from carrying a second
# copy of each universal binary. sheprd-notify postdates the rename.
for helper in acp remote-control automate nearby; do
    ln -s "sheprd-$helper" "$app/Contents/MacOS/herdr-$helper"
done
cp "$release_root/assets/macos/Info.plist" "$app/Contents/Info.plist"
# Each translation's InfoPlist.strings (docs/i18n.md); English is Info.plist itself.
for lproj in "$release_root"/assets/macos/*.lproj; do
    if [[ -d "$lproj" ]]; then cp -R "$lproj" "$app/Contents/Resources/"; fi
done
plutil -replace CFBundleShortVersionString -string "$1" "$app/Contents/Info.plist"
plutil -replace CFBundleVersion -string "$1" "$app/Contents/Info.plist"
plutil -insert LSMinimumSystemVersion -string 14.2 "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
# Embed the macOS Share Sheet extension when built beside both arch binaries.
share_arm64=$(dirname -- "$2")/SheprdShare
share_x86_64=$(dirname -- "$3")/SheprdShare
if [[ -f $share_arm64 && -f $share_x86_64 ]]; then
    [[ $(lipo -archs "$share_arm64") == arm64 ]] || fail 'First SheprdShare must be arm64 only'
    [[ $(lipo -archs "$share_x86_64") == x86_64 ]] || fail 'Second SheprdShare must be x86_64 only'
    share_appex="$app/Contents/PlugIns/SheprdShare.appex"
    mkdir -p "$share_appex/Contents/MacOS"
    lipo -create "$share_arm64" "$share_x86_64" -output "$share_appex/Contents/MacOS/SheprdShare"
    for arch in arm64 x86_64; do
        lipo "$share_appex/Contents/MacOS/SheprdShare" -verify_arch "$arch"
    done
    if codesign -d "$share_appex/Contents/MacOS/SheprdShare" 2>/dev/null; then
        codesign --remove-signature "$share_appex/Contents/MacOS/SheprdShare"
    fi
    chmod 755 "$share_appex/Contents/MacOS/SheprdShare"
    cp "$release_root/macos/sheprd-share/Info.plist" "$share_appex/Contents/Info.plist"
    plutil -replace CFBundleShortVersionString -string "$1" "$share_appex/Contents/Info.plist"
    plutil -replace CFBundleVersion -string "$1" "$share_appex/Contents/Info.plist"
    plutil -lint "$share_appex/Contents/Info.plist"
fi
cp "$icns" "$app/Contents/Resources/Sheprd.icns"
cp "$catalog" "$app/Contents/Resources/Assets.car"
cp "$release_root/crates/sheprd-protocol/LICENSE-APACHE" "$app/Contents/Resources/"
cp "$release_root/crates/sheprd-protocol/NOTICE.md" "$app/Contents/Resources/"
cp "$release_root/LICENSE" "$release_root/NOTICE" "$release_root/assets/icons/LICENSE-octicons" "$app/Contents/Resources/"
cp "$5" "$app/Contents/Resources/THIRD-PARTY-NOTICES.txt"
cp "$release_root/crates/sheprd-gpui/SOUND-NOTICE.md" "$app/Contents/Resources/"
cp "$core_licenses" "$app/Contents/Resources/HERDR-CORE-LICENSES.txt"
mv "$app" "$out"
printf '%s\n' "$out"
