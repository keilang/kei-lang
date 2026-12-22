#!/bin/sh
# The certificates of the base branch for `kei cert --diff`, taken from the
# assurance job that certified that commit when it was pushed to main,
# instead of certifying every package of the base again (half an hour).
#
#     sh tools/base-certs.sh REPO BRANCH SHA OUT
#
# Writes OUT (the base's all.json) and exits 0, or exits 1 when no such
# certificates can be had; the caller then certifies the base itself. Only
# an artifact of a `push` run of ci.yml on BRANCH of REPO counts: a pull
# request's run cannot stand in for the base, whatever its artifacts are
# called. A push made by a workflow starts no CI (bench.yml and
# spec-strength.yml commit their results to main), so the certificates of
# an earlier commit stand for the base when nothing that goes into them
# changed in between: the certified sources, the kei that certifies them,
# and how it is built and run. When the run for the commit is still going and
# has no artifact yet, it is waited for (up to KEI_BASE_WAIT seconds, 1500
# by default).
set -eu

repo=$1
branch=$2
sha=$(git rev-parse --verify "$3^{commit}")
out=$4
wait_max=${KEI_BASE_WAIT:-1500}
name=assurance-certs

# what the certificates are made of
inputs="std compiler runtime VERSION tools/assurance.py tools/assurance-scope.txt tools/bootstrap.sh .github/workflows/ci.yml"

# whether commits $1 and $2 have the same certificates
same_inputs() {
    # shellcheck disable=SC2086
    git diff --quiet "$1" "$2" -- $inputs
}

# The id of the push run of ci.yml for commit $1, and its status: "ID
# STATUS CONCLUSION" lines
runs_of() {
    gh api "repos/$repo/actions/workflows/ci.yml/runs?head_sha=$1&event=push&branch=$branch&per_page=20" \
        --jq ".workflow_runs[] | select(.event == \"push\" and .head_branch == \"$branch\" and .head_sha == \"$1\" and .head_repository.full_name == \"$repo\") | \"\(.id) \(.status) \(.conclusion)\""
}

# Downloads the certificates of run $1 for commit $2 into $out
fetch() {
    aid=$(gh api "repos/$repo/actions/runs/$1/artifacts?per_page=100" \
        --jq "[.artifacts[] | select(.name == \"$name\" and .expired == false)][0].id // empty")
    [ -n "$aid" ] || return 1
    tmp=$(mktemp -d)
    gh api "repos/$repo/actions/artifacts/$aid/zip" > "$tmp/a.zip" || return 1
    (cd "$tmp" && unzip -q a.zip) || return 1
    # the manifest says which commit and which kei made them
    [ -f "$tmp/manifest.txt" ] && grep -qx "commit $2" "$tmp/manifest.txt" || return 1
    [ -s "$tmp/all.json" ] || return 1
    cp "$tmp/all.json" "$out"
    echo "base certificates: run $1 for $2" >&2
    sed 's/^/  /' "$tmp/manifest.txt" >&2
    rm -rf "$tmp"
}

c=$sha
steps=0
while [ "$steps" -lt 10 ]; do
    same_inputs "$c" "$sha" || break
    waited=0
    while :; do
        found=$(runs_of "$c") || found=
        [ -n "$found" ] || break
        # The assurance job uploads the artifact once its checks pass, so
        # a run that is still going (the macOS tests take longest) may
        # already have it.
        for id in $(echo "$found" | awk '{ print $1 }'); do
            fetch "$id" "$c" && exit 0
        done
        # a run still going: wait for its artifact
        if echo "$found" | awk '$2 != "completed"' | grep -q . && [ "$waited" -lt "$wait_max" ]; then
            sleep 30
            waited=$((waited + 30))
            continue
        fi
        break
    done
    c=$(git rev-parse --verify --quiet "$c^1") || break
    steps=$((steps + 1))
done
echo "no certificates of $sha from a push to $branch: certifying the base" >&2
exit 1
