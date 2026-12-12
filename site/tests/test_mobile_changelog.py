"""Offline tests for the data published to both Settings screens."""
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "website/tools"))
import mobile_changelog as notes


class HistoryTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.git("init", "-q", "-b", "main")
        self.git("config", "user.name", "Test")
        self.git("config", "user.email", "test@example.org")
        self.git("config", "commit.gpgsign", "false")

    def git(self, *args):
        return notes.git(*args, root=self.root).strip()

    def commit(self, subject, file="ios/SheprdRemote/app"):
        path = self.root / file
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("a") as out:
            print(subject, file=out)
        self.git("add", file)
        self.git("commit", "-qm", subject)
        return self.git("rev-parse", "HEAD")

    def release(self, version, source):
        return {"version": version, "build": version.replace(".", ""), "source": source}

    def test_promoting_a_middle_beta_splits_the_range_once(self):
        first = self.commit("feat(ios): show the list")
        second = self.commit("fix(ios): remember selection (#32)")
        promoted = self.commit("feat(mobile): display photos")
        latest = self.commit("fix(ios): keep attachments")
        self.commit("feat(ios): unpublished")
        builds = [second, latest, first, promoted, second]
        releases = [self.release("1.0", first)]
        def history():
            return notes.history("ios", releases, builds, self.root)

        before = history()
        self.assertEqual(before[0]["builds"], 3)
        self.assertEqual([row["text"] for row in before[0]["changes"]],
                         ["Keep attachments", "Display photos", "Remember selection"])
        releases.insert(0, self.release("1.1", promoted))
        after = history()
        self.assertEqual(after[0], {"builds": 1, "changes": [{"kind": "Fixed", "text": "Keep attachments"}]})
        self.assertEqual(after[1]["changes"], before[0]["changes"][1:])
        self.assertEqual(after[2], before[1])
        releases.insert(0, self.release("1.2", latest))
        self.assertEqual([r["version"] for r in history()], ["1.2", "1.1", "1.0"])
        with self.assertRaises(ValueError):
            notes.history("ios", releases[::-1], builds, self.root)

    def test_beta_only_ten_builds_filtered_and_deduplicated(self):
        android = "android/app/src/main/app"
        builds = [self.commit(f"feat(android): change {i}", android) for i in range(10)]
        self.commit("feat(android): change 8", android)
        self.commit("fix(ios): unrelated")
        self.commit("test: hidden", android)
        self.commit("feat: demo", "android/app/src/test/demo")
        builds[-1] = self.commit("fix(security): check links", "android/core-model/src/main/model")
        feed = notes.history("android", [], builds, self.root)
        self.assertEqual(len(feed), 1)
        self.assertEqual(feed[0]["builds"], 10)
        self.assertEqual(len(feed[0]["changes"]), 11)
        self.assertEqual(feed[0]["changes"][0], {"kind": "Security", "text": "Check links"})

    def test_large_history_keeps_newest_changes_within_the_download_limit(self):
        rows = [{"kind": "New", "text": f"{i} · café"} for i in range(50)]
        encoded = notes.encode([{"builds": 50, "changes": rows}], limit=256)
        self.assertLessEqual(len(encoded), 256)
        kept = json.loads(encoded)[0]["changes"]
        self.assertEqual(kept[0], rows[0])
        self.assertEqual(kept[-1]["kind"], "More")
        self.assertEqual(kept[:-1], rows[:len(kept) - 1])

    @patch.object(notes, "api")
    def test_upload_counts_even_when_the_rest_of_the_run_did_not_succeed(self, api):
        runs = [{"event": "push", "head_sha": "fresh", "id": 1, "conclusion": None},
                {"event": "workflow_dispatch", "head_sha": "pending", "id": 2, "conclusion": None},
                {"event": "push", "head_sha": "dispatch-failed", "id": 3, "conclusion": "failure"},
                {"event": "push", "head_sha": "cancelled", "id": 4, "conclusion": "cancelled"},
                {"event": "push", "head_sha": "promoted", "id": 5, "conclusion": "failure"},
                {"event": "push", "head_sha": "prior", "id": 6, "conclusion": "success"},
                {"event": "pull_request", "head_sha": "fork", "id": 7, "conclusion": "success"}]
        uploads = {1: "success", 2: None, 3: "success", 4: "skipped"}
        def reply(path):
            if "status=success" in path:
                return {"workflow_runs": [run for run in runs if run["conclusion"] == "success"]}
            if path.startswith("workflows/"):
                return {"workflow_runs": runs}
            run = int(path.split("/")[1])
            return {"jobs": [{"name": "TestFlight upload", "conclusion": uploads[run]}]}
        api.side_effect = reply
        candidates = {"fresh", "pending", "dispatch-failed", "cancelled"}
        self.assertEqual(notes.ios_builds(candidates), {"fresh", "dispatch-failed", "prior"})
        # Promoted commits are never fetched job by job.
        self.assertNotIn(("runs/5/jobs",), [call.args for call in api.call_args_list])

    @patch.object(notes, "api")
    def test_cancelled_runs_do_not_displace_older_successful_builds(self, api):
        def reply(path):
            if "status=success" in path:
                return {"workflow_runs": [{"event": "push", "head_sha": "published", "conclusion": "success"}]}
            return {"workflow_runs": [{"event": "push", "head_sha": "old", "conclusion": "cancelled"}] * 100}
        api.side_effect = reply
        self.assertEqual(notes.ios_builds({"published"}), {"published"})
        self.assertEqual(api.call_count, 11)

    def test_unreleased_commits_follow_the_newest_promotion(self):
        first = self.commit("feat(ios): one")
        second = self.commit("feat(ios): two")
        self.assertEqual(notes.unreleased([self.release("1.0", first)], self.root), {second})
        self.assertEqual(notes.unreleased([], self.root), {first, second})

    def test_linked_relay_client_fixes_reach_ios_notes(self):
        first = self.commit("feat(ios): show the list")
        fix = self.commit("fix(relay): send concurrent messages in order",
                          "crates/sheprd-relay/swift/Sources/SheprdRelay/Client.swift")
        feed = notes.history("ios", [self.release("1.0", first)], [fix], self.root)
        self.assertEqual(feed[0]["changes"], [{"kind": "Fixed", "text": "Send concurrent messages in order"}])

if __name__ == "__main__":
    unittest.main()
