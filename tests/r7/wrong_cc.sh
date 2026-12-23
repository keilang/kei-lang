#!/bin/sh
# A C compiler that makes a mistake, only in programs without run-time checks:
# it adds 2 where the program adds 1.
for a; do
    shift
    case "$a" in
        *.c)
            if grep -q '^#define KEI_OWN 1' "$a"; then
                dir=$(mktemp -d)
                sed 's/(v_x + INT64_C(1))/(v_x + INT64_C(2))/' "$a" > "$dir/wrong.c"
                a=$dir/wrong.c
            fi
            ;;
    esac
    set -- "$@" "$a"
done
cc "$@"
status=$?
[ -z "${dir:-}" ] || rm -r "$dir"
exit $status
