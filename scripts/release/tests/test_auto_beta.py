"""Every desktop merge to main publishes a beta; the newest one wins."""

import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

import test_ci_changes as changes

ROOT = Path(__file__).resolve().parents[3]
RELEASE = (ROOT / ".github/workflows/release.yml").read_text()
CI = (ROOT / ".github/workflows/ci.yml").read_text()


def push_paths(workflow):
    section = re.search(r"^  push:\n((?:    .*\n)+)", workflow, re.M)[1]
    assert "    branches: [main]\n" in section
    return re.findall(r"^      - '(.+)'$", section, re.M)


def starts(path, patterns):
    """GitHub's path filter: the last pattern that matches decides."""
    result = False
    for pattern in patterns:
        negated = pattern.startswith("!")
        expression = re.escape(pattern.removeprefix("!")).replace(r"\*\*/", "(?:.*/)?")
        expression = expression.replace(r"\*\*", ".*").replace(r"\*", "[^/]*")
        if re.fullmatch(expression, path):
            result = not negated
    return result


class Triggers(changes.GitFixture):
    def test_ci_and_the_beta_start_for_the_same_merges(self):
        # ci-gate needs a full CI run of the merged commit. Were the lists to
        # differ, one merge could replace CI without starting its own beta.
        self.assertEqual(push_paths(RELEASE), push_paths(CI))

    def test_they_start_exactly_when_ci_runs_every_platform(self):
        patterns = push_paths(CI)
        for path in ("crates/sheprd-gpui/src/app.rs", "assets/icon.png", ".cargo/config.toml",
                     "scripts/release/common.sh", ".github/workflows/ci.yml", "Cargo.toml", "Cargo.lock",
                     ".github/workflows/release.yml", ".github/workflows/nix.yml",
                     ".github/actions/sign-artifacts/action.yml", "scripts/install-linux-deps.sh",
                     "scripts/test-updater.py", "scripts/release/dispatch.sh",
                     "scripts/release/tests/test_release.py", "scripts/release/check-commit-messages.py",
                     "scripts/check-sorted.py", ".github/workflows/android.yml",
                     "rust-toolchain.toml", "rustfmt.toml", ".rustfmt.toml", "clippy.toml", ".clippy.toml",
                     "justfile", "mise.toml", "cliff.toml", "skills/herdr-mods/SKILL.md",
                     "website/site/relays.json", "website/site/relays.json.asc",
                     "macos/sheprd-nearby/Central.swift", "macos/sheprd-share/Info.plist",
                     "linux/sheprd-machine-agent/agent.py", "LICENSE", "NOTICE",
                     "crates/sheprd-acp/prompts/spoken.md", "crates/sheprd-chat-protocol/prompts/space-name.md",
                     "crates/sheprd-gpui/SOUND-NOTICE.md", "crates/sheprd-protocol/NOTICE.md",
                     "README.md", "crates/sheprd-gpui/README.md", "docs/cli.md", "setup.sh",
                     "assets/social-preview-dark.png", "assets/icons/sheprd-icon-badge.svg",
                     ".github/workflows/site.yml", "site/index.html", "website/site/index.html",
                     "ios/App/App.swift", "android/app/build.gradle.kts"):
            with self.subTest(path=path):
                self.base = self.git("rev-parse", "HEAD").strip()
                self.commit_path(path)
                self.assertEqual(self.outputs("push")["code"] == "true", starts(path, patterns))


class Inputs(unittest.TestCase):
    def test_every_file_the_crates_embed_starts_a_beta(self):
        # A file compiled into the app or a helper from a path missing in the
        # list would reach users only with a later, unrelated merge.
        patterns = push_paths(RELEASE)
        include = re.compile(r'include_(?:str|bytes)!\s*\(\s*(?:concat!\(\s*env!\("CARGO_MANIFEST_DIR"\),\s*)?"([^"]+)"')
        embedded = set()
        for source in (ROOT / "crates").rglob("*.rs"):
            if "tests" in source.stem or "tests" in source.parts or "preview" in source.parts:
                continue
            for path in include.findall(source.read_text()):
                crate = ROOT / "crates" / source.relative_to(ROOT / "crates").parts[0]
                base = crate if path.startswith("/") else source.parent
                target = Path(os.path.normpath(base / path.lstrip("/")))
                if target.is_file():
                    embedded.add(target.relative_to(ROOT).as_posix())
        # The crate READMEs are their rustdoc, not part of any build's output.
        embedded = {path for path in embedded if not path.endswith("README.md")}
        self.assertIn("linux/sheprd-machine-agent/agent.py", embedded)
        self.assertEqual([path for path in sorted(embedded) if not starts(path, patterns)], [])

    def test_every_file_the_packages_copy_starts_a_beta(self):
        patterns = push_paths(RELEASE)
        copied = set()
        for script in ("build-nearby.sh", "build-share-extension.sh", "package-macos.sh", "package-linux.sh",
                       "package-windows.py"):
            copied |= set(re.findall(r"(?:macos|assets|crates)/[\w./-]+\.\w+|\b(?:LICENSE|NOTICE)\b",
                                     (ROOT / "scripts/release" / script).read_text()))
        copied = {path for path in copied if (ROOT / path).is_file()}
        self.assertIn("macos/sheprd-nearby/Central.swift", copied)
        self.assertEqual([path for path in sorted(copied) if not starts(path, patterns)], [])


