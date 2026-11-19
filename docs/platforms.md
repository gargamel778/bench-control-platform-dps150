# Platforms

Every statement here is marked. Tried: it was run (for Linux and for the
four checks, on the date and at the version named). Not tried: it was read
in the code or in a crate's source or documentation and has not been run.

## macOS

- The platform the app is used with the instruments and tested on. Tried.
- Settings: `~/Library/Application Support/benchControlPlatform/settings.toml`
  (`dirs::config_dir()` plus the folder name, `src/core/settings.rs`). Tried
  with the folder of the old name, `homeControlPlatform`, and on 2026-11-14
  with the copy of that file into the new folder: a start outside demo mode
  made the copy, the new file held every value of the old one, and the old
  file was left unchanged.
- Serial ports: macOS lists every USB serial device twice, as `/dev/cu.*`
  and `/dev/tty.*`. The IPS3608 auto-detection by USB ID (`2E3C:5740`, in
  `INFO` of `src/devices/fnirsi/supply.rs`) prefers the `/dev/cu.*` port
  (`scan` in `src/kinds/supply/worker.rs`). Tried.
- FNB58: hidapi opens HID devices exclusively on macOS, its default there,
  and the code keeps it. While the app holds the meter, no other program can
  open it: close the app before the FNB58 hardware tests, which need the
  meter, and run them one at a time, as
  [the manual](manual/README.md#hardware-tests) shows. Tried.

## Linux

Build packages, tried on Debian (Ubuntu has the same names, not tried):

```bash
sudo apt-get install pkg-config libudev-dev
```

`serialport` (through `libudev-sys`) and `hidapi` (feature
`linux-static-hidraw`) link libudev and find it with pkg-config. `hidapi`
also compiles C code, so a C compiler is needed too (`build-essential`); the
image has one, so a build without it was not tried. The binary links no
library besides `libudev.so.1` and the C runtime (tried, `readelf -d`): X11
and Wayland are loaded when the app runs (`x11-dl`, `wayland-sys` with
`dlopen`), and `rfd` uses the XDG desktop portal (its default features)
instead of GTK. The image already has `libx11-dev`, so a build without the
X11 development files was not tried.

Result, tried by hand on 2026-11-14 at version 0.6.0 (commit `669de92`), in the
Docker image `rust:1.94.1` (Debian 13.4, aarch64, target
`aarch64-unknown-linux-gnu`): `cargo fmt --check` passed, `cargo build
--locked` built, `cargo clippy --locked --all-targets -- -D warnings` passed
without a warning, and `cargo test --locked` gave 394 passed, 0 failed, 3
ignored (the hardware tests). The image has neither `rustfmt` nor `clippy`;
`rustup component add rustfmt clippy` adds them. x86_64 was not tried by
hand. An
earlier run the same day, at commit `3c77fb9`, before the Classic
interface and its tests were removed, gave 401 passed, as `CHANGELOG.md`
says under 0.6.0. The run, from the repository root:

```bash
docker run --rm -v "$PWD":/src:ro -e CARGO_TARGET_DIR=/tmp/target -w /src rust:1.94.1 bash -c '
  set -eux
  apt-get update
  apt-get install -y --no-install-recommends pkg-config libudev-dev
  rustup component add rustfmt clippy
  cargo fmt --check
  cargo build --locked
  cargo clippy --locked --all-targets -- -D warnings
  cargo test --locked'
```

Since then the pipeline (`.gitlab-ci.yml`) runs the four checks of
[testing.md](contributing/testing.md#the-four-checks) at every push, in the
same Debian image with `pkg-config` and `libudev-dev`; its result is that
of the pipeline of each commit, not recorded here.

Running the app on Linux was not tried: it was started neither on a desktop
nor under an X server, and no instrument was connected. What follows is
read in the code and the crates, not tried.

- Desktop: the app draws with wgpu (`src/main.rs`), and eframe is built with
  its `x11` and `wayland` features. It needs a desktop with X11 or Wayland
  and a GPU driver that wgpu can use. Not tried.
- Save dialogs go through the XDG desktop portal (rfd loads `libdbus-1` at
  run time). When `libdbus-1`, the session bus or the portal is missing, or
  the portal call fails, rfd falls back to `zenity`. Without the portal and
  without `zenity`, the dialog does not open and nothing is saved. Not
  tried.
- Settings: `$XDG_CONFIG_HOME/benchControlPlatform/settings.toml`, by
  default `~/.config/benchControlPlatform/settings.toml` (`dirs` 6.0.0).
  Not tried. The tests in the container used a folder of their own under the
  temporary directory, as on macOS.
- Serial ports: `/dev/ttyUSB*` (USB serial adapters) and `/dev/ttyACM*` (USB
  CDC devices). On Debian and Ubuntu they belong to the group `dialout`, so
  the user needs to be in it (`sudo usermod -aG dialout "$USER"`, then log in
  again). Not tried.
- IPS3608 auto-detection: there is no `/dev/cu.*` on Linux, so it takes the
  first port with the USB ID `2E3C:5740`; `serialport` reads the USB IDs
  through libudev. Not tried.
- FNB58: hidapi opens the meter through `/dev/hidraw*`. These nodes usually
  belong to root, so a normal user needs a udev rule for `2E3C:5558`. Not
  tried:

  ```text
  # /etc/udev/rules.d/70-fnirsi-fnb58.rules
  SUBSYSTEM=="hidraw", ATTRS{idVendor}=="2e3c", ATTRS{idProduct}=="5558", MODE="0660", TAG+="uaccess"
  ```

  Then `sudo udevadm control --reload-rules && sudo udevadm trigger`, and
  plug the meter in again. Whether a second program can open the meter while
  the app holds it was not tried either.

## Windows

Not supported and not tried: no build, no test, no run.

## How to check a platform

Run the four checks of [testing.md](contributing/testing.md#the-four-checks)
on the platform; each must pass. `cargo test` skips the hardware tests,
which need the instrument (see the
[manual](manual/README.md#hardware-tests)). On macOS all four passed on
2026-11-16 at version 0.9.0 (`cargo test --locked`: 648 passed, 0
failed, 3 ignored). In the Linux container the first three passed by hand
on 2026-11-14 at version 0.6.0 (commit `669de92`, 394 tests); `cargo deny`
was not run there. The pipeline runs all four on Linux at every push.
