#!/bin/sh
# Roadmap X13: set the `human-approval` commit status of a pull request.
#
#   sh tools/approval-status.sh OWNER/REPO PR SHA [REVIEW.md]
#
# The changes that need a person's approval are the kinds on the line
# `<!-- needs-approval: KIND ... -->` of the `kei review --markdown` output
# (REVIEW.md, or the pull request's `<!-- kei-review -->` comment). The
# status is success when there are none or when the pull request has the
# label `human-approved`, and failure otherwise. Only a person adds the
# label; approval.yml removes it on every push.
set -eu
repo=$1
pr=$2
sha=$3
if [ $# -ge 4 ]; then
    review=$(cat "$4")
else
    review=$(gh api "repos/$repo/issues/$pr/comments?per_page=100" \
        --jq '[.[] | select(.user.login == "github-actions[bot]" and (.body | startswith("<!-- kei-review -->")))][0].body // ""')
    # no review is not a review that found nothing
    if [ -z "$review" ]; then
        gh api "repos/$repo/statuses/$sha" -f state=failure -f context=human-approval \
            -f description="no kei review comment on this pull request" > /dev/null
        echo "human-approval: failure (no kei review comment)"
        exit 0
    fi
fi
kinds=$(printf '%s\n' "$review" | sed -n 's/^<!-- needs-approval: \(.*\) -->$/\1/p' | head -1)
# Roadmap X16: with a kei.review, the line <!-- review-level: L --> decides.
level=$(printf '%s\n' "$review" | sed -n 's/^<!-- review-level: \([a-z]*\) -->$/\1/p' | head -1)
labels=$(gh api "repos/$repo/issues/$pr/labels" --jq '.[].name')
if [ "$level" = trust ]; then
    state=success
    desc="trust mode: proved and nothing for a person to read; no person's review"
    gh api "repos/$repo/issues/$pr/labels" -f "labels[]=human-review-skipped" > /dev/null || true
elif [ -n "$level" ]; then
    gh api -X DELETE "repos/$repo/issues/$pr/labels/human-review-skipped" > /dev/null 2>&1 || true
    if printf '%s\n' "$labels" | grep -qx human-approved; then
        state=success
        desc="approved by a person ($level)"
    else
        state=failure
        if [ "$level" = strict ]; then
            desc="strict: a person reads the diff and adds the label human-approved"
        else
            desc="needs a person's approval (label human-approved)"
        fi
        [ -z "$kinds" ] || desc="$desc: $kinds"
    fi
elif [ -z "$kinds" ]; then
    state=success
    desc="nothing needs a person's approval"
elif printf '%s\n' "$labels" | grep -qx human-approved; then
    state=success
    desc="approved by a person: $kinds"
else
    state=failure
    desc="needs a person's approval (label human-approved): $kinds"
fi
desc=$(printf '%s' "$desc" | cut -c1-140)
gh api "repos/$repo/statuses/$sha" -f state="$state" -f context=human-approval \
    -f description="$desc" > /dev/null
echo "human-approval: $state ($desc)"
