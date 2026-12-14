"""Exercise the CI instrumentation verdict without connecting to a device."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest

RUN = Path(__file__).resolve().parents[3] / "android/tools/run-emulator-tests.sh"


class AndroidEmulator(unittest.TestCase):
    def run_tests(self, output, serial="emulator-5554", status=0):
        with tempfile.TemporaryDirectory() as directory:
            adb = Path(directory) / "adb"
            adb.write_text("""#!/bin/sh
echo "$@" >> calls
if [ "$3" = shell ]; then
    printf '%s' "$SUMMARY"
    exit "$STATUS"
fi
""")
            adb.chmod(0o755)
            env = dict(os.environ, PATH=directory + os.pathsep + os.environ["PATH"],
                       ANDROID_SERIAL=serial, SUMMARY=output, STATUS=str(status))
            result = subprocess.run(["bash", RUN], cwd=directory, env=env,
                                    capture_output=True, text=True)
            calls = Path(directory) / "calls"
            return result.returncode, calls.read_text().splitlines() if calls.exists() else []

    def test_installs_both_apks_and_runs_only_on_the_emulator(self):
        status, calls = self.run_tests("...\r\nTime: 4.5\r\n\r\nOK (3 tests)\r\n\r\n")
        self.assertEqual(status, 0)
        self.assertEqual(calls, [
            "-s emulator-5554 install -t emulator-apks/app.apk",
            "-s emulator-5554 install -t emulator-apks/tests.apk",
            "-s emulator-5554 shell am instrument -w "
            "org.sheprd.remote.debug.test/androidx.test.runner.AndroidJUnitRunner",
        ])

    def test_refuses_a_phone_or_unspecified_device(self):
        for serial in ("phone", ""):
            status, calls = self.run_tests("OK (1 test)", serial=serial)
            self.assertNotEqual(status, 0)
            self.assertEqual(calls, [])

    def test_requires_a_nonempty_successful_run_and_successful_adb(self):
        for summary in ("", "OK (0 tests)", "FAILURES!!!", "OK (1 test)\nProcess crashed."):
            self.assertNotEqual(self.run_tests(summary)[0], 0)
        self.assertNotEqual(self.run_tests("OK (1 test)", status=1)[0], 0)
