#!/usr/bin/env bash
# Builds SheprdShare, the macOS Share Sheet app extension binary
# (macos/sheprd-share), for one Rust target triple, beside that target's
# release binaries: target/TARGET/release/SheprdShare.
set -euo pipefail
source "$(dirname -- "$0")/common.sh"
[[ $# == 1 ]] || fail 'Usage: bash build-share-extension.sh TARGET'
[[ $(uname -s) == Darwin ]] || fail 'macOS required'
case $1 in
    aarch64-apple-darwin) arch=arm64 ;;
    x86_64-apple-darwin) arch=x86_64 ;;
    *) fail "Unsupported target: $1" ;;
esac
cd -- "$release_root"
out=target/$1/release
mkdir -p "$out"
xcrun swiftc -O -swift-version 6 \
    -module-name SheprdShare \
    -parse-as-library \
    -target "$arch-apple-macos${MACOSX_DEPLOYMENT_TARGET:-14.2}" \
    -Xlinker -e -Xlinker _NSExtensionMain \
    -framework AppKit \
    -framework SwiftUI \
    -framework Foundation \
    -framework UniformTypeIdentifiers \
    ios/SheprdRemoteCore/Sources/SheprdRemoteCore/Live/BranchProposal.swift \
    macos/sheprd-share/Models.swift \
    macos/sheprd-share/ControlSocket.swift \
    macos/sheprd-share/ShareViewController.swift \
    macos/sheprd-share/ShareView.swift \
    -o "$out/SheprdShare"
printf '%s\n' "$out/SheprdShare"
