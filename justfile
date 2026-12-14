default:
    @just --list

# Sheprd's Moonframe window for working on its Luau (`moonframe-studio`): the
# layout read from `crates/sheprd-gpui/moonframe/app`, reloaded on save, and
# the sparkles agent editing it there. On your settings and daemon: quit
# Sheprd first. `just run-moonframe --check` checks the Luau.
# Built in its own target directory, so it never replaces `target/release/sheprd`;
# the helpers the app finds beside itself (`sheprd-acp`, `sheprd-automate`) too.
run-moonframe *args:
    cargo build --locked --release -p sheprd-acp -p sheprd-automate --target-dir target/moonframe
    SHEPRD_MOONFRAME=1 cargo run --locked --release -p sheprd-gpui --features moonframe-studio --target-dir target/moonframe -- {{args}}

# Launch the bundle so macOS reads Sheprd's identity and privacy declarations.
run *args:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ "$(uname -s)" != Darwin ]; then
        # The app starts chats with the sheprd-acp, finds the automation
        # daemon, starts Remote control with the sheprd-remote-control,
        # notifications while it is closed with the sheprd-notify, and
        # Bluetooth pairing and presence with the sheprd-nearby, all beside
        # its own executable.
        cargo build --locked --release -p sheprd-acp -p sheprd-automate -p sheprd-nearby -p sheprd-notify -p sheprd-remote-control
        exec cargo run --locked --release -p sheprd-gpui -- {{args}}
    fi
    {{just_executable()}} bundle release
    # Open the bundle instead of executing its binary: macOS asks for Local
    # Network access (Bonjour, SSH hosts on the LAN) only for an app it
    # launched, and denies a binary started from a shell without asking.
    # Output still reaches this terminal; Ctrl-C quits the app.
    app="$PWD/target/release/Sheprd.app"
    out=/dev/null
    if [ -t 0 ]; then out=$(tty); fi
    env_args=()
    while IFS= read -r variable; do
        env_args+=(--env "$variable")
    done < <(env | grep -E '^(RUST_LOG|RUST_BACKTRACE|HERDR_[A-Z0-9_]*)=' || true)
    trap 'pkill -f "^$app/Contents/MacOS/sheprd" || true' INT TERM
    open -n -W --stdout "$out" --stderr "$out" ${env_args[@]+"${env_args[@]}"} "$app" --args {{args}}

run-debug *args:
    #!/usr/bin/env bash
    set -euo pipefail
    if [ "$(uname -s)" != Darwin ]; then
        cargo build --locked -p sheprd-acp -p sheprd-automate -p sheprd-nearby -p sheprd-notify -p sheprd-remote-control
        exec cargo run --locked -p sheprd-gpui -- {{args}}
    fi
    {{just_executable()}} bundle debug
    exec target/debug/Sheprd.app/Contents/MacOS/sheprd {{args}}

format:
    cargo fmt --all

format-check:
    cargo fmt --all -- --check

# Every feature, then none: cloud providers are default features, and a build
# without them must not keep code only they use.
lint:
    cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
    cargo clippy --locked --workspace --all-targets --no-default-features -- -D warnings

test:
    cargo test --locked --workspace
    cargo test --locked --workspace --all-features

# The same suites under cargo-nextest, a process per test (see .config/nextest.toml).
# Doctests do not run here; `just test` remains the CI gate.
nextest *args:
    cargo nextest run --locked --workspace {{args}}
    cargo nextest run --locked --workspace --all-features {{args}}

# Explicit opt-in: launches and cleans up its own isolated daemon only.
test-live binary:
    HERDR_TEST_BINARY="{{binary}}" cargo test --locked -p sheprd-client --test live -- --ignored --nocapture

# Explicit opt-in: runs its own herdr-core (Herdr 2) in a private home and
# socket, and stops only that core.
test-core binary:
    HERDR_CORE_TEST_BINARY="{{binary}}" cargo test --locked -p sheprd-core-client live -- --ignored --nocapture

# Download the pinned herdr-core release for `target` (macos-aarch64, ...),
# check its checksum, and put the binary in `dir`.
fetch-herdr-core target dir="target/herdr-core":
    python3 scripts/release/fetch-herdr-core.py {{target}} {{dir}}

# Opens a real native window; requires an active desktop. Uses an isolated daemon.
test-gui binary:
    HERDR_TEST_BINARY="{{binary}}" cargo test --locked -p sheprd-gpui --features integration-test --test live_gui -- --ignored --nocapture --test-threads=1

# Explicit opt-in: reads the real code signature and Homebrew records of an
# installed app. Never discovers an installation on its own.
test-update bundle:
    HERDR_TEST_BUNDLE="{{bundle}}" cargo test --locked -p sheprd-updater install::tests::signing::installed_bundle -- --ignored --nocapture
    HERDR_TEST_BUNDLE="{{bundle}}" cargo test --locked -p sheprd-updater brew::tests::the_real_cask -- --ignored --nocapture

