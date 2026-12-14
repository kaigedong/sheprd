# sheprd.org

The page Netlify publishes at <https://sheprd.org>. It is plain HTML, CSS and
JavaScript; the docs are generated from Markdown in GitHub Actions. The root
`site/` is separate and stays with herdrui.dev.

```sh
python3 -m http.server -d website/site 8000
```

Python's server does not emulate Netlify headers or redirects. The Netlify
project uses base directory `website`, so it reads `website/netlify.toml`, which
publishes `website/site`. Only that folder is deployed, so this README and the
config stay private.

Automatic Netlify builds are disabled in the project's settings. The
[`Deploy website` workflow](../.github/workflows/site.yml) deploys on pushes to
`main` that change the published site, its docs sources, or deployment inputs.
Changes to the separate `herdrui/` worker do not trigger it. In GitHub's
**Settings → Environments → website**, restrict deployment branches to `main`
and configure environment secrets `NETLIFY_AUTH_TOKEN` (a Netlify personal access
token) and `NETLIFY_SITE_ID` (the sheprd.org project ID). The deploy job uses this
environment. CI generates the docs, then uploads the static
folder from the repository root with:

```sh
netlify deploy --prod --dir=website/site --no-build
```

This skips Netlify's build pipeline; production uploads are serialized.

To deploy by hand, run `just site-deploy` from a clean checkout of a commit on
`origin/main`. It does what the workflow's `deploy` job does: generates the
docs in a throwaway venv, then runs the command above against the sheprd.org
project. Never run that `netlify deploy` alone: without the generated
`site/docs/`, production loses <https://sheprd.org/docs/>. The recipe needs OpenSSL 3 on PATH to verify both signed
mobile feeds from production and the `netlify` CLI, logged in with
`netlify login` or given `NETLIFY_AUTH_TOKEN`
(`NETLIFY_SITE_ID` overrides the project). `--dry-run` does everything but the
upload; `--allow-unpublished` deploys a dirty tree or a commit not on
`origin/main`.

A local deploy cannot sign the relay list: `relays.json.sig` comes only from
the workflow's `sign-relays` job, whose key stays in CI. The recipe deletes
any local `site/relays.json.sig` rather than publish a stale one, so
production serves `relays.json` unsigned by CI until the workflow deploys
again. Clients ignore a list neither signer signed and keep their last good
one (`docs/relay-plan.md`), so rerun the workflow (**Actions → Deploy website
→ Run workflow**) after a manual deploy.

If `sign-relays` fails, for instance when the `relays` environment lacks
`RELAYS_SIGNING_KEY`, the workflow still deploys the site, without
`relays.json.sig`, and the run stays red. Clients then take the list through
the committed `relays.json.asc`; fix the job and rerun the workflow to publish
the signature. Manual deploys and CI deploys where feed generation or signing
failed reuse the current production changelogs. If either signed file cannot
be downloaded and verified, the deploy stops before upload. Run the website
workflow to publish fresh signed notes.

`herdrui/` is the separate Cloudflare Worker for herdrui.dev, and is not
published by Netlify; see [`herdrui/README.md`](herdrui/README.md).

`site/install.sh`, `site/install.ps1` and `site/llms.txt` here must match the
copies in the root `site/`,
and `site/tests/test_website.py` checks that. Keep `site/assets/features.js` in step
with `design/sheprd-website/FEATURE-INVENTORY.md`, and describe availability
honestly: status badges and platform caveats are part of the page.

To update the social card, replace `site/assets/sheprd-social-preview.png`
(1200×630), update both image alt tags in `site/index.html`, and raise the
`?v=` number wherever that image appears in `site/` and `tools/docs-theme/page.html`.
The new URL prompts crawlers to fetch the updated image.

Run `python3 -m unittest discover -s site/tests` for the publishing contracts.
The **Website and docs** job also tests the platform picker, tour, image zoom,
feature filters and Replay in Chromium. To run those tests from the repository
root with Node.js 22:

```sh
npm ci --prefix website/tools --ignore-scripts
website/tools/node_modules/.bin/playwright install --only-shell chromium
node website/tools/test_homepage.cjs
```

