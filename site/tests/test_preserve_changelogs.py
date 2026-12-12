"""Manual deploys keep only verified mobile release notes."""

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "website/tools"))
import preserve_changelogs as feeds


class PreserveTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        private = self.root / "test.pem"
        subprocess.run(["openssl", "genpkey", "-algorithm", "ED25519", "-out", private], check=True)
        der = subprocess.check_output(["openssl", "pkey", "-in", private, "-pubout", "-outform", "DER"])
        public = self.root / "public.hex"
        public.write_text(der[-32:].hex())
        key = patch.object(feeds, "PUBLIC_KEY", public)
        key.start()
        self.addCleanup(key.stop)
        self.files = {}
        for platform in ("ios", "android"):
            body = b'[{"builds":1,"changes":[]}]'
            message = self.root / "message"
            message.write_bytes(f"sheprd-{platform}-changelog-v1\n".encode() + body)
            signature = subprocess.check_output(["openssl", "pkeyutl", "-sign", "-rawin",
                                                 "-inkey", private, "-in", message])
            self.files[f"{platform}-changelog.json.signed"] = signature + body

    def test_manual_deploy_copies_signed_bytes_and_matching_json(self):
        with patch.object(feeds, "download", self.files.__getitem__):
            feeds.preserve(self.root)
        for name, data in self.files.items():
            self.assertEqual((self.root / name).read_bytes(), data)
            self.assertEqual((self.root / name.removesuffix(".signed")).read_bytes(), data[64:])

    def test_invalid_second_feed_stops_deploy_before_replacing_first(self):
        first = self.root / "ios-changelog.json.signed"
        first.write_bytes(b"previous")
        for bad in (self.files[first.name], self.files["android-changelog.json.signed"] + b" ",
                    b"", bytes(feeds.LIMIT + 1)):
            with patch.object(feeds, "download", side_effect=[self.files[first.name], bad]):
                with self.assertRaises(ValueError):
                    feeds.preserve(self.root)
            self.assertEqual(first.read_bytes(), b"previous")


if __name__ == "__main__":
    unittest.main()
