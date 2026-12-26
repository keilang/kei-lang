#!/bin/sh
# Roadmap V15: a known wrong implementation of a std function must fail to
# verify against the function's real contract. Each FILE is named
# PKG.FN.WHAT.wrong and holds comment lines and then the wrong body, from
# `{` to `}`; this script copies std/PKG, puts the body in place of FN's and
# runs `kei verify`, which must not prove FN.
#
#   sh tests/wrong/check.sh KEI FILE...
set -u
kei=$1
shift
status=0
for w in "$@"; do
    base=$(basename "$w" .wrong)
    pkg=${base%%.*}
    rest=${base#*.}
    fn=${rest%%.*}
    d=$(mktemp -d)
    # under std/, where a package may use what only std can
    mkdir "$d/std"
    cp -r "std/$pkg" "$d/std/"
    awk -v fn="$fn" -v body="$w" '
        function put(   l) {
            while ((getline l < body) > 0) {
                if (l !~ /^\/\//) print l
            }
            close(body)
        }
        state == 0 && ($0 ~ "^(pub )?fn " fn "[(<]") {
            state = 1
        }
        state == 1 && $0 == "{" {
            put(); state = 2; next
        }
        state == 1 && /\{$/ {
            sub(/ *\{$/, ""); print; put(); state = 2; next
        }
        state == 2 {
            if ($0 == "}") state = 3
            next
        }
        { print }
        END { if (state != 3) exit 1 }
    ' "std/$pkg/$pkg.kei" > "$d/std/$pkg/$pkg.kei.new" || {
        echo "$w: no function \`$fn\` in std/$pkg"
        status=1
        continue
    }
    mv "$d/std/$pkg/$pkg.kei.new" "$d/std/$pkg/$pkg.kei"
    out=$("$kei" verify "$d/std/$pkg" --no-replay --no-suggest 2>&1)
    if printf '%s\n' "$out" | grep -q "^  proved   function \`$fn\`"; then
        echo "$w: PROVED, but it is wrong: the contract of \`$fn\` does not rule it out"
        status=1
    elif printf '%s\n' "$out" | grep -q "^  [A-Z]*  *function \`$fn\`"; then
        echo "$w: not proved, as it should be"
    else
        echo "$w: \`kei verify\` did not get to \`$fn\`:"
        printf '%s\n' "$out" | head -5
        status=1
    fi
    rm -rf "$d"
done
exit $status
