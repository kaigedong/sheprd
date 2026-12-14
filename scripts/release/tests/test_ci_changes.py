"""Exercise CI path selection against real Git histories."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest


SCRIPT = Path(__file__).resolve().parents[2] / "ci-changes.sh"


class GitFixture(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.git("init", "-q")
        # Auto maintenance detaches a gc that can still be writing to .git
        # when the directory is removed, failing cleanup.
        self.git("config", "gc.auto", "0")
        self.git("config", "maintenance.auto", "false")
        self.git("-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                 "commit", "--allow-empty", "-qm", "initial")
        self.base = self.git("rev-parse", "HEAD").strip()

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.root, text=True)

    def commit_path(self, path):
        target = self.root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text("fixture\n")
        self.git("add", "--", path)
        self.git("-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                 "commit", "-qm", "fixture")

    def outputs(self, event="pull_request", base=None):
        lines = subprocess.check_output(
            ["bash", str(SCRIPT)], cwd=self.root, text=True,
            env={**os.environ, "EVENT": event, "BASE": base or self.base,
                 "HEAD_SHA": self.git("rev-parse", "HEAD").strip()},
        ).splitlines()
        outputs = dict(line.split("=", 1) for line in lines)
        self.assertEqual(len(outputs), len(lines), lines)
        return outputs

    def detect(self, event="pull_request", base=None):
        return f"code={self.outputs(event, base)['code']}"


class CiChanges(GitFixture):
    def test_documentation_and_setup_skip_native_jobs(self):
        for path in ("setup.sh", "README.md", "crates/sheprd-gpui/README.md",
                     "scripts/release/README.md", "assets/social-preview-dark.png",
                     "assets/social-preview-light.svg", "assets/icons/sheprd-icon-badge.png",
                     "assets/icons/sheprd-icon-badge.svg", "site/index.html",
                     "site/assets/site.js", ".github/workflows/site.yml"):
            self.commit_path(path)
            self.assertEqual(self.detect(), "code=false", path)

    def test_build_inputs_trigger_native_jobs(self):
        for path in ("crates/sheprd-gpui/src/main.rs", "Cargo.lock", "Cargo.toml",
                     "assets/icon.png", "assets/icons/sheprd-icon-clean.png",
                     ".cargo/config.toml", "rust-toolchain.toml",
                     "scripts/install-linux-deps.sh", ".github/workflows/ci.yml"):
            self.base = self.git("rev-parse", "HEAD").strip()
            self.commit_path(path)
            self.assertEqual(self.detect(), "code=true", path)

    def test_scripts_and_other_workflows_run_only_the_script_checks(self):
        # Neither a release-tooling script nor another workflow is built by
        # a native job, so a pull request changing one runs only the script checks.
        for path in ("scripts/release/dispatch.sh", "scripts/release/package-linux.sh",
                     "scripts/release/tests/test_release.py", "scripts/check-sorted.py",
                     "scripts/screencast/screencast.py", ".github/workflows/android.yml",
                     ".github/workflows/release.yml", ".github/actions/sign-artifacts/action.yml",
                     ".claude/skills/gpui-mockup/scripts/wait.py"):
            self.base = self.git("rev-parse", "HEAD").strip()
            self.commit_path(path)
            outputs = self.outputs()
            self.assertEqual((outputs["code"], outputs["scripts"]), ("false", "true"), path)

    def test_release_inputs_run_native_jobs_on_main(self):
        # A merge changing what a release is made of publishes a beta, which
        # needs the full CI run of that commit.
        for path in ("scripts/release/package-linux.sh", ".github/workflows/release.yml",
                     ".github/workflows/nix.yml", ".github/actions/sign-artifacts/action.yml"):
            self.base = self.git("rev-parse", "HEAD").strip()
            self.commit_path(path)
            self.assertEqual(self.outputs("push")["code"], "true", path)
            self.assertEqual(self.outputs("merge_group")["code"], "true", path)

    def test_tooling_outside_releases_runs_no_native_jobs_on_main(self):
        for path in ("scripts/release/dispatch.sh", "scripts/release/tests/test_release.py",
                     "scripts/release/check-commit-messages.py", "scripts/check-sorted.py",
                     ".github/workflows/android.yml", ".github/workflows/site.yml"):
            self.base = self.git("rev-parse", "HEAD").strip()
            self.commit_path(path)
            self.assertEqual(self.outputs("push")["code"], "false", path)

    def test_documentation_runs_no_script_checks(self):
        for path in ("docs/updating.md", "scripts/release/README.md", ".claude/skills/release/SKILL.md"):
            self.base = self.git("rev-parse", "HEAD").strip()
            self.commit_path(path)
            outputs = self.outputs()
            self.assertEqual((outputs["code"], outputs["scripts"]), ("false", "false"), path)

    def test_files_crates_embed_or_test_trigger_native_jobs(self):
        # The app embeds the skills it installs, Markdown and all, and
        # sheprd-relay's tests check the published relay list.
        for path in ("skills/herdr-mods/SKILL.md", "skills/herdr-gpui-browser/examples/page.html",
                     "website/site/relays.json", "website/site/relays.json.asc"):
            self.base = self.git("rev-parse", "HEAD").strip()
            self.commit_path(path)
            self.assertEqual(self.detect(), "code=true", path)

    def test_deletions_trigger_native_jobs(self):
        self.commit_path("crates/example.rs")
        self.base = self.git("rev-parse", "HEAD").strip()
        self.git("rm", "crates/example.rs")
        self.git("-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                 "commit", "-qm", "delete")
        self.assertEqual(self.detect(), "code=true")

    def test_manual_and_unknown_base_run_native_jobs(self):
        self.assertEqual(self.detect("workflow_dispatch"), "code=true")
        self.assertEqual(self.outputs("workflow_dispatch")["scripts"], "true")
        self.assertEqual(self.detect("push", "0" * 40), "code=true")

    def test_push_checks_entire_range(self):
        self.commit_path("crates/example.rs")
        self.commit_path("README.md")
        self.assertEqual(self.detect("push"), "code=true")

    def test_pull_request_ignores_base_branch_only_changes(self):
        self.git("checkout", "-qb", "base")
        self.commit_path("crates/base-only.rs")
        base_tip = self.git("rev-parse", "HEAD").strip()
        self.git("checkout", "-qb", "topic", self.base)
        self.commit_path("setup.sh")
        self.assertEqual(self.detect(base=base_tip), "code=false")


class WindowsPackageChanges(GitFixture):
    """The optimized Windows packaging check runs only for its own inputs."""

    def test_windows_packaging_inputs_run_the_installer_check(self):
        for path in ("scripts/release/package-windows.py", "scripts/release/windows-installer.py",
                     "scripts/release/sheprd.iss", "scripts/release/installer/en-US.isl",
                     "site/install.ps1",
                     "crates/sheprd-launcher/src/main.rs", "crates/sheprd-gpui/windows_resource.rs",
                     "assets/icons/Sheprd.ico", "assets/icons/windows/wizard-128.png",
                     ".github/workflows/ci.yml"):
            self.base = self.git("rev-parse", "HEAD").strip()
            self.commit_path(path)
            self.assertEqual(self.outputs()["windows_package"], "true", path)

    def test_other_changes_skip_the_installer_check(self):
        for path in ("crates/sheprd-gpui/src/app.rs", "Cargo.lock", "README.md",
                     "scripts/release/package-linux.sh"):
            self.base = self.git("rev-parse", "HEAD").strip()
            self.commit_path(path)
            self.assertEqual(self.outputs()["windows_package"], "false", path)

    def test_manual_and_unknown_base_run_the_installer_check(self):
        self.assertEqual(self.outputs("workflow_dispatch")["windows_package"], "true")
        self.assertEqual(self.outputs("push", "0" * 40)["windows_package"], "true")


class WebsiteChanges(GitFixture):
    """The website job and what a website-only change skips."""

    def test_website_only_changes_skip_native_jobs(self):
        for path in ("website/docs/install.md", "website/site/index.html",
                     "website/tools/docs.py", "website/tools/docs-theme/docs.js",
                     "website/tools/test_homepage.cjs", "website/tools/package.json",
                     "website/tools/package-lock.json",
                     "website/requirements.txt", "website/netlify.toml",
                     "docs/cli.md", "site/tests/test_website.py"):
            self.base = self.git("rev-parse", "HEAD").strip()
            self.commit_path(path)
            outputs = self.outputs()
            self.assertEqual((outputs["code"], outputs["website"]), ("false", "true"), path)

    def test_markdown_anywhere_checks_the_docs(self):
        # Docs pages link to READMEs and other guides, so moving one can break them.
        for path in ("README.md", "crates/sheprd-gpui/README.md"):
            self.base = self.git("rev-parse", "HEAD").strip()
            self.commit_path(path)
            self.assertEqual(self.outputs()["website"], "true", path)

    def test_build_inputs_also_check_the_docs(self):
        self.commit_path("crates/sheprd-gpui/config-gpui.example.toml")
        self.assertEqual(self.outputs()["website"], "true")

    def test_other_changes_skip_the_website_job(self):
        self.commit_path("setup.sh")
        self.assertEqual(self.outputs()["website"], "false")

    def test_manual_and_unknown_base_check_the_website(self):
        self.assertEqual(self.outputs("workflow_dispatch")["website"], "true")
        self.assertEqual(self.outputs("push", "0" * 40)["website"], "true")
