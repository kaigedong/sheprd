"""Carry the last signed production feeds through a deploy without the site key."""

import http.client
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PUBLIC_KEY = ROOT / "crates/sheprd-relay-directory/keys/actions.ed25519.hex"
ED25519_SPKI = bytes.fromhex("302a300506032b6570032100")
LIMIT = 64 + 512 * 1024


def download(name):
    connection = http.client.HTTPSConnection("sheprd.org", timeout=15)
    try:
        connection.request("GET", "/" + name, headers={"Cache-Control": "no-cache"})
        with connection.getresponse() as response:
            if response.status != 200:
                raise ValueError(f"Cannot preserve {name}: HTTP {response.status}")
            return response.read(LIMIT + 1)
    finally:
        connection.close()


def preserve(output):
    # Never publish an unchecked local copy or replace either feed if the
    # other download fails. The signed prefix matches Call::VerifyChangelog.
    with tempfile.TemporaryDirectory(dir=output) as tmp:
        work = Path(tmp)
        public = work / "public.der"
        public.write_bytes(ED25519_SPKI + bytes.fromhex(PUBLIC_KEY.read_text().strip()))
        for platform in ("ios", "android"):
            name = f"{platform}-changelog.json"
            signed = download(name + ".signed")
            if not 64 < len(signed) <= LIMIT:
                raise ValueError(f"Invalid size for {name}")
            message = work / "message"
            signature = work / "signature"
            message.write_bytes(f"sheprd-{platform}-changelog-v1\n".encode() + signed[64:])
            signature.write_bytes(signed[:64])
            result = subprocess.run(
                ["openssl", "pkeyutl", "-verify", "-rawin", "-pubin", "-keyform", "DER",
                 "-inkey", public, "-in", message, "-sigfile", signature], capture_output=True)
            if result.returncode:
                raise ValueError(f"Cannot verify {name} with OpenSSL 3: {result.stderr.decode(errors='replace')}")
            (work / name).write_bytes(signed[64:])
            (work / (name + ".signed")).write_bytes(signed)
        for path in work.glob("*-changelog.json*"):
            path.replace(output / path.name)


if __name__ == "__main__":
    preserve(ROOT / "website/site")
