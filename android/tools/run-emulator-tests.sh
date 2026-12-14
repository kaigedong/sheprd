#!/usr/bin/env bash
# Run the two prebuilt APKs on android-emulator-runner's disposable emulator.
set -euo pipefail
[[ "${ANDROID_SERIAL:-}" =~ ^emulator-[0-9]+$ ]] || {
  echo "Expected ANDROID_SERIAL to name the CI emulator" >&2
  exit 1
}
adb -s "$ANDROID_SERIAL" install -t emulator-apks/app.apk
adb -s "$ANDROID_SERIAL" install -t emulator-apks/tests.apk

# am instrument can exit zero even when the tests crash or fail. Require a
# positive test count in the final JUnit summary, including for single tests.
adb -s "$ANDROID_SERIAL" shell am instrument -w \
  org.sheprd.remote.debug.test/androidx.test.runner.AndroidJUnitRunner |
  tr -d '\r' | awk '
    { print }
    NF { last = $0 }
    END { exit !(last ~ /^OK \([1-9][0-9]* tests?\)$/) }
  '
