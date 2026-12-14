"""Publishing contracts for website/site, the page Netlify serves at sheprd.org."""
from html.parser import HTMLParser
import importlib.util
import sys
from pathlib import Path
from urllib.parse import urlsplit
import re
import struct
import subprocess
import tomllib
import unittest

ROOT = Path(__file__).resolve().parents[2]
WEBSITE = ROOT / "website/site"


def docs_pages():
    """sheprd.org/docs pages; site/docs is only built at deploy time."""
    spec = importlib.util.spec_from_file_location("docs_build", ROOT / "website/tools/docs.py")
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return {slug for _, slugs in module.NAV for slug in slugs}, module.HOME


class Page(HTMLParser):
    def __init__(self, path):
        super().__init__()
        self.links = []
        self.ids = set()
        self.feed(path.read_text())

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if "id" in attrs:
            self.ids.add(attrs["id"])
        self.links += [attrs[key] for key in ("href", "src") if key in attrs]
        if attrs.get("property") == "og:image":
            self.links.append(attrs["content"])


class WebsiteTests(unittest.TestCase):
    def test_netlify_builds_website_site_from_its_own_config(self):
        config = tomllib.loads((ROOT / "website/netlify.toml").read_text())
        self.assertEqual(config["build"]["publish"], "site")
        self.assertNotIn("base", config["build"])
        result = subprocess.run(["bash", "-c", config["build"]["ignore"]], timeout=5)
        self.assertNotEqual(result.returncode, 0, "exit 0 would skip the build")
        canonical = [r for r in config["redirects"] if r["status"] == 301]
        self.assertEqual({r["from"] for r in canonical}, {
            "http://www.sheprd.org/*", "https://www.sheprd.org/*"})
        self.assertTrue(all(r["to"] == "https://sheprd.org/:splat" for r in canonical))

    def test_private_files_stay_out_of_the_published_folder(self):
        for name in ("README.md", "netlify.toml"):
            with self.subTest(file=name):
                self.assertFalse((WEBSITE / name).exists())

    def test_links_resolve_inside_the_published_folder(self):
        for path in WEBSITE.rglob("*.html"):
            page = Page(path)
            for link in page.links:
                parsed = urlsplit(link)
                if parsed.netloc and parsed.netloc != "sheprd.org":
                    continue
                with self.subTest(page=path.name, link=link):
                    if parsed.path.startswith("/docs/") and not (WEBSITE / "docs/index.html").is_file():
                        slugs, home = docs_pages()
                        self.assertIn(parsed.path.strip("/").removeprefix("docs").strip("/") or home, slugs)
                        continue
                    if not parsed.path or parsed.path == "/":
                        target = path if not parsed.path else WEBSITE / "index.html"
                    elif parsed.path.startswith("/"):
                        target = WEBSITE / parsed.path.lstrip("/")
                    else:
                        target = path.parent / parsed.path
                    if target.is_dir():
                        target = target / "index.html"
                    self.assertTrue(target.resolve().is_relative_to(WEBSITE), target)
                    self.assertTrue(target.is_file(), target)
                    if parsed.fragment:
                        self.assertIn(parsed.fragment, Page(target).ids)

    def test_installers_and_llms_match_site(self):
        for name in ("install.sh", "install.ps1", "llms.txt"):
            with self.subTest(file=name):
                self.assertEqual((WEBSITE / name).read_bytes(), (ROOT / "site" / name).read_bytes())

    def test_relay_list_is_valid_and_served_as_json(self):
        """sheprd.org/relays.json lists Sheprd's relays; an empty list means
        none are available for now. The Rust parser checks it too."""
        import json

        listing = json.loads((WEBSITE / "relays.json").read_text())
        self.assertEqual(listing["version"], 1)
        self.assertIsInstance(listing["relays"], list)
        for relay in listing["relays"]:
            self.assertTrue(relay["endpoint"].startswith("https://"), relay)
        headers = (WEBSITE / "_headers").read_text()
        rule = headers.split("/relays.json", 1)[1]
        self.assertIn("Content-Type: application/json", rule)
        self.assertIn("Cache-Control: public, max-age=300", rule)

    def test_relay_setup_docs_exist_where_clients_link(self):
        """sheprd_relay_directory::SETUP_URL points at the relays docs page."""
        source = (ROOT / "crates/sheprd-relay-directory/src/lib.rs").read_text()
        self.assertIn('SETUP_URL: &str = "https://sheprd.org/docs/relays/"', source)
        # Settings opens the deploy page beside the private relay setting.
        self.assertIn('DEPLOY_URL: &str = "https://sheprd.org/relay/"', source)
        self.assertTrue((WEBSITE / "relay/index.html").is_file())
        slugs, _ = docs_pages()
        self.assertIn("relays", slugs)
        page = (ROOT / "website/docs/relays.md").read_text()
        self.assertIn("cloud.digitalocean.com/apps/new?repo=https://github.com/sheprd-labs/sheprd", page)
        self.assertIn("(https://sheprd.org/relay/)", page)

    def test_relay_deploy_page_talks_only_to_digitalocean_and_github(self):
        """sheprd.org/relay holds a DigitalOcean token: no inline script, and
        connections only to DigitalOcean's API, GitHub's raw files, and the
        sslip.io names the relays answer at."""
        page = (WEBSITE / "relay/index.html").read_text()
        self.assertNotRegex(page, r"<script(?![^>]*\bsrc=)")
        self.assertNotIn("style=", page)
        rule = (WEBSITE / "_headers").read_text().split("\n/relay/*\n", 1)[1].split("\n\n", 1)[0]
        policy = re.search(r"Content-Security-Policy: (.*)", rule).group(1)
        self.assertIn("default-src 'none'", policy)
        self.assertIn("script-src 'self';", policy)
        connect = re.search(r"connect-src ([^;]*)", policy).group(1).split()
        self.assertEqual(connect, ["https://api.digitalocean.com", "https://raw.githubusercontent.com", "https://*.sslip.io"])

    def test_scripts_are_served_as_text(self):
        headers = (WEBSITE / "_headers").read_text()
        for name in ("install.sh", "install.ps1", "llms.txt"):
            with self.subTest(file=name):
                self.assertIn(f"/{name}\n  Content-Type: text/plain; charset=utf-8", headers)

    def test_homepage_footer_contains_only_resource_links(self):
        html = (WEBSITE / "index.html").read_text()
        footer = re.search(r"<footer\b[^>]*>(.*?)</footer>", html, re.S)
        self.assertIsNotNone(footer)
        text = " ".join(re.sub(r"<[^>]+>", "", footer.group(1)).split())
        self.assertEqual(text, "Read the guides · Release notes · Source code · Apache 2.0")
        self.assertNotIn("herdr", footer.group(1).lower())
        self.assertIn('href="https://github.com/sheprd-labs/sheprd/blob/main/LICENSE">Apache 2.0</a>', footer.group(1))

    def test_page_has_no_mockup_chrome(self):
        html = (WEBSITE / "index.html").read_text()
        for leftover in ("concept-ribbon", "Back to gallery", "../", "(future)"):
            with self.subTest(leftover=leftover):
                self.assertNotIn(leftover, html)

    def test_page_has_no_media_label_pills(self):
        html = (WEBSITE / "index.html").read_text()
        css = (WEBSITE / "assets/base.css").read_text() + (WEBSITE / "assets/site.css").read_text()
        for leftover in ("tag-illustration", "tag-screenshot", "fig-tag", "lanes-tag"):
            with self.subTest(leftover=leftover):
                self.assertNotIn(leftover, html)
                self.assertNotIn(leftover, css)
        self.assertNotIn("Real screenshot", html)

    def test_masthead_links_no_page_sections(self):
        html = (WEBSITE / "index.html").read_text()
        nav = re.search(r"<nav .*?</nav>", html, re.S).group(0)
        self.assertEqual(re.findall(r'href="(#[^"]*)"', nav), ["#get"])

    def test_masthead_shows_the_repository_and_its_stars(self):
        html = (WEBSITE / "index.html").read_text()
        nav = re.search(r"<nav .*?</nav>", html, re.S).group(0)
        self.assertIn('<a class="repo" href="https://github.com/sheprd-labs/sheprd">', nav)
        # Hidden until the count arrives, so a failed request leaves a plain link.
        self.assertIn('id="stars" hidden', nav)
        self.assertIn('id="stars-n"', nav)
        self.assertIn("stargazers_count", (WEBSITE / "assets/site.js").read_text())

    def test_homepage_describes_backend_choice_and_dates_source_figures(self):
        html = (WEBSITE / "index.html").read_text()
        features = (WEBSITE / "assets/features.js").read_text()
        self.assertRegex(html, r'github\.com/sheprd-labs/sheprd/tree/[0-9a-f]{40}">\w+ \d+, \d{4}</a>[^<]*Rust crates')
        self.assertIn('href="/docs/terminals/"', html)
        self.assertIn("tmux", features)

    def test_masthead_links_to_discord_with_its_icon(self):
        for page in ("index.html", "testflight/index.html"):
            with self.subTest(page=page):
                html = (WEBSITE / page).read_text()
                nav = re.search(r"<nav .*?</nav>", html, re.S).group(0)
                link = re.search(
                    r'<a class="repo" href="https://discord\.gg/GE4JRp8kaX" aria-label="Discord">.*?</a>',
                    nav,
                    re.S,
                )
                self.assertIsNotNone(link)
                self.assertIn('<svg class="mark"', link.group(0))

    def test_mobile_install_routes_prefer_testflight_and_keep_app_store(self):
        html = (WEBSITE / "index.html").read_text()
        for section in ("hero-install", "ch4", "p-phone"):
            with self.subTest(section=section):
                content = html.split(f'id="{section}"', 1)[1].split("</section>", 1)[0]
                self.assertLess(content.index('href="/testflight/"'), content.index('href="/ios/"'))
                self.assertIn('href="/ios/">App Store</a> version gets updates later', content)
                self.assertIn('href="/android/"', content)
        self.assertIn("Google Play closed beta", html)
        self.assertNotIn("native app in TestFlight beta", html)
        self.assertNotIn("No public link", html)
        self.assertNotIn("no public link", html)
        page = (WEBSITE / "testflight/index.html").read_text()
        self.assertIn('href="/ios/">App Store</a>', page)
        self.assertEqual(page.count('href="https://testflight.apple.com/join/6nZes3NY"'), 1)

    def test_the_testflight_invite_lives_only_on_its_page(self):
        # A new invite link is changed in one file; every other link goes there.
        invite = "testflight.apple.com/join/"
        for path in WEBSITE.rglob("*"):
            if path.is_file() and path.suffix in (".html", ".js", ".txt"):
                with self.subTest(file=str(path.relative_to(WEBSITE))):
                    count = path.read_text().count(invite)
                    self.assertEqual(count, 1 if path == WEBSITE / "testflight/index.html" else 0)
        app = (ROOT / "crates/sheprd-gpui/src/remote/dialog.rs").read_text()
        self.assertIn('"https://sheprd.org/testflight/"', app)
        self.assertIn("https://sheprd.org/testflight/", (ROOT / "README.md").read_text())

    def test_hidden_attribute_beats_author_display_rules(self):
        for base in (WEBSITE, ROOT / "design/sheprd-website"):
            with self.subTest(base=base.name):
                css = (base / "assets/base.css").read_text()
                self.assertIn("[hidden] { display: none !important; }", css)

    def test_credential_copy_keeps_the_teleport_exception(self):
        for base in (WEBSITE, ROOT / "design/sheprd-website"):
            with self.subTest(base=base.name):
                data = (base / "assets/features.js").read_text()
                self.assertNotIn("never leave", data)
                self.assertIn("Teleport can lend your GitHub CLI token", data)

    def test_herdrui_worker_serves_current_installers_and_the_notice(self):
        worker = ROOT / "website/herdrui"
        self.assertEqual((worker / "public/index.html").read_bytes(),
                         (ROOT / "design/sheprd-website/herdrui-rename/index.html").read_bytes())
        source = (worker / "worker.js").read_text()
        for name in ("install.sh", "install.ps1", "llms.txt"):
            with self.subTest(file=name):
                self.assertIn(f"'/{name}'", source)
                self.assertEqual((worker / "public" / name).read_bytes(), (WEBSITE / name).read_bytes())

    def test_social_metadata_is_complete(self):
        html = (WEBSITE / "index.html").read_text()
        for tag in ('property="og:site_name"', 'property="og:image:width" content="1200"',
                    'property="og:image:height" content="630"', 'property="og:image:alt"',
                    'name="twitter:image"', 'name="twitter:title"', 'name="twitter:description"'):
            with self.subTest(tag=tag):
                self.assertIn(tag, html)
        description = re.search(r'<meta name="description" content="([^"]*)"', html).group(1)
        self.assertLessEqual(len(description), 160)

    def test_social_image_url_is_versioned_the_same_everywhere(self):
        html = (WEBSITE / "index.html").read_text()
        social_image = re.compile(r'(?:property="og:image"|name="twitter:image") content="([^"]*)"')
        urls = social_image.findall(html)
        self.assertEqual(len(urls), 2)
        self.assertEqual(urls[0], urls[1], "bump ?v= on both tags")
        self.assertRegex(urls[0], r"\?v=\d+$")
        image = urlsplit(urls[0]).path
        for page in [*WEBSITE.glob("*/index.html"), ROOT / "website/tools/docs-theme/page.html"]:
            if page.parent == WEBSITE / "docs":
                continue  # Generated from the template at deploy time.
            for link in social_image.findall(page.read_text()):
                if urlsplit(link).path == image:
                    self.assertEqual(link, urls[0], f"stale social card in {page}")

    def test_herdrui_notice_announces_the_rename_when_shared(self):
        worker = ROOT / "website/herdrui"
        html = (worker / "public/index.html").read_text()
        urls = re.findall(r'(?:property="og:image"|name="twitter:image") content="([^"]*)"', html)
        self.assertEqual(len(urls), 2)
        self.assertEqual(urls[0], urls[1], "bump ?v= on both tags")
        parsed = urlsplit(urls[0])
        self.assertEqual(parsed.netloc, "herdrui.dev")
        self.assertRegex(parsed.query, r"^v=\d+$")
        self.assertIn(f"'{parsed.path}'", (worker / "worker.js").read_text())
        data = (worker / "public" / parsed.path.lstrip("/")).read_bytes()
        self.assertEqual(data[:8], b"\x89PNG\r\n\x1a\n")
        self.assertEqual(struct.unpack(">II", data[16:24]), (1200, 630))
        self.assertIn('property="og:url" content="https://herdrui.dev/"', html)

    def test_hero_commands_match_the_get_sheprd_section(self):
        html = (WEBSITE / "index.html").read_text()
        script = (WEBSITE / "assets/site.js").read_text()
        self.assertIn('id="hero-install"', html)
        self.assertIn('href="#get"', html)
        for command in ("brew install sheprd-labs/tap/sheprd",
                        "curl -fsSL https://sheprd.org/install.sh | sh",
                        "irm https://sheprd.org/install.ps1 | iex"):
            with self.subTest(command=command):
                self.assertIn(command, script)
                self.assertIn(command, html)

    def test_window_screenshots_open_large(self):
        page = (WEBSITE / "index.html").read_text()
        links = re.findall(r'<a class="zoom" href="([^"]+)" aria-label="([^"]+)"><img src="([^"]+)"', page)
        shown = re.findall(r'<img src="([^"]+)" width="1800"', page)
        self.assertEqual([small for _, _, small in links], shown)
        self.assertEqual(len({label for _, label, _ in links}), len(links))
        for large, _, small in links:
            with self.subTest(small):
                self.assertGreater((WEBSITE / large).stat().st_size, (WEBSITE / small).stat().st_size)
        self.assertIn('querySelectorAll("a.zoom")', (WEBSITE / "assets/site.js").read_text())

    def test_hero_platform_bar_links_to_testflight_without_javascript(self):
        html = (WEBSITE / "index.html").read_text()
        bar = re.search(r'<div class="ins-os"[^>]*>(.*?)</div>', html, re.S)
        self.assertIsNotNone(bar)
        self.assertRegex(bar.group(1), r'<a href="/testflight/"[^>]*>iOS</a>')


if __name__ == "__main__":
    unittest.main()
