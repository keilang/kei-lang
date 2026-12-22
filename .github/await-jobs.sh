#!/bin/sh
# Waits until other jobs of this workflow run have ended, and fails unless
# every one of them succeeded.
#
#     sh .github/await-jobs.sh NAME...
#
# A job that has `needs:` starts when the others have ended, and only then
# waits for a machine, fetches the sources and installs its tools. A job that
# does all of that first and waits here ends sooner (ADR 0115). It looks every
# five seconds, for an hour at most (KEI_JOBS_WAIT, in seconds).
set -eu

[ $# -gt 0 ] || { echo "usage: await-jobs.sh NAME..." >&2; exit 2; }

limit=${KEI_JOBS_WAIT:-3600}
# When only the failed jobs run again, the new attempt lists the others too.
jobs="repos/$GITHUB_REPOSITORY/actions/runs/$GITHUB_RUN_ID/attempts/$GITHUB_RUN_ATTEMPT/jobs?per_page=100"
waited=0
while :; do
    ended=$(gh api "$jobs" --jq '.jobs[] | select(.status == "completed") | "\(.name): \(.conclusion)"') || ended=
    left=
    for name in "$@"; do
        how=$(echo "$ended" | awk -v name="$name: " 'index($0, name) == 1 { print substr($0, length(name) + 1) }')
        case $how in
            success) ;;
            "") left="$left${left:+, }$name" ;;
            *) echo "$name: $how" >&2; exit 1 ;;
        esac
    done
    [ -n "$left" ] || exit 0
    if [ "$waited" -ge "$limit" ]; then
        echo "after $limit seconds, these have not ended: $left" >&2
        exit 1
    fi
    sleep 5
    waited=$((waited + 5))
done
