"""Build plain-text phone changelogs from the source of each shipped app.

Store promotions are independent of desktop releases. Each promotion pins
one source in mobile-releases.json. One git range covers all newer betas,
so repeated TestFlight notes and intermediate tags cannot duplicate rows.
"""

import argparse
import json
import re
import subprocess
import sys
from datetime import date
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "ios/tools"))
from testflight_notes import SUBJECT, entry

PATHS = {
    "ios": ["ios/SheprdRemote", "ios/Shared", "ios/Luau", "ios/SheprdRemoteCore/Sources",
            "ios/SheprdRemoteWatch", "ios/SheprdRemoteWidgets", "ios/SheprdRemoteShare",
            "ios/SheprdRemoteNotifications", "crates/sheprd-relay/swift/Sources"],
    "android": ["android/app/src/main", "android/app/src/play", "android/app/src/direct",
                ":(glob)android/core-*/src/main/**"],
}
MAX_BYTES = 512 * 1024


def git(*args, root=ROOT):
    return subprocess.check_output(["git", "-C", root, *args], text=True, encoding="utf-8")


def changes(platform, start, end, root):
    revision = f"{start}..{end}" if start else end
    log = git("log", "--date-order", "--no-merges", "--format=%B%x00", revision, "--",
              *PATHS[platform], "design/components/kit.luau", "crates/sheprd-fleet-ffi/src",
              ":(exclude,glob)**/*.md", root=root)
    seen = set()
    rows = []
    for message in log.split("\0"):
        message = message.strip()
        match = SUBJECT.match(message)
        if match and match["scope"] == ("ios" if platform == "android" else "android"):
            continue
        item = entry(message)
        if not item or not item[1] or item in seen:
            continue
        seen.add(item)
        kind, text = item
        rows.append({"kind": "New" if kind == "Added" else kind, "text": text[:300]})
    return rows


def history(platform, releases, builds, root=ROOT):
    # Use ancestry, not the tag spelling, upload time or workflow completion
    # order. A rerun of an old commit must never roll the changelog back.
    main = git("rev-list", "--first-parent", "HEAD", root=root).splitlines()
    positions = {sha: i for i, sha in enumerate(main)}
    versions = [r["version"] for r in releases]
    if len(set(versions)) != len(versions) or not all(re.fullmatch(r"[0-9]+(?:\.[0-9]+)+", v) for v in versions):
        raise ValueError("Expected unique store versions")
    for release in releases:
        if not release["build"].isdigit():
            raise ValueError("Expected a store build number")
        if "date" in release:
            date.fromisoformat(release["date"])
    sources = [r["source"] for r in releases]
    if any(sha not in positions for sha in sources) or any(
        positions[a] >= positions[b] for a, b in zip(sources, sources[1:])
    ):
        raise ValueError(f"{platform} releases must be on main, newest first")
    boundary = positions[sources[0]] if sources else len(main)
    betas = {sha for sha in builds if positions.get(sha, boundary) < boundary}
    result = []
    if betas:
        newest = min(betas, key=positions.get)
        result.append({"builds": len(betas),
                       "changes": changes(platform, sources[0] if sources else None, newest, root)})
    for i, release in enumerate(releases[:20]):
        previous = sources[i + 1] if i + 1 < len(sources) else None
        result.append({"version": release["version"], "build": release["build"],
                       "date": release.get("date") or git("show", "-s", "--format=%cs", sources[i], root=root).strip(),
                       "changes": changes(platform, previous, sources[i], root)})
    return result


def android_builds():
    # Direct APKs are released even when Play later refuses a track update.
    tags = git("tag", "--list", "android-v*", "--format=%(refname:short) %(objectname) %(*objectname)")
    return [row.split()[-1] for row in tags.splitlines() if re.match(r"android-v\d{8}\.\d+ ", row)]


def api(path):
    return json.loads(subprocess.check_output(["gh", "api", "repos/{owner}/{repo}/actions/" + path], timeout=30))


def unreleased(releases, root=ROOT):
    """Commits on main after the newest store promotion: the only possible betas."""
    revision = f"{releases[0]['source']}..HEAD" if releases else "HEAD"
    return set(git("rev-list", "--first-parent", revision, root=root).splitlines())


def uploaded(run):
    jobs = api(f"runs/{run['id']}/jobs")["jobs"]
    return any(job["name"] == "TestFlight upload" and job["conclusion"] == "success" for job in jobs)


def ios_runs(query):
    path = "workflows/ios.yml/runs?branch=main&per_page=100" + query
    for page in range(1, 11):
        runs = api(f"{path}&page={page}")["workflow_runs"]
        yield from (run for run in runs if run["event"] in ("push", "workflow_dispatch"))
        if len(runs) < 100:
            break


def ios_builds(candidates):
    # Keep the full successful-run window even through long bursts of cancellations.
    sources = {run["head_sha"] for run in ios_runs("&status=success")}
    # The website dispatch can still be running, fail or be cancelled after
    # TestFlight accepted the build. Only check jobs for missing beta sources.
    for run in ios_runs(""):
        sha = run["head_sha"]
        if sha in candidates and sha not in sources and (run["conclusion"] == "success" or uploaded(run)):
            sources.add(sha)
    return sources


def encode(feed, limit=MAX_BYTES):
    """Keep the newest complete releases as the history grows."""
    def packed(rows):
        return json.dumps(rows, separators=(",", ":"), ensure_ascii=False).encode()

    if not feed:
        raise ValueError("No published builds found")
    while len(feed) > 1 and len(packed(feed)) > limit:
        feed = feed[:-1]
    data = packed(feed)
    if len(data) > limit:
        # One exceptionally long beta cycle can fill the entire budget.
        # Keep the prefix in order and make the cutoff visible.
        changes = feed[0]["changes"]
        notice = {"kind": "More", "text": "Older changes omitted."}
        low, high = 0, len(changes)
        while low < high:
            middle = (low + high + 1) // 2
            if len(packed([dict(feed[0], changes=changes[:middle] + [notice])])) <= limit:
                low = middle
            else:
                high = middle - 1
        data = packed([dict(feed[0], changes=changes[:low] + [notice])])
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    releases = json.loads((ROOT / "website/mobile-releases.json").read_text())
    ios = ios_builds(unreleased(releases["ios"]))
    for platform, builds in (("android", android_builds()), ("ios", ios)):
        feed = history(platform, releases[platform], builds)
        (args.output / f"{platform}-changelog.json").write_bytes(encode(feed))


if __name__ == "__main__":
    main()
