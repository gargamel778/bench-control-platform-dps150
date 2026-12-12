#!/bin/sh
# Builds a macOS app bundle of the release build, with the app icon, signed for this Mac only
# (ad hoc), and installs it if asked.
#
#   scripts/macos-app.sh             build target/macos/benchControlPlatform.app
#   scripts/macos-app.sh --install   that, then put it in /Applications (replacing an older one)
#
# It needs macOS, cargo, rsvg-convert (librsvg) and iconutil, which macOS has. The app reads
# and saves the same settings.toml as `cargo run`; which devices get a tab comes from its
# active_devices (docs/manual/README.md, Active devices).
set -eu
cd "$(dirname "$0")/.."
if [ "$(uname)" != Darwin ]; then
    echo "scripts/macos-app.sh: macOS only" >&2
    exit 1
fi
cargo build --release --locked
scripts/app-icon.sh --icns >/dev/null
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
app=target/macos/benchControlPlatform.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/bench-control-platform "$app/Contents/MacOS/"
cp target/app-icon/AppIcon.icns "$app/Contents/Resources/"
cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>benchControlPlatform</string>
  <key>CFBundleDisplayName</key><string>benchControlPlatform</string>
  <key>CFBundleIdentifier</key><string>local.bench-control-platform</string>
  <key>CFBundleExecutable</key><string>bench-control-platform</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF
codesign --sign - --force --deep "$app"
echo "$app"
if [ "${1:-}" = "--install" ]; then
    rm -rf /Applications/benchControlPlatform.app
    ditto "$app" /Applications/benchControlPlatform.app
    echo "/Applications/benchControlPlatform.app"
fi