# Really upgrades the installed app through Homebrew; restart it afterwards.
test-brew-upgrade bundle expected:
    HERDR_TEST_BUNDLE="{{bundle}}" HERDR_TEST_BREW_EXPECTED="{{expected}}" HERDR_TEST_BREW_UPGRADE=1 cargo test --locked -p sheprd-updater brew::tests::homebrew_really_installs -- --ignored --nocapture

# Repeat the Linux suite under CPU pressure in a container, where scheduling
# races reproduce that a fast machine hides. Needs Docker; nothing else.
stress-linux iterations="30" cpus="0.5" filter="":
    bash scripts/stress-linux.sh {{iterations}} {{cpus}} {{filter}}

# Native font/glyph regression across repeated frames and sizes; no daemon needed.
test-sidebar:
    cargo test --locked -p sheprd-gpui --features integration-test --test live_gui native_sidebar -- --ignored --nocapture --test-threads=1

# Native hover/scroll CPU scene budget in milliseconds, calibrated for this machine.
# Opens a demo in a private state folder, shows every panel and tab, and
# fails if it started a process or opened a network socket. Needs a desktop.
test-demo:
    cargo build --locked -p sheprd-gpui
    bash scripts/demo-check.sh target/debug/sheprd

test-perf budget="30":
    cargo build --locked --release -p sheprd-gpui --features integration-test
    HERDR_PERF_P95_MS="{{budget}}" target/release/sheprd --performance-test

# Frame times and CPU of the release build's classic and Moonframe windows on
# one workload, each on a private daemon started from `herdr`, as the median of
# `rounds`; opens windows, so it needs a desktop. `scripts/bench_frames.py
# --help` for more.
bench-moonframe herdr rounds="3":
    cargo build --locked --release -p sheprd-gpui
    scripts/bench_frames.py --herdr "{{herdr}}" --rounds "{{rounds}}" "classic=target/release/sheprd --classic" "moonframe=/usr/bin/env SHEPRD_MOONFRAME=1 target/release/sheprd"

