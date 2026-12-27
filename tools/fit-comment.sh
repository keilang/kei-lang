#!/bin/sh
# The Markdown of `kei review` in the size of a GitHub comment, which is
# 65536 characters. A review that is longer is refused as a whole, and
# nobody could see its items.
#
#     sh tools/fit-comment.sh REVIEW.md URL
#
# What fits is printed as it is. Of a longer one the table of machine-checked
# changes goes first, then the details under the items, and at last the end;
# a note says so and names URL, where the whole review is. The markers that
# approval-status.sh reads are at the top and stay. Sizes are in bytes, which
# are never fewer than the characters. KEI_COMMENT_MAX changes the limit.
set -eu
export LC_ALL=C

file=$1
url=$2
max=${KEI_COMMENT_MAX:-65000}
note=400

fits() {
    [ "$(wc -c < "$1")" -le $((max - note)) ]
}

if fits "$file"; then
    cat "$file"
    exit 0
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
sed '/^### Machine-checked: /,$d' "$file" > "$tmp/items"
left="the machine-checked changes"
if ! fits "$tmp/items"; then
    sed '/^   /d' "$tmp/items" > "$tmp/short"
    mv "$tmp/short" "$tmp/items"
    left="the machine-checked changes and the details of the items"
fi
if ! fits "$tmp/items"; then
    awk -v max=$((max - note)) '{ n += length($0) + 1; if (n > max) exit; print }' "$tmp/items" > "$tmp/short"
    mv "$tmp/short" "$tmp/items"
    left="the end of the list, the machine-checked changes and the details of the items"
fi
cat "$tmp/items"
printf '\n**This review is too long for a comment.** Left out: %s. The whole review is in [the summary of the run](%s).\n' "$left" "$url"
