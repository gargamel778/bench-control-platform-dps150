# App icon

`app-icon.svg` is the app's icon: an oscilloscope screen with a green trace on its grid, and three
knobs, on a graphite tile, on the 1024-pixel grid of a macOS app icon (the tile 824 pixels square,
at 100 pixels from each edge). `app-icon.png` is the same at 512 pixels; the app embeds it as the
window's icon and, on macOS, the Dock's (`APP_ICON` in `src/main.rs`).

After a change to the SVG, `scripts/app-icon.sh` renders the PNG again; `scripts/app-icon.sh --icns`
also makes `target/app-icon/AppIcon.icns` for a macOS `.app` bundle. It needs `rsvg-convert`
(librsvg).

The icon is the project's own work, under the project's license (`MIT OR Apache-2.0`).
