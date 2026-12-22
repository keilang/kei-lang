#!/bin/sh
# Z3 and zig for the jobs of CI, with the C libraries zig builds for kei,
# and kei itself.
#
#     sh .github/actions/tools/tools.sh get
#         puts z3 and zig on the PATH of the job's next steps
#     sh .github/actions/tools/tools.sh kei DIR
#         puts the kei of the checkout DIR in DIR/target/kei: the one that a
#         push to main built from the same sources, or else a new one
#     sh .github/actions/tools/tools.sh make KEI DIR
#         writes DIR/kei-tools.tar.zst, the image that `get` fetches, unless
#         the image in use has all that this job needed
#
# Zig builds its C library when a target, a CPU and a set of flags need it
# for the first time. That takes the four cores of a runner half a minute,
# and it used to happen in every job. The library stays in zig's cache, but
# an entry of the cache counts only while the files of zig itself keep their
# inode numbers and times, so another machine cannot use the cache alone.
# The image holds zig in a file system of its own, which keeps both, and the
# cache beside it.
#
# CI makes the image on the main branch and leaves it as an artifact. Only an
# artifact of a run on that branch of this repository counts, whatever the
# others are called: a pull request must not bring the tools that check it
# (as in tools/base-certs.sh). Its name has the hash of this file, so a
# change here makes a new one. Without an image, `get` installs both tools
# from PyPI and zig builds the libraries as the job needs them.
#
# The kei of a push to main is left in the same way. The same sources give
# the same kei, byte for byte (the jobs `seed` and `assurance` see to that),
# and its name has the hash of all that it is made of. So neither a pull
# request that leaves those alone nor the base that another one is compared
# with has to wait for a C compiler.
set -eu

z3=5.5.0.0
zig=0.17.1
home=/opt/kei-tools
name=kei-tools-$(uname -m)-$(cksum "$0" | cut -d ' ' -f 1)

# How many libraries zig's cache holds (musl, MinGW and zig's own)
libraries() {
    find "$1/o" -name '*.a' -o -name '*.lib' | wc -l
}

# Unpacks the image $1 into $home and mounts zig
unpack() {
    sudo mkdir -p "$home" && sudo chown "$(id -u)" "$home" &&
        tar -x -S --zstd -f "$1" -C "$home" &&
        mkdir -p "$home/zig" &&
        sudo mount -o loop,ro "$home/zig.img" "$home/zig" &&
        "$home/zig/zig" version > /dev/null &&
        "$home/bin/z3" --version > /dev/null
}

# Downloads the newest artifact $1 that was made on main into the directory $2
fetch() {
    [ "$(uname -s)" = Linux ] || return 1
    id=$(gh api "repos/$GITHUB_REPOSITORY/actions/artifacts?name=$1&per_page=100" --jq \
        '[.artifacts[] | select((.expired | not) and .workflow_run.head_branch == "main"
            and .workflow_run.head_repository_id == .workflow_run.repository_id)][0].id // empty') || return 1
    [ -n "$id" ] || return 1
    gh api "repos/$GITHUB_REPOSITORY/actions/artifacts/$id/zip" > "$2/$1.zip" &&
        unzip -q "$2/$1.zip" -d "$2"
}

get() {
    tmp=$(mktemp -d)
    if fetch "$name" "$tmp" && unpack "$tmp/kei-tools.tar.zst"; then
        echo "z3 and zig: $name" >&2
        printf '%s\n' "$home/bin" "$home/zig" >> "$GITHUB_PATH"
        echo "ZIG_GLOBAL_CACHE_DIR=$home/cache" >> "$GITHUB_ENV"
        echo "image=true" >> "$GITHUB_OUTPUT"
    else
        echo "z3 and zig: from PyPI (no $name)" >&2
        python -m pip install "z3-solver==$z3" "ziglang==$zig"
        # the programs themselves: starting Python takes longer than they do
        python -c 'import sysconfig; print(sysconfig.get_path("scripts"))' >> "$GITHUB_PATH"
        python -c 'import pathlib, ziglang; print(pathlib.Path(ziglang.__file__).parent)' >> "$GITHUB_PATH"
        echo "image=false" >> "$GITHUB_OUTPUT"
    fi
    rm -rf "$tmp"
}

