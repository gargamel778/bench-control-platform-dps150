#!/bin/sh
# Renders the app icon from assets/icon/app-icon.svg.
#
#   scripts/app-icon.sh          the 512-pixel PNG the app embeds, assets/icon/app-icon.png
#   scripts/app-icon.sh --icns   that, and target/app-icon/AppIcon.icns for a macOS .app bundle
#
# It needs rsvg-convert (librsvg); --icns also needs iconutil, which macOS has.
set -eu
cd "$(dirname "$0")/.."
svg=assets/icon/app-icon.svg
rsvg-convert -w 512 -h 512 "$svg" -o assets/icon/app-icon.png
echo "assets/icon/app-icon.png"
if [ "${1:-}" = "--icns" ]; then
    set_dir=target/app-icon/AppIcon.iconset
    rm -rf "$set_dir"
    mkdir -p "$set_dir"
    for size in 16 32 128 256 512; do
        rsvg-convert -w "$size" -h "$size" "$svg" -o "$set_dir/icon_${size}x${size}.png"
        double=$((size * 2))
        rsvg-convert -w "$double" -h "$double" "$svg" -o "$set_dir/icon_${size}x${size}@2x.png"
    done
    iconutil -c icns "$set_dir" -o target/app-icon/AppIcon.icns
    echo "target/app-icon/AppIcon.icns"
fi
