#!/usr/bin/env bash
# Sync fork `main` with `upstream/main` and rebase the current feature branch cleanly.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

CURRENT_BRANCH="$(git symbolic-ref --short HEAD)"
FEATURE_BRANCH="${1:-$CURRENT_BRANCH}"

if ! git diff --quiet || ! git diff --cached --quiet; then
  echo "Working tree has uncommitted changes. Commit or stash them before syncing." >&2
  exit 1
fi

echo "==> Fetching upstream..."
git fetch upstream --prune

echo "==> Fast-forwarding local main to upstream/main..."
git checkout main
git merge --ff-only upstream/main

if [[ "$FEATURE_BRANCH" != "main" ]]; then
  echo "==> Rebasing $FEATURE_BRANCH onto upstream/main..."
  git checkout "$FEATURE_BRANCH"
  git rebase upstream/main
fi

echo "==> Done. Current HEAD:"
git log -3 --oneline
