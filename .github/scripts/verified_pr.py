"""Find successful lightweight PR checks for the exact diff pushed to main."""

import json
import os
import subprocess
from pathlib import Path


def api(path):
    return json.loads(subprocess.check_output(["gh", "api", path], text=True))


def verified_run(repo, sha, before, tree):
    pulls = api(f"repos/{repo}/commits/{sha}/pulls")
    for pr in pulls:
        if not (
            pr["merged_at"]
            and pr["merge_commit_sha"] == sha
            and pr["base"]["ref"] == "main"
        ):
            continue
        head = pr["head"]["sha"]
        runs = api(
            f"repos/{repo}/actions/workflows/ci.yaml/runs"
            f"?event=pull_request&head_sha={head}&per_page=1"
        )["workflow_runs"]
        if not runs or runs[0]["conclusion"] != "success":
            continue
        run = runs[0]
        for workflow in run.get("referenced_workflows") or []:
            if (
                workflow["path"].split("@")[0]
                != f"{repo}/.github/workflows/lightweight.yaml"
            ):
                continue
            # GitHub records the synthetic merge SHA used by the local reusable workflow.
            merge = api(f"repos/{repo}/git/commits/{workflow['sha']}")
            parents = [parent["sha"] for parent in merge["parents"]]
            if parents == [before, head] and merge["tree"]["sha"] == tree:
                return run["html_url"]
    return None


if __name__ == "__main__":
    tree = subprocess.check_output(
        ["git", "rev-parse", "HEAD^{tree}"], text=True
    ).strip()
    try:
        run = verified_run(
            os.environ["GITHUB_REPOSITORY"],
            os.environ["GITHUB_SHA"],
            os.environ["BEFORE"],
            tree,
        )
    except (subprocess.CalledProcessError, KeyError, ValueError) as error:
        print(f"Could not verify PR checks ({error}); running lightweight checks.")
        run = None
    if run:
        print(f"Reusing successful lightweight checks: {run}")
        with Path(os.environ["GITHUB_OUTPUT"]).open("a") as output:
            print(f"run={run}", file=output)
    else:
        print("No matching successful PR checks; running lightweight checks.")
