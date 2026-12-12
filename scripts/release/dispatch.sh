#!/usr/bin/env bash
set -euo pipefail

fail() { printf '%s\n' "$*" >&2; exit 1; }

# The workflow derives the calendar version from today's UTC date and the tags
# already published; nothing here chooses a version for a new release. Only a
# promotion names one: the published beta to make stable.
usage='Usage: bash scripts/release/dispatch.sh [--beta | --promote VERSION]'
workflow=release.yml
channel=stable
case "$*" in
    '') ;;
    --beta) channel=beta ;;
    --promote\ *)
        [[ $# == 2 ]] || fail "$usage"
        workflow=promote.yml
        version=$2
        [[ $version =~ ^[1-9][0-9]{7}\.[1-9][0-9]*$ ]] || fail 'Version must be YYYYMMDD.COUNTER (no v prefix)'
        ;;
    *) fail "$usage" ;;
esac
for command in git gh jq openssl python3; do
    command -v "$command" >/dev/null || fail "Required command: $command"
done

root=$(git rev-parse --show-toplevel)
cd "$root"
[[ -z "$(git status --porcelain --untracked-files=all)" ]] || fail 'Release requires a clean working tree (including untracked files)'
[[ "$(git symbolic-ref --quiet --short HEAD)" == main ]] || fail 'Check out main before releasing'
case "$(git remote get-url origin)" in
    git@github.com:sheprd-labs/sheprd.git|https://github.com/sheprd-labs/sheprd.git|https://github.com/sheprd-labs/sheprd|ssh://git@github.com/sheprd-labs/sheprd.git) ;;
    *) fail 'origin must be sheprd-labs/sheprd on github.com' ;;
esac
export GH_HOST=github.com
repo=sheprd-labs/sheprd
[[ "$(gh api user --jq .login)" == penso ]] || fail 'Only penso may dispatch a release'
sha=$(git rev-parse HEAD)
[[ "$(gh api "repos/$repo/git/ref/heads/main" --jq .object.sha)" == "$sha" ]] || fail 'HEAD does not match origin main on GitHub; no fetch or checkout was performed'

# A release runs from its own branch, release/<sha>, created on GitHub at this
# commit: CI cancels runs per branch, so merges to main cannot cancel the CI
# the release waits for. The name is the commit, so a retry reuses the branch
# and verify-release derives the signing identity from --sha.
ref=main
if [[ $workflow == release.yml ]]; then
    ref=release/$sha
    # gh api --jq takes only a filter, so match the exact ref with jq itself.
    existing=$(gh api "repos/$repo/git/matching-refs/heads/$ref" \
        | jq -r --arg ref "refs/heads/$ref" '.[] | select(.ref == $ref) | .object.sha')
    if [[ -z "$existing" ]]; then
        gh api "repos/$repo/git/refs" -f "ref=refs/heads/$ref" -f "sha=$sha" --silent
        printf 'Created branch %s\n' "$ref"
    elif [[ "$existing" != "$sha" ]]; then
        fail "Branch $ref exists at $existing, not $sha; inspect it before releasing"
    fi
    # Every suite runs on a manual run, whatever the commit changed.
    gh workflow run ci.yml --repo "$repo" --ref "$ref"
    printf 'Dispatched CI on %s\n' "$ref"
fi

# No CI wait here: the release builds while CI runs, and its ci-gate job
# holds signing and publishing until CI has passed on this commit.

# A nonce avoids confusing this dispatch with another run for the same SHA.
request_id=$(openssl rand -hex 16)
if [[ $workflow == promote.yml ]]; then
    title="Promote v$version [$request_id]"
    gh workflow run promote.yml --repo "$repo" --ref main \
        -f "version=$version" -f "request_id=$request_id"
else
    title="Release $channel @ $sha [$request_id]"
    gh workflow run release.yml --repo "$repo" --ref "$ref" \
        -f "expected_sha=$sha" -f "request_id=$request_id" -f "channel=$channel"
fi
printf 'Dispatched %s\n' "$title"

run_id=''
for ((attempt = 0; attempt < 60; attempt++)); do
    runs=$(gh run list --repo "$repo" --workflow "$workflow" --branch "$ref" \
        --event workflow_dispatch --limit 100 \
        --json databaseId,displayTitle)
    # Match the input SHA in the title, not headSha: a main-HEAD race must still
    # find our run so we can report its validation failure rather than time out.
    matches=$(jq --arg title "$title" \
        '[.[] | select(.displayTitle == $title)]' <<< "$runs")
    count=$(jq length <<< "$matches")
    [[ "$count" -le 1 ]] || fail "Ambiguous dispatch; inspect Actions for request $request_id"
    if [[ "$count" == 1 ]]; then
        run_id=$(jq -r '.[0].databaseId' <<< "$matches")
        break
    fi
    sleep 2
done
[[ -n "$run_id" ]] || fail "Run not visible after 120s; inspect Actions for request $request_id before retrying"
printf 'Watching https://github.com/%s/actions/runs/%s\n' "$repo" "$run_id"
gh run watch "$run_id" --repo "$repo" --exit-status
conclusion=$(gh run view "$run_id" --repo "$repo" --json conclusion --jq .conclusion)
[[ "$conclusion" == success ]] || fail "Release run concluded: $conclusion"
if [[ $channel == beta ]]; then
    # The version ends in the run number, so this finds the release this run
    # published: the newest one may be a merge's beta, and the same commit may
    # carry the tag of another run that failed before publishing.
    number=$(gh run view "$run_id" --repo "$repo" --json number --jq .number)
    published=$(gh api --paginate "repos/$repo/git/matching-refs/tags/v" \
        | jq -r --arg sha "$sha" --arg run ".$number" '.[]
            | select(.object.sha == $sha and (.ref | endswith($run)))
            | .ref | ltrimstr("refs/tags/")' \
        | sort -V | tail -n 1) || published=''
    published=${published:-unknown}
    printf 'Beta %s completed successfully. Promote it with: just release-promote %s\n' \
        "$published" "${published#v}"
else
    published=$(gh api "repos/$repo/releases/latest" --jq .tag_name 2>/dev/null || printf 'unknown')
    printf 'Release %s completed successfully.\n' "$published"
fi