# Compare UI variants written as GPUI code in `file` (the built-in demo when
# empty) in a native window. "Send to agent" types the notes into the calling
# Herdr pane through the running Sheprd, else writes `feedback`; `capture` gets
# a PNG of the window once it has drawn. Debug build, no daemon. The process
# left running is the app itself, so its PID is the one to stop.
# See .claude/skills/gpui-mockup.
[positional-arguments]
mockup file="" feedback="" capture="":
    #!/usr/bin/env bash
    set -euo pipefail
    absolute() { case "$1" in ""|/*) printf '%s' "$1" ;; *) printf '%s/%s' {{quote(invocation_directory())}} "$1" ;; esac; }
    file="$(absolute "$1")"
    feedback="$(absolute "$2")"
    capture="$(absolute "$3")"
    HERDR_MOCKUP_FILE="$file" cargo build --locked -p sheprd-gpui --features mockup
    args=(--mockup)
    if [ -n "$feedback" ]; then args+=(--feedback "$feedback"); fi
    if [ -n "$capture" ]; then args+=(--capture "$capture"); fi
    exec target/debug/sheprd "${args[@]}"

build-release:
    cargo build --locked --release -p sheprd-gpui -p sheprd-acp -p sheprd-automate -p sheprd-notify -p sheprd-remote-control

# Compile and install the release executable into Cargo's bin directory.
[unix]
install:
    cargo install --locked --force --path crates/sheprd-gpui --bin sheprd
    cargo install --locked --force --path crates/sheprd-acp
    cargo install --locked --force --path crates/sheprd-automate
    cargo install --locked --force --path crates/sheprd-notify
    cargo install --locked --force --path crates/sheprd-remote-control

# Only installation bypasses the POSIX shell used by the other recipes.
[windows]
[extension(".cmd")]
install:
    #!cmd.exe /c
    cargo install --locked --force --path crates/sheprd-gpui --bin sheprd || exit /b 1
    cargo install --locked --force --path crates/sheprd-launcher || exit /b 1
    cargo install --locked --force --path crates/sheprd-acp || exit /b 1
    cargo install --locked --force --path crates/sheprd-automate || exit /b 1
    cargo install --locked --force --path crates/sheprd-notify || exit /b 1
    cargo install --locked --force --path crates/sheprd-remote-control

# Regenerate circular Linux artwork on any platform (Python standard library).
icons-linux:
    python3 scripts/generate-linux-icons.py

# Regenerate the Windows executable icons and the installer's images (Python
# standard library and rsvg-convert).
icons-windows:
    python3 scripts/generate-windows-icons.py
    python3 scripts/generate-installer-images.py

# Regenerate all checked-in artwork on macOS (requires brew install librsvg).
icons: icons-linux icons-windows
    swift scripts/generate-icons.swift

# Validate committed platform artwork without invoking native image generators.
check-artwork:
    PYTHONDONTWRITEBYTECODE=1 python3 assets/icons/test_artwork.py

# Local, unsigned bundle with the automation daemon's binary beside the app.
# Never installs or starts a daemon.
bundle profile="release" features="":
    #!/usr/bin/env bash
    set -euo pipefail
    test "$(uname -s)" = Darwin
    case "{{profile}}" in
        release) flags=--release ;;
        debug) flags= ;;
        *) echo "Unknown profile: {{profile}} (release or debug)" >&2; exit 2 ;;
    esac
    app=target/{{profile}}/Sheprd.app
    cargo build --locked $flags --target-dir target -p sheprd-gpui --features "{{features}}" -p sheprd-acp
    cargo build --locked $flags --target-dir target -p sheprd-automate -p sheprd-notify -p sheprd-remote-control
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    # Replace the executables rather than rewrite them in place: macOS keeps
    # a signed file's old signature with its inode, so reading the rewritten
    # pages kills the reader, and a chat still running the old sheprd-acp
    # keeps its own copy.
    rm -f "$app/Contents/MacOS/sheprd" "$app/Contents/MacOS/sheprd-acp" "$app/Contents/MacOS/sheprd-automate" "$app/Contents/MacOS/sheprd-remote-control" "$app/Contents/MacOS/sheprd-notify" "$app/Contents/MacOS/sheprd-nearby"
    cp target/{{profile}}/sheprd "$app/Contents/MacOS/sheprd"
    # The automation daemon, found beside the app's executable.
    cp target/{{profile}}/sheprd-automate "$app/Contents/MacOS/sheprd-automate"
    codesign --force --sign - "$app/Contents/MacOS/sheprd-automate"
    # Chats the app starts run the sheprd-acp beside its executable.
    cp target/{{profile}}/sheprd-acp "$app/Contents/MacOS/sheprd-acp"
    # Remote control runs the sheprd-remote-control beside it as a user service.
    cp target/{{profile}}/sheprd-remote-control "$app/Contents/MacOS/sheprd-remote-control"
    # Notifications post from the sheprd-notify beside it while it is closed.
    cp target/{{profile}}/sheprd-notify "$app/Contents/MacOS/sheprd-notify"
    # Bluetooth pairing and presence run the Swift helper beside it; without
    # it the app pairs over the network only.
    xcrun swiftc -O -swift-version 6 macos/sheprd-nearby/main.swift macos/sheprd-nearby/Framing.swift \
        macos/sheprd-nearby/Bonjour.swift macos/sheprd-nearby/Central.swift -o "$app/Contents/MacOS/sheprd-nearby"
    # macOS Share Sheet extension (Sheprd.app/Contents/PlugIns/SheprdShare.appex).
    share_appex="$app/Contents/PlugIns/SheprdShare.appex"
    rm -rf "$share_appex"
    mkdir -p "$share_appex/Contents/MacOS"
    xcrun swiftc -O -swift-version 6 -module-name SheprdShare -parse-as-library \
        -Xlinker -e -Xlinker _NSExtensionMain \
        -framework AppKit -framework SwiftUI -framework Foundation -framework UniformTypeIdentifiers \
        ios/SheprdRemoteCore/Sources/SheprdRemoteCore/Live/BranchProposal.swift \
        macos/sheprd-share/Models.swift macos/sheprd-share/ControlSocket.swift \
        macos/sheprd-share/ShareViewController.swift macos/sheprd-share/ShareView.swift \
        -o "$share_appex/Contents/MacOS/SheprdShare"
    cp macos/sheprd-share/Info.plist "$share_appex/Contents/Info.plist"
    plutil -replace CFBundleIdentifier -string so.pen.herdr-gpui.dev.share "$share_appex/Contents/Info.plist"
    plutil -lint "$share_appex/Contents/Info.plist"
    codesign --force --sign - --entitlements assets/macos/SheprdShare.entitlements "$share_appex"
    # Every virtual Mac mounts this disk: the installer of Sheprd Agent,
    # which lets agents work inside it.
    bash scripts/build-machine-agent.sh "$app/Contents/Resources/MachineAgent.img"
    # Herdr 2 terminals run in the pinned herdr-core beside it, as releases
    # bundle it. Fetched once per profile; an offline build goes on without.
    core=target/{{profile}}/herdr-core
    if [ ! -f "$core" ]; then
        python3 scripts/release/fetch-herdr-core.py "$(rustc -vV | sed -n 's/^host: //p')" target/{{profile}} >/dev/null \
            || echo "warning: no herdr-core bundled; Herdr 2 terminals need one on PATH" >&2
    fi
    # Replace it only when the fetched copy is newer: a running core spawns
    # its terminal holder from its own path and refuses one whose file
    # changed, so re-copying the same pinned binary on every bundle broke
    # Herdr 2 terminals until `hc server restart`.
    bundled="$app/Contents/MacOS/herdr-core"
    if [ ! -f "$core" ]; then
        rm -f "$bundled"
    elif [ ! -f "$bundled" ] || [ "$core" -nt "$bundled" ]; then
        rm -f "$bundled"
        cp "$core" "$bundled"
        codesign --force --sign - "$bundled"
    fi
    for helper in acp automate remote-control nearby; do
        rm -f "$app/Contents/MacOS/herdr-$helper"
        cp "$app/Contents/MacOS/sheprd-$helper" "$app/Contents/MacOS/herdr-$helper"
    done
    cp assets/macos/Info.plist "$app/Contents/Info.plist"
    for lproj in assets/macos/*.lproj; do
        if [[ -d "$lproj" ]]; then cp -R "$lproj" "$app/Contents/Resources/"; fi
    done
    # LaunchServices and the Dock cache icons by bundle ID, so every worktree
    # build sharing the release ID competed with the installed app's icon.
    plutil -replace CFBundleIdentifier -string so.pen.herdr-gpui.dev "$app/Contents/Info.plist"
    icons=$(python3 scripts/release/build-icon.py macos "$app/Contents/MacOS/sheprd")
    cp "${icons%$'\n'*}" "$app/Contents/Resources/Sheprd.icns"
    cp "${icons##*$'\n'}" "$app/Contents/Resources/Assets.car"
    plutil -lint "$app/Contents/Info.plist"
    # The linker's ad-hoc signature names the bare executable and binds no
    # Info.plist, so services that trust the bundle ID refuse the app:
    # notification authorization fails without a prompt. Ad-hoc sign the
    # assembled bundle so its identity is so.pen.herdr-gpui.dev. Machine tabs
    # need the entitlements: Virtualization refuses a process without its own.
    codesign --force --sign - --entitlements assets/macos/Sheprd.entitlements "$app"

# Link the actual optimized application and exercise its CLI without a desktop.
test-build: build-release
    cargo test --locked --release -p sheprd-gpui --test cli

# Fail on source files over 1,000 lines.
check-file-size:
    bash scripts/check-file-size.sh

# Fail when a `keep-sorted start`/`end` region is out of order.
check-sorted:
    python3 scripts/test_check_sorted.py
    python3 scripts/check-sorted.py

# Fail when a Fluent message does not parse, repeats, or is unused, or an
# `fl!` names none (docs/i18n.md).
check-i18n:
    PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_check_i18n.py
    python3 scripts/check-i18n.py

# Fail when the generated mobile design tokens differ from
# design/mobile-tokens.json (docs/mobile-design-system.md).
check-mobile-tokens:
    PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_mobile_tokens.py
    python3 scripts/mobile-tokens.py --check

# Regenerate the iOS and Android design tokens from design/mobile-tokens.json.
mobile-tokens:
    python3 scripts/mobile-tokens.py

# Sort every `keep-sorted start`/`end` region in place.
sort:
    python3 scripts/check-sorted.py --fix

# Compile the remote control web app's stylesheet (commit the result) with
# the Tailwind standalone CLI v4, so building the crate needs no Node.
web-css:
    tailwindcss --input crates/sheprd-remote-control/src/web/assets/input.css --output crates/sheprd-remote-control/src/web/assets/app.css --minify

# The iOS app (ios/README.md). Not part of `ci`, which runs on Linux too;
# the iOS workflow runs these on macOS.
ios-generate:
    cd ios && xcodegen -q
    python3 ios/tools/test_branding.py

# The fleet log library the app links, built from Rust (ios/tools/build-fleet-ffi.sh).
ios-fleet-ffi:
    sh ios/tools/build-fleet-ffi.sh

# Swift package tests, against the fixtures the daemon's Rust tests write.
ios-test: ios-fleet-ffi
    PYTHONDONTWRITEBYTECODE=1 python3 ios/tools/test_next_build.py
    PYTHONDONTWRITEBYTECODE=1 python3 ios/tools/test_testflight_notes.py
    PYTHONDONTWRITEBYTECODE=1 python3 ios/tools/test_signing.py
    PYTHONDONTWRITEBYTECODE=1 python3 ios/tools/test_ota.py
    cd ios/SheprdRemoteCore && swift test

# Unsigned build of the app and its extensions for the simulator.
ios-build: ios-fleet-ffi ios-generate
    cd ios && xcodebuild -project SheprdRemote.xcodeproj -scheme SheprdRemote -destination 'generic/platform=iOS Simulator' -derivedDataPath build CODE_SIGNING_ALLOWED=NO -quiet build

# Archive and upload to TestFlight, taking the key from `pass` when unset.
ios-testflight: ios-fleet-ffi
    #!/usr/bin/env bash
    set -euo pipefail
    # CI sets these from the `testflight` environment's secrets; here what
    # the environment leaves unset comes from `pass`. The key ID and team
    # are not secret.
    export APPLE_TEAM_ID="${APPLE_TEAM_ID:-VJAHQVZ96V}"
    export ASC_KEY_ID="${ASC_KEY_ID:-VACF2WK94S}"
    if [ -z "${ASC_ISSUER_ID:-}" ] || [ -z "${ASC_KEY_P8:-}" ]; then
        echo "Reading the App Store Connect key from pass: tap your YubiKey if it asks."
    fi
    if [ -z "${ASC_ISSUER_ID:-}" ]; then
        ASC_ISSUER_ID=$(pass show apple/app-store-connect-issuer-id | head -1)
        export ASC_ISSUER_ID
    fi
    if [ -z "${ASC_KEY_P8:-}" ]; then
        ASC_KEY_P8=$(pass show "herdr-gpui/apple-api-key-$ASC_KEY_ID")
        export ASC_KEY_P8
    fi
    echo "Credentials ready (key $ASC_KEY_ID, team $APPLE_TEAM_ID)."
    sh ios/tools/testflight.sh

# Restore the headless iOS OTA signing credentials from `pass` into
# IOS_OTA_SIGNING_DIR (default ~/.config/sheprd/ios-ota). Refuses to replace
# different files there unless given `--force`.
ios-ota-key *flags:
    #!/usr/bin/env bash
    set -euo pipefail
    dest="${IOS_OTA_SIGNING_DIR:-$HOME/.config/sheprd/ios-ota}"
    p12_entry="${IOS_SIGNING_P12_PASS_ENTRY:-herdr-gpui/ios-ci-development-p12-base64}"
    pass_entry="${IOS_SIGNING_PASSPHRASE_PASS_ENTRY:-herdr-gpui/ios-ci-development-p12-passphrase}"
    key_id="${ASC_KEY_ID:-VACF2WK94S}"
    issuer_entry="${ASC_ISSUER_ID_PASS_ENTRY:-apple/app-store-connect-issuer-id}"
    key_entry="${ASC_KEY_PASS_ENTRY:-herdr-gpui/apple-api-key-$key_id}"
    force=0
    for flag in {{flags}}; do
        case "$flag" in
            --force) force=1 ;;
            *) echo "unknown flag: $flag (expected --force)" >&2; exit 2 ;;
        esac
    done
    command -v pass >/dev/null || { echo "pass is not installed" >&2; exit 1; }
    mkdir -p "$dest"
    chmod 700 "$dest"
    tmp="$(mktemp -d "$dest/.tmp.XXXXXX")"
    trap 'rm -rf "$tmp"' EXIT
    echo "Reading iOS OTA signing credentials from pass: tap your YubiKey if it asks."
    pass show "$p12_entry" | base64 -d > "$tmp/signing.p12"
    [ -s "$tmp/signing.p12" ] || { echo "pass entry $p12_entry decoded to an empty file" >&2; exit 1; }
    pass show "$pass_entry" | awk 'NR==1 { print }' > "$tmp/signing.passphrase"
    [ -s "$tmp/signing.passphrase" ] || { echo "pass entry $pass_entry is empty" >&2; exit 1; }
    printf '%s\n' "$key_id" > "$tmp/asc-key-id"
    pass show "$issuer_entry" | awk 'NR==1 { print }' > "$tmp/asc-issuer-id"
    [ -s "$tmp/asc-issuer-id" ] || { echo "pass entry $issuer_entry is empty" >&2; exit 1; }
    pass show "$key_entry" > "$tmp/auth-key.p8"
    [ -s "$tmp/auth-key.p8" ] || { echo "pass entry $key_entry is empty" >&2; exit 1; }
    chmod 600 "$tmp"/*
    files=(signing.p12 signing.passphrase asc-key-id asc-issuer-id auth-key.p8)
    for name in "${files[@]}"; do
        if [ -e "$dest/$name" ] && ! cmp -s "$tmp/$name" "$dest/$name" && [ "$force" -ne 1 ]; then
            echo "$dest/$name holds different contents; rerun with --force to replace it" >&2
            exit 1
        fi
    done
    changed=0
    for name in "${files[@]}"; do
        if [ ! -e "$dest/$name" ] || ! cmp -s "$tmp/$name" "$dest/$name"; then
            mv "$tmp/$name" "$dest/$name"
            changed=1
        fi
    done
    if [ "$changed" -eq 0 ]; then
        echo "$dest already holds the headless iOS OTA signing credentials"
    else
        echo "Restored headless iOS OTA signing credentials to $dest"
    fi

# Build Sheprd for the team's devices and share it with paired phones, to
# install over the air through a relay that serves install links.
ios-ota: ios-fleet-ffi
    sh ios/tools/ota.sh

# Render the native screen mockups in a headless simulator.
ios-mockups appearance="dark" round="2":
    ios/Mockups/render.sh {{appearance}} {{round}}

# Screenshot every Design Catalog page, dark and light, on an iOS simulator
# and a running Android emulator (docs/mobile-design-system.md).
mobile-catalog-shots:
    sh ios/tools/catalog-shots.sh
    bash android/tools/catalog-shots.sh

# The Android app (android/README.md).
android-fleet-ffi:
    bash android/tools/build-fleet-ffi.sh

# Pure-JVM Kotlin module tests against the daemon's Rust fixtures and vectors.
android-test:
    cd android && ./gradlew :core-tunnel:test :core-model:test :core-nearby:test :core-relay:test :core-terminal:test :core-github:test :core-voice:test :core-fleet-log:test :core-luau:test

# Assemble the Android direct (sideload / OTA) debug APK, with the Rust
# library that draws chat diagrams and replays the fleet log.
android-build: android-fleet-ffi
    cd android && ./gradlew :app:assembleDirectDebug

# Reads the `pass` entry ANDROID_DEBUG_KEY_PASS_ENTRY (default
# sheprd/android-debug-keystore, stored base64) into ANDROID_DEBUG_KEYSTORE_PATH
# (relative to android/app, as Gradle reads it) or
# ~/.config/sheprd/android-debug.keystore. Refuses to replace a different key
# there unless given `--force`.
#
# Restore the private shared Android debug signing key from `pass`.
android-debug-key *flags:
    #!/usr/bin/env bash
    set -euo pipefail
    entry="${ANDROID_DEBUG_KEY_PASS_ENTRY:-sheprd/android-debug-keystore}"
    dest="${ANDROID_DEBUG_KEYSTORE_PATH:-$HOME/.config/sheprd/android-debug.keystore}"
    # Gradle resolves a relative ANDROID_DEBUG_KEYSTORE_PATH against android/app.
    case "$dest" in /*) ;; *) dest="$PWD/android/app/$dest" ;; esac
    force=0
    for flag in {{flags}}; do
        case "$flag" in
            --force) force=1 ;;
            *) echo "unknown flag: $flag (expected --force)" >&2; exit 2 ;;
        esac
    done
    command -v pass >/dev/null || { echo "pass is not installed" >&2; exit 1; }
    mkdir -p "$(dirname "$dest")"
    tmp="$(mktemp "$dest.XXXXXX")"
    trap 'rm -f "$tmp"' EXIT
    pass show "$entry" | base64 -d > "$tmp"
    [ -s "$tmp" ] || { echo "pass entry $entry decoded to an empty file" >&2; exit 1; }
    chmod 600 "$tmp"
    if [ -e "$dest" ]; then
        if cmp -s "$tmp" "$dest"; then echo "$dest already holds the shared debug key"; exit 0; fi
        if [ "$force" -ne 1 ]; then
            echo "$dest holds a different key; rerun with --force to replace it" >&2; exit 1
        fi
    fi
    mv "$tmp" "$dest"
    trap - EXIT
    echo "Restored the shared debug key to $dest"

# Build the Android direct APK and share it with paired phones for over-the-air
# install (encrypted in-app download + temporary relay install page).
android-ota: android-fleet-ffi
    bash android/tools/ota.sh

test-mockup-wait:
    python3 .claude/skills/gpui-mockup/scripts/test_wait.py

test-pr-closure:
    PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_close_low_confidence_prs.py

# Mirrors the `deploy` job of .github/workflows/site.yml from this checkout:
# generate /docs in a throwaway venv, verify and keep the live signed mobile feeds,
# then upload website/site with no Netlify build. It refuses a dirty tree or
# a commit not on origin/main unless given `--allow-unpublished`;
# `--dry-run` does everything but the upload. Needs the `netlify` CLI, logged
# in (`netlify login`) or given NETLIFY_AUTH_TOKEN; NETLIFY_SITE_ID overrides
# the site. relays.json.sig is signed only by CI's `sign-relays` job, so this
# deploy publishes none (any local one is deleted, never uploaded stale):
# clients keep their last good relay list until the next CI deploy signs it.
#
# Deploy sheprd.org to Netlify production, docs included, without a Netlify build.
site-deploy *flags:
    #!/usr/bin/env bash
    set -euo pipefail
    allow_unpublished=0 dry_run=0
    for flag in {{flags}}; do
        case "$flag" in
            --allow-unpublished) allow_unpublished=1 ;;
            --dry-run) dry_run=1 ;;
            *) echo "error: unknown flag $flag (expected --allow-unpublished or --dry-run)" >&2; exit 2 ;;
        esac
    done
    site_id="${NETLIFY_SITE_ID:-3847f83c-d98c-47f1-8306-ad63e64ece75}"
    command -v netlify >/dev/null || { echo "error: the netlify CLI is missing: npm install --global netlify-cli" >&2; exit 1; }
    netlify api getCurrentUser >/dev/null 2>&1 || { echo "error: netlify is not logged in: run netlify login or set NETLIFY_AUTH_TOKEN" >&2; exit 1; }
    dirty="$(git status --porcelain --untracked-files=all)"
    git fetch --quiet origin main
    published=1
    git merge-base --is-ancestor HEAD origin/main || published=0
    if [ -n "$dirty" ] || [ "$published" = 0 ]; then
        [ -n "$dirty" ] && { echo "The working tree is not clean:"; echo "$dirty"; } >&2
        [ "$published" = 0 ] && echo "HEAD $(git rev-parse --short HEAD) is not on origin/main." >&2
        if [ "$allow_unpublished" = 0 ]; then
            echo "error: refusing to deploy; pass --allow-unpublished to deploy it anyway" >&2
            exit 1
        fi
        echo "Deploying anyway (--allow-unpublished)." >&2
    fi
    venv="$(mktemp -d "${TMPDIR:-/tmp}/sheprd-docs-venv.XXXXXX")"
    trap 'rm -rf "$venv"' EXIT
    python3 -m venv "$venv"
    PIP_DISABLE_PIP_VERSION_CHECK=1 "$venv/bin/pip" install --quiet --require-hashes -r website/requirements.txt
    "$venv/bin/python" website/tools/docs.py
    python3 -B website/tools/preserve_changelogs.py
    test -f website/site/docs/index.html || { echo "error: website/site/docs/index.html was not generated" >&2; exit 1; }
    if [ -e website/site/relays.json.sig ]; then
        echo "Removing website/site/relays.json.sig: only CI signs the relay list." >&2
        rm -f website/site/relays.json.sig
    fi
    deploy=(netlify deploy --prod --dir=website/site --no-build --site "$site_id"
        --message "just site-deploy $(git rev-parse --short HEAD)")
    if [ "$dry_run" = 1 ]; then
        echo "Dry run; would run: ${deploy[*]}"
        exit 0
    fi
    echo "Publishing without relays.json.sig; the next CI deploy signs the relay list again." >&2
    "${deploy[@]}"

# Sheprd's public relay list, website/site/relays.json, which clients take
# only when signed (docs/relay-plan.md). Each recipe stamps a new serial and
# expiry, signs with your OpenPGP key (a hardware key tap), and checks the
# result as clients will. Commit relays.json and relays.json.asc together;
# the site workflow adds its own Ed25519 signature when it deploys.
relays_list := "website/site/relays.json"
relays_key := "310320A8CC1C5BA86AD09040C0451BADF7649BBF"
announcements_file := "website/site/announcements.json"

# List a new public relay; its QUIC pin comes from its /v1/info.
relays-add endpoint region name:
    python3 scripts/relays.py add {{relays_list}} "{{endpoint}}" --region "{{region}}" --name "{{name}}"
    just relays-sign

# Take a public relay off the list.
relays-remove endpoint:
    python3 scripts/relays.py remove {{relays_list}} "{{endpoint}}"
    just relays-sign

# Create open public relays at REGION.relay.sheprd.org, then check them; publishes nothing.
relays-deploy +regions:
    bash scripts/public-relays.sh deploy {{regions}}

# Wait for public relays' DNS, HTTPS, and QUIC, then print their relays-add lines.
relays-check +regions:
    bash scripts/public-relays.sh check {{regions}}

# For example: just announce 2026-12-09-relays --level warning --title "Relay maintenance"
#   --link-label Details --link-url https://sheprd.org/docs/relays/ [--platform ios ...]
# Show every Sheprd user a message until they close it; only the newest shows.
[positional-arguments]
announce id +options:
    python3 scripts/announcements.py add {{announcements_file}} "$@"
    just announce-sign

# Take a message off the announcements.
announce-remove id:
    python3 scripts/announcements.py remove {{announcements_file}} "{{id}}"
    just announce-sign

# Re-stamp and re-sign the announcements as they are, before they expire.
announce-sign:
    python3 scripts/announcements.py stamp {{announcements_file}}
    gpg --local-user {{relays_key}} --armor --detach-sign --yes --output {{announcements_file}}.asc {{announcements_file}}
    cargo run --quiet --locked -p sheprd-announcements --example announcements -- {{announcements_file}} --asc {{announcements_file}}.asc

# Re-stamp and re-sign the list as it is, before it expires.
relays-sign:
    python3 scripts/relays.py stamp {{relays_list}}
    gpg --local-user {{relays_key}} --armor --detach-sign --yes --output {{relays_list}}.asc {{relays_list}}
    cargo run --quiet --locked -p sheprd-relay-directory --example relays -- {{relays_list}} --asc {{relays_list}}.asc

# The relay's DigitalOcean user data picks the right domain.
test-relay-deploy:
    PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_relay_deploy.py

# The push relay's DigitalOcean user data and secrets scripts.
test-push-relay-deploy:
    PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_push_relay_deploy.py

# The relay list editor behind `just relays-*`.
test-relays:
    PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_relays.py

# The announcements editor behind `just announce*`.
test-announcements:
    PYTHONDONTWRITEBYTECODE=1 python3 scripts/test_announcements.py

ci: format-check check-file-size check-sorted check-i18n check-mobile-tokens check-artwork lint test test-mockup-wait test-pr-closure test-relay-deploy test-push-relay-deploy test-relays test-announcements

# Tools are listed in scripts/setup-ci.sh; Docker for lint-linux is only checked.
# Install the tools local CI-equivalent runs need, on macOS or Ubuntu.
setup-ci:
    bash scripts/setup-ci.sh

# Cross type-check the Windows target without a Windows machine. CI lints the
# MSVC target on a Windows runner; this uses the GNU target because a Mac or
# Linux host cannot supply the MSVC C toolchain some dependencies build against.
# Needs `rustup target add x86_64-pc-windows-gnu` and mingw-w64
# (`brew install mingw-w64`, or `apt install gcc-mingw-w64-x86-64`).
lint-windows:
    CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc \
    AR_x86_64_pc_windows_gnu=x86_64-w64-mingw32-ar \
    cargo clippy --locked --workspace --all-targets --all-features \
        --target x86_64-pc-windows-gnu -- -D warnings
    CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc \
    AR_x86_64_pc_windows_gnu=x86_64-w64-mingw32-ar \
    cargo clippy --locked --workspace --all-targets --no-default-features \
        --target x86_64-pc-windows-gnu -- -D warnings

# Clippy for Linux in the Ubuntu 24.04 that CI uses, from any host with Docker.
# A cfg gate that is wrong only on Linux is invisible from macOS, and
# lint-windows only covers Windows. The container runs the host architecture;
# pass a platform, for example linux/amd64 on Apple Silicon, for the other one.
lint-linux platform="":
    bash scripts/lint-linux.sh {{platform}}

# Audit the GitHub workflows for injection, over-broad permissions, and unpinned actions.
audit-workflows:
    zizmor .github/

# License, advisory, and source checks over the dependency graph.
audit-deps:
    cargo deny check

# Sign published release artifacts with the local GPG key (YubiKey). Not a CI step.
sign-release *args:
    ./scripts/gpg-sign-release.sh {{args}}

# Verify published checksums, Sigstore and provenance; optional local GPG approval.
verify-release *args:
    ./scripts/verify-release.sh {{args}}

# Check commit subjects the way CI does; the changelog is generated from them.
check-commits base="origin/main":
    python3 scripts/release/check-commit-messages.py range "{{base}}..HEAD"

# Install the hooks, and the merge settings that cut repeated conflict work,
# for this checkout and every worktree of it.
hooks:
    git config core.hooksPath .githooks
    git config rerere.enabled true
    git config rerere.autoupdate true
    git config merge.cargo-lock.name "Cargo.lock: keep one side, then rebuild with Cargo"
    git config merge.cargo-lock.driver "bash scripts/git/merge-cargo-lock.sh %O %A %B"
    @echo "Hooks, rerere, and the Cargo.lock merge driver are configured."

# What changed since the last release tag, straight from git history.
changelog-unreleased:
    git-cliff --config cliff.toml --unreleased

# The whole generated changelog; it is never tracked in git.
changelog:
    git-cliff --config cliff.toml

# Exactly what a release would publish: CHANGELOG.md and RELEASE_NOTES.md.
# Windows counts as signed once WINDOWS_SIGNING_SUBJECT is set, as in
# release.yml; set WINDOWS_SIGNED=true or false to preview either without gh.
changelog-release version output:
    #!/usr/bin/env bash
    set -euo pipefail
    if [[ -z ${WINDOWS_SIGNED:-} ]]; then
        if [[ -n $(gh variable get WINDOWS_SIGNING_SUBJECT --repo sheprd-labs/sheprd 2>/dev/null) ]]; then
            WINDOWS_SIGNED=true
        else
            WINDOWS_SIGNED=false
        fi
    fi
    WINDOWS_SIGNED=$WINDOWS_SIGNED bash scripts/release/generate-changelog.sh "{{version}}" "{{output}}"

# Owner-only remote release; CI derives the YYYYMMDD.COUNTER version itself.
release:
    bash scripts/release/dispatch.sh

# Owner-only beta: a GitHub prerelease that only `[updates] channel = "beta"`
# installs see, kept out of Homebrew until promoted.
release-beta:
    bash scripts/release/dispatch.sh --beta

# Owner-only: make a published beta the latest stable release, then update Homebrew.
release-promote version:
    bash scripts/release/dispatch.sh --promote "{{version}}"

# Local universal signed/notarized DMG; does not publish anything.
dmg $VERSION:
    bash scripts/release/build-macos.sh "$VERSION"

# Static checks and mocked release tests; does not dispatch or publish anything.
release-check:
    for script in scripts/*.sh scripts/release/*.sh; do bash -n "$script" || exit; done
    PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s scripts/release/tests -v
    PYTHONDONTWRITEBYTECODE=1 python3 scripts/release/test-release-security.py
    actionlint .github/workflows/*.yml
    zizmor .github/
    git diff --check
