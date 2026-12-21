#!/bin/sh
# Renders the app's icon, assets/icon.svg, into target/app-icon/AppIcon.icns for a macOS .app
# bundle. The app itself embeds assets/icon.png, the same at 512 pixels.
#
#   scripts/app-icon.sh   writes target/app-icon/AppIcon.icns
#
# It needs rsvg-convert (librsvg) and iconutil, which macOS has.
set -eu
cd "$(dirname "$0")/.."
svg=assets/icon.svg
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
