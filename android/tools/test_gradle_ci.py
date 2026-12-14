"""Offline coverage for Gradle's plain-console dependency failures."""

import io
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from gradle_ci import relay, retry_delay

HEADER = b"* What went wrong:\n"
DOWNLOAD = (
    b"   > Could not GET 'https://repo.maven.apache.org/maven2/org/example.pom'. "
    b"Received status code 429 from server: Too Many Requests\n"
)


class GradleRetryTests(unittest.TestCase):
    def limited(self, log):
        output = io.BytesIO()
        limited = relay(io.BytesIO(log), output)
        self.assertEqual(output.getvalue(), log)
        return limited

    def test_rate_limited_download_keeps_the_whole_log(self):
        for method in (b"GET", b"HEAD"):
            error = DOWNLOAD.replace(b"GET", method)
            self.assertTrue(self.limited(HEADER + error + error + b"* Try:\nBUILD FAILED\n"))

    def test_unrelated_failures_and_task_output_do_not_retry(self):
        self.assertFalse(self.limited(DOWNLOAD + HEADER + b"Test 429 failed\n* Try:\n" + DOWNLOAD))
        self.assertFalse(self.limited(HEADER + DOWNLOAD.replace(b"429", b"403")))
        self.assertFalse(self.limited(HEADER + DOWNLOAD.replace(b"GET", b"POST")))

    def test_backoff_is_bounded_and_stops_on_success_or_another_failure(self):
        self.assertEqual([retry_delay(1, True, i) for i in range(3)], [30, 60, None])
        for status in (0, 2, -15, 130):
            self.assertIsNone(retry_delay(status, True, 1))
        self.assertIsNone(retry_delay(1, False, 1))


if __name__ == "__main__":
    unittest.main()
