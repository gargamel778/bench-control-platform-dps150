#!/bin/sh
# Makes the four screenshots in docs/images/ from demo mode and checks their
# pixel size.
#
#   scripts/screenshots.sh              build, capture the four images, check
#                                       them, then copy them into docs/images/
#   scripts/screenshots.sh --verify DIR check that DIR has the four images in
#                                       their sizes; no build, no capture
#
# It writes only its four PNGs into docs/images/; other files there stay.
#
# The captures need a display with scale 1 and at least 1440 x 900 points as
# the active one: the window opens there, and its PNG has one pixel per point.
set -eu

# The app reads six BCP_ variables. The loop below sets BCP_DEMO, BCP_TAB,
# BCP_WINDOW and BCP_CAPTURE for every capture but BCP_STATE only for rows
# with states, so a BCP_STATE the caller exported would reach the others;
# the images show the starter devices, so BCP_DEVICES is never set.
unset BCP_STATE BCP_DEVICES

cd "$(dirname "$0")/.."

# name tab window demo states ("-": no BCP_STATE)
IMAGES='scope rigol-dho924s 1440x900 1 -
supply fnirsi-ips3608 1440x900 1 -
meter fnirsi-fnb58 1440x900 1 -
mixed hanmatek-hm310t 1440x900 mixed -'

# png_size FILE: prints <width>x<height> from the PNG header; fails if FILE is
# not a PNG. Reads the header with od, so it works on macOS and Linux alike.
png_size() {
    file=$1
    # The 8-byte signature, the length of the first chunk, its type "IHDR".
    set -- $(od -An -tu1 -N16 "$file")
    [ "$#" -eq 16 ] || return 1
    [ "$1 $2 $3 $4 $5 $6 $7 $8" = "137 80 78 71 13 10 26 10" ] || return 1
    [ "${13} ${14} ${15} ${16}" = "73 72 68 82" ] || return 1
    # Width and height: two 4-byte big-endian numbers at offset 16.
    set -- $(od -An -tu1 -j16 -N8 "$file")
    [ "$#" -eq 8 ] || return 1
    echo "$(($1 * 16777216 + $2 * 65536 + $3 * 256 + $4))x$(($5 * 16777216 + $6 * 65536 + $7 * 256 + $8))"
}

fail() {
    echo "$*" >&2
    exit 1
}

if [ "$#" -gt 0 ]; then
    [ "$1" = --verify ] && [ "$#" -eq 2 ] || fail "Usage: scripts/screenshots.sh [--verify DIR]"
    dir=$2
    while read -r name tab window demo states; do
        [ -f "$dir/$name.png" ] || fail "$dir/$name.png does not exist."
        size=$(png_size "$dir/$name.png") || fail "$dir/$name.png is not a PNG file."
        [ "$size" = "$window" ] || fail "$dir/$name.png is $size pixels, expected $window."
    done <<EOF
$IMAGES
EOF
    exit 0
fi

cargo build --locked
app=${CARGO_TARGET_DIR:-target}/debug/bench-control-platform

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
trap 'exit 1' HUP INT TERM

echo "Keep the mouse pointer away from the windows that open (about 2 s each)."
while read -r name tab window demo states; do
    set --
    [ "$states" = - ] || set -- BCP_STATE="$states"
    env BCP_DEMO="$demo" BCP_TAB="$tab" BCP_WINDOW="$window" BCP_CAPTURE="$tmp/$name.png" "$@" \
        "$app" </dev/null || fail "The app stopped with an error while making $name.png."
    [ -f "$tmp/$name.png" ] || fail "The app wrote no $name.png."
    size=$(png_size "$tmp/$name.png") || fail "$name.png is not a PNG file."
    [ "$size" = "$window" ] || fail "$name.png is $size pixels, expected $window. The window opened on a display with another scale, or the display is too small. Make a display with scale 1 and at least ${window%x*} x ${window#*x} points the active one and run the script again."
done <<EOF
$IMAGES
EOF

mkdir -p docs/images
while read -r name tab window demo states; do
    cp "$tmp/$name.png" "docs/images/$name.png"
    echo "docs/images/$name.png $(png_size "docs/images/$name.png")"
done <<EOF
$IMAGES
EOF