kei() {
    parts=$(git -C "$1" rev-parse HEAD:compiler HEAD:std HEAD:runtime HEAD:VERSION HEAD:tools/bootstrap.sh)
    # and this file, for the version of zig
    built=kei-$(uname -m)-$(echo "$parts" | cat - "$0" | sha256sum | cut -c 1-40)
    tmp=$(mktemp -d)
    if fetch "$built" "$tmp"; then
        echo "kei: $built" >&2
        mkdir -p "$1/target"
        install -m 755 "$tmp/kei" "$1/target/kei"
    else
        sh "$1/tools/bootstrap.sh" "$1/target/kei"
        echo "built=$built" >> "$GITHUB_OUTPUT"
    fi
    rm -rf "$tmp"
}

# Builds what the jobs build, with the kei $1 to compare with and $2 to
# write in: kei itself, a program, its tests, and the targets of the `fuzz` job
build_all() {
    sh tools/bootstrap.sh "$2/kei"
    cmp "$2/kei" "$1"
    printf 'fn half(x: Int) -> Int\n    requires x >= 0\n{\n    return x / 2\n}\n\nfn main() {\n}\n' > "$2/half.kei"
    "$2/kei" build "$2/half.kei" -o "$2/half"
    "$2/kei" test "$2/half.kei"
    "$2/kei" build "$2/half.kei" -o "$2/half-arm64" --target aarch64-linux-musl
    "$2/kei" build "$2/half.kei" -o "$2/half.exe" --target x86_64-windows-gnu
}

make() {
    kei=$1
    image=$2/kei-tools.tar.zst
    if [ -f "$home/libraries" ] && [ "$(libraries "$home/cache")" -le "$(cat "$home/libraries")" ]; then
        echo "the image has every library this job needed" >&2
        return 0
    fi
    work=$(mktemp -d)
    from=$(dirname "$(readlink -f "$(command -v zig)")")
    # a file system with a little room to spare
    size=$(($(du -sm "$from" | cut -f 1) * 9 / 8 + 16))
    truncate -s "${size}M" "$work/zig.img"
    mkfs.ext4 -q -O ^has_journal -m 0 -i 8192 "$work/zig.img"
    mkdir "$work/mnt" "$work/bin" "$work/cache" "$work/out"
    sudo mount -o loop "$work/zig.img" "$work/mnt"
    sudo cp -a "$from/." "$work/mnt/"
    sudo umount "$work/mnt"
    cp "$(command -v z3)" "$work/bin/z3"
    ! mountpoint -q "$home/zig" || sudo umount "$home/zig"
    sudo rm -rf "$home"

    # where every job has it: zig keeps the paths of its files as well
    sudo mkdir -p "$home/zig"
    sudo mount -o loop,ro "$work/zig.img" "$home/zig"
    PATH="$work/bin:$home/zig:$PATH" ZIG_GLOBAL_CACHE_DIR="$work/cache" build_all "$kei" "$work/out"
    sudo umount "$home/zig"
    built=$(libraries "$work/cache")
    echo "$built" > "$work/libraries"
    ZSTD_CLEVEL=12 ZSTD_NBTHREADS=0 tar -c -S --zstd -f "$image" -C "$work" zig.img bin cache libraries
    ls -l "$image"

    # as another job gets it: nothing is left to build
    unpack "$image"
    rm -rf "$work/out" && mkdir "$work/out"
    PATH="$home/bin:$home/zig:$PATH" ZIG_GLOBAL_CACHE_DIR="$home/cache" build_all "$kei" "$work/out"
    if [ "$(libraries "$home/cache")" != "$built" ]; then
        echo "zig built libraries again from the unpacked image" >&2
        exit 1
    fi
    rm -rf "$work"
    echo "name=$name" >> "$GITHUB_OUTPUT"
}

case "${1:-}" in
    get) get ;;
    kei) kei "$2" ;;
    make) make "$2" "$3" ;;
    *)
        echo "usage: tools.sh get | kei DIR | make KEI DIR" >&2
        exit 2
        ;;
esac