class StableOrder(unittest.TestCase):
    def check(self, candidate, latest):
        return subprocess.run([sys.executable, str(ROOT / "scripts/release/check-stable-order.py"), candidate, latest],
                              capture_output=True, text=True, timeout=10)

    def test_a_stable_release_never_moves_backwards(self):
        for candidate, latest in (("v20261210.131", "v20261210.130"), ("v20261211.5", "v20261210.130")):
            self.assertEqual(self.check(candidate, latest).returncode, 0)
        for candidate, latest in (("v20261210.120", "v20261210.130"), ("v20261210.130", "v20261210.130"),
                                  ("v20261209.200", "v20261210.1"), ("v20261210.9", "v20261210.10")):
            with self.subTest(candidate=candidate, latest=latest):
                result = self.check(candidate, latest)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("not newer than the latest stable", result.stderr)
        self.assertNotEqual(self.check("v20261210.1", "android-v20261210.1").returncode, 0)

    def test_it_is_checked_before_building_and_again_before_tagging(self):
        validate, publish = (RELEASE.split(f"\n  {job}:\n", 1)[1] for job in ("validate", "publish"))
        for job, version in ((validate, "version"), (publish, "VERSION")):
            call = (f'if [[ "$CHANNEL" == stable ]]; then\n'
                    '            latest=$(gh api repos/sheprd-labs/sheprd/releases/latest --jq .tag_name)\n'
                    f'            python3 scripts/release/check-stable-order.py "v${version}" "$latest"\n')
            self.assertIn(call, job)
        self.assertLess(publish.index("check-stable-order.py"), publish.index('"ref=refs/tags/v$VERSION"'))


class Runs(unittest.TestCase):
    def test_a_merge_never_cancels_the_running_beta(self):
        self.assertIn("  group: ${{ github.event_name == 'push' && 'main-beta' || 'manual-release' }}\n"
                      "  cancel-in-progress: false\n", RELEASE)

    def test_a_merge_is_always_a_beta(self):
        self.assertIn("CHANNEL: ${{ github.event_name == 'push' && 'beta' || inputs.channel }}", RELEASE)
        self.assertIn('[[ "$GITHUB_REF" == refs/heads/main && "$CHANNEL" == beta ]]', RELEASE)


class Notes(unittest.TestCase):
    def test_tags_without_a_stable_release_fold_into_the_notes(self):
        script = re.search(r"          set -euo pipefail\n          mkdir release-notes\n(?:          .*\n)+",
                           RELEASE)[0]
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name, body in {
                "gh": "printf 'v20261201.1\\nandroid-v20261202.5\\n'",
                "git": "printf 'v0.1.0\\nv20261201.1\\nv20261202.1\\nv20261203.120\\n'",
                "bash": "printf '%s\\n' \"$@\"; : > release-notes/RELEASE_NOTES.md",
            }.items():
                tool = root / name
                tool.write_text(f"#!/bin/sh\n{body}\n")
                tool.chmod(0o755)
            result = subprocess.run(["/bin/bash", "-c", script], cwd=root, capture_output=True, text=True,
                                    env={**os.environ, "PATH": f"{root}:{os.environ['PATH']}",
                                         "VERSION": "20261204.121"}, timeout=10)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.splitlines(),
                         ["scripts/release/generate-changelog.sh", "20261204.121", "release-notes",
                          "v20261202.1", "v20261203.120"])


if __name__ == "__main__":
    unittest.main()
