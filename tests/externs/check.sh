# check.sh KEI DIR: does what the evidence for the externs of std says
# (roadmap V27). `kei cert` says that a program under tests/externs tested an
# extern with N operations and a seed: build that program with the contracts
# checked, look for the extern in its C, and run it so. DIR is for the
# programs and what they write.
set -e
kei=$1
dir=$2
cd "$(dirname "$0")"
# one line for each extern: its name, N, the seed, and the program
"$kei" cert evidence | tr -d '\n' | sed 's/"name": *"/\
extern /g' | sed -n 's|^extern std/[a-z]*\.\([a-z_]*\)", *"evidence": *"tested(\([0-9]*\), \([0-9]*\)) by tests/externs/\([a-z]*\) of kei".*|\1 \2 \3 \4|p' > "$dir/said"
if [ ! -s "$dir/said" ]; then
    echo "no evidence to check"
    exit 1
fi
for p in $(cut -d ' ' -f 4 "$dir/said" | sort -u); do
    "$kei" build --no-verify --emit-c "$p" -o "$dir/$p" > /dev/null
    for x in $(grep " $p\$" "$dir/said" | cut -d ' ' -f 1); do
        grep -q "_x2e_$x(" "$dir/$p.c" || echo "$p does not call $x"
    done
    set -- $(grep " $p\$" "$dir/said" | cut -d ' ' -f 2,3 | sort -u)
    if [ $# != 2 ]; then
        echo "$p: more than one number of operations or seed"
    fi
    mkdir -p "$dir/work"
    if [ "$p" = files ]; then
        "$dir/$p" "$dir/work" "$1" "$2"
    else
        "$dir/$p" "$1" "$2"
    fi
done
