"""Run Gradle in Android CI, backing off only for rate-limited downloads."""

import re
import subprocess
import sys
import time
from collections.abc import Iterable
from typing import BinaryIO

# Keep the three attempts within the job budget even when Gradle spends
# several minutes trying multiple artifacts before reporting the failure.
BACKOFF_SECONDS = (30, 60)
RATE_LIMIT = re.compile(
    rb"Could not (?:GET|HEAD) 'https?://[^']+'\. Received status code 429 from server\b"
)


def relay(lines: Iterable[bytes], output: BinaryIO) -> bool:
    """Stream the full log and look for download errors in Gradle's failure report."""
    in_failure = False
    limited = False
    for line in lines:
        output.write(line)
        output.flush()
        if line.startswith(b"* "):
            in_failure = line.strip() == b"* What went wrong:"
        elif in_failure and RATE_LIMIT.search(line):
            limited = True
    return limited


def retry_delay(status: int, limited: bool, attempt: int) -> int | None:
    if status == 1 and limited and attempt < len(BACKOFF_SECONDS):
        return BACKOFF_SECONDS[attempt]
    return None


def run(args: list[str]) -> int:
    attempt = 0
    while True:
        with subprocess.Popen(
            ["./gradlew", *args], stdout=subprocess.PIPE, stderr=subprocess.STDOUT
        ) as process:
            assert process.stdout is not None
            limited = relay(process.stdout, sys.stdout.buffer)
            status = process.wait()
        delay = retry_delay(status, limited, attempt)
        if delay is None:
            return status if status >= 0 else 128 - status
        attempt += 1
        print(
            f"Gradle download hit HTTP 429. Retrying in {delay}s "
            f"(attempt {attempt + 1} of {len(BACKOFF_SECONDS) + 1}).",
            flush=True,
        )
        time.sleep(delay)


if __name__ == "__main__":
    sys.exit(run(sys.argv[1:]))