On Linux, add `--with-deps` to the install command for system libraries.
Set `SHEPRD_TEST_CHROMIUM` to use an existing Chromium
binary, `SHEPRD_SITE_SCREENSHOTS` to save captures in a local directory, or
`SHEPRD_SITE_URL` to test a locally served homepage.

The homepage is static. The tour panels in `site/index.html` use stable
fragments such as `#tour-sharing` in `data-fragment`. Keep each tab’s `aria-controls` paired
with its panel ID. The screenshots are WebP versions of the native captures
in `docs/screenshots/` at the repository root. Preserve their dimensions
and add descriptive alt text when replacing them. Mark additions verified
only in the code as `source` in `site/assets/features.js` until the release
and platform coverage are confirmed.

## Docs

<https://sheprd.org/docs/> is built from Markdown in CI before the upload:
`website/docs/*.md` holds the user guides, and `docs/automations.md`,
`docs/mods.md` and `docs/cli.md` are rendered from where they are, so each
guide has one copy. `tools/docs.py` lists every page in its `NAV`, in reading
order, and writes `site/docs/`, which is not tracked: parallel pull requests
edit `docs/cli.md` all the time, and committed HTML would make each conflict.
The look is `tools/docs-theme/`.

A page in `website/docs/` starts with front matter, then its `# Title` and a
lead paragraph; `##` headings make its table of contents:

```markdown
---
title: SSH hosts
blurb: Your build box in the same window.
status: shipped
platforms: macOS, Linux, Windows
---

# SSH hosts

What this page covers, in a sentence or two.
```

`blurb` shows in navigation and search. `status` is `shipped`, `optin`,
`experimental` or `testflight`; leave it and `platforms` out of pages that
are not about one feature. A blockquote that starts with bold text, such as
`> **Note.** ...`, becomes a callout. Link pages by file name
(`[Cloud](cloud.md#sandbox-images)`) and anything else in the repository by
its relative path; links outside the pages become GitHub links. A broken
link, missing heading, or page missing from `NAV` fails the build.

Build and preview, from the repository root:

```sh
python3 -m venv /tmp/docs-venv
/tmp/docs-venv/bin/pip install --require-hashes -r website/requirements.txt
/tmp/docs-venv/bin/python website/tools/docs.py
python3 -m http.server -d website/site 8000   # then open /docs/
```

`docs.py --check` builds nothing and only reports problems; CI runs it and
`tools/test_docs.py`.

## Mobile changelogs

Settings → Version reads `/ios-changelog.json.signed` or
`/android-changelog.json.signed` on demand. Each file starts with a 64-byte
Ed25519 signature over `sheprd-ios-changelog-v1` or `sheprd-android-changelog-v1`,
a newline and the remaining JSON bytes. Only the protected `sign-relays` job
uses the site key. Both apps verify downloads and cached files with the
compiled-in public key before displaying plain text. Failed refreshes leave
the last verified copy available offline. The adjacent `.json` files are
for inspection.

After TestFlight upload or Android publication, a separate job dispatches
`site.yml` on main. The site generates both feeds before deploying, including
on manual deployments. To preview locally with full history and tags, run
`python3 -B website/tools/mobile_changelog.py website/site` from the repository
root. Run `python3 -B site/tests/test_mobile_changelog.py` for offline tests.

**When promoting a build to production**, prepend a record to the platform's
array in [mobile-releases.json](mobile-releases.json). Use the store version
(`version`), numeric build as a string (`build`), full main commit SHA
(`source`) and publication day (`date`, YYYY-MM-DD). Use the TestFlight notes'
Source line or the Android prerelease tag to find the commit. The original
iOS 1.0 build is from [upload 45743826193](https://github.com/sheprd-labs/sheprd/actions/runs/45743826193).
Without a date the source commit's day is shown. A store promotion does not
create a Git tag automatically. Merging the record refreshes the site,
including on phones running the same binary that was promoted.

The generator shows up to 20 production releases. It collects platform
changes since the preceding production commit, using TestFlight's subject
parser. All later beta changes appear once, newest first. Counts use distinct
main sources from Android APK tags or the last 1,000 successful iOS workflow
runs. For the latest 1,000 runs of any status, successful TestFlight upload
jobs also count even when a later job fails or is cancelled. Local uploads
and reruns of one source do not increase the count.
