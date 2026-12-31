import unittest
from unittest.mock import patch

from verified_pr import verified_run


class VerifiedPrTests(unittest.TestCase):
    def setUp(self):
        self.pull = {
            "merged_at": "2026-12-08",
            "merge_commit_sha": "pushed",
            "base": {"ref": "main"},
            "head": {"sha": "topic"},
        }
        self.workflow = {
            "path": "owner/repo/.github/workflows/lightweight.yaml@refs/pull/1/merge",
            "sha": "tested",
        }
        self.run = {
            "conclusion": "success",
            "referenced_workflows": [self.workflow],
            "html_url": "run-url",
        }
        self.commit = {
            "parents": [{"sha": "before"}, {"sha": "topic"}],
            "tree": {"sha": "tree"},
        }

    def lookup(self):
        def api(path):
            return {
                "repos/owner/repo/commits/pushed/pulls": [self.pull],
                "repos/owner/repo/actions/workflows/ci.yaml/runs?event=pull_request&head_sha=topic&per_page=1": {
                    "workflow_runs": [self.run]
                },
                "repos/owner/repo/git/commits/tested": self.commit,
            }[path]

        with patch("verified_pr.api", api):
            return verified_run("owner/repo", "pushed", "before", "tree")

    def test_exact_merge_tree(self):
        self.assertEqual(self.lookup(), "run-url")

    def test_direct_push(self):
        with patch("verified_pr.api", return_value=[]):
            self.assertIsNone(verified_run("owner/repo", "direct", "before", "tree"))

    def test_different_merge(self):
        self.pull["merge_commit_sha"] = "earlier"
        self.assertIsNone(self.lookup())

    def test_prior_base_or_changed_tree(self):
        self.commit["parents"][0]["sha"] = "old-base"
        self.assertIsNone(self.lookup())
        self.commit["parents"][0]["sha"] = "before"
        self.commit["tree"]["sha"] = "other-tree"
        self.assertIsNone(self.lookup())

    def test_incomplete_or_unsuccessful(self):
        for conclusion in (None, "cancelled", "failure", "skipped"):
            with self.subTest(conclusion=conclusion):
                self.run["conclusion"] = conclusion
                self.assertIsNone(self.lookup())

    def test_missing_workflow_evidence(self):
        self.run["referenced_workflows"] = []
        self.assertIsNone(self.lookup())


if __name__ == "__main__":
    unittest.main()
