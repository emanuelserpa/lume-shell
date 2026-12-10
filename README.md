# Lume Shell

Lume is a Wayland desktop shell built with Quickshell. A bar, an app launcher,
notifications, and the controls you reach for throughout the day.

It's developed and used daily on Arch Linux with Hyprland. The layout is compact,
with most details a click away, and you can change the colors and bar style
from the shell itself.

![Lume with Spotlight open](assets/screenshots/lume-shell-spotlight.png)

## Around the desktop

- **Spotlight** opens apps, searches files and windows, does calculations, and
  finds emoji. Clipboard history keeps text and images available to copy again.
- **The bar** shows workspaces, media, weather, the clock, and system status.
  Choose separate islands, a continuous bar, or a transparent style, and arrange
  or hide modules to suit your setup.
- **Audio and devices** have their own popups: switch outputs, adjust volume
  per app, connect to Wi-Fi, or manage Bluetooth devices.
- **Notifications** stay in a persistent history. Quick Settings includes Do Not
  Disturb, brightness, night light, and power controls.
- **Theme Studio** offers preset palettes and wallpaper colors through Chameleon,
  with light, dark, and OLED variants.

There are also a weather forecast and calendar, update controls, screen recording,
and a native lockscreen. The [feature guides](docs/README.md) go into more detail.

## Install on Arch Linux

The [Arch package guide](packaging/arch/README.md) covers building and installing
Lume. To build a package from this repository:

```sh
git clone https://github.com/emanuelserpa/lume-shell.git
cd lume-shell
cd packaging/arch
makepkg --syncdeps --cleanbuild
```

This builds the package without installing it. Install the resulting
`.pkg.tar.zst` file with `sudo pacman -U <package-file>`.
You'll need the Arch build tools and Quickshell available before building;
the [package recipe](packaging/arch/PKGBUILD) lists required and optional dependencies.

Once installed, run `lume-shell` from your Wayland session. The package also
includes `lume-shell.service` for session startup. Follow the
[Hyprland setup guide](docs/setup/hyprland-install.md) for services and integration.
Keyboard shortcuts and monitor rules remain in your compositor configuration.

### Other compositors

Hyprland is the main development environment. There are also setup guides for
[labwc](docs/setup/labwc-install.md) and
[other Wayland compositors](docs/setup/wayland-install.md). Feature availability
depends on the protocols and integrations the compositor provides; see the
[compatibility notes](docs/setup/compositor-integration.md) before setting up.

## lumeshell-session

Behind the QML interface, [`lumeshell-session`](system/lumeshell-session/) is
Lume's native Rust backend. It handles work that runs in the background or gets
called often by the shell:

- Session and power events: laptop lid behavior, idle suspension, D-Bus sleep
  inhibitors, and ScreenSaver integration.
- Hardware status: CPU and memory usage, temperatures, fans, battery health,
  and brightness, plus network and Bluetooth status over D-Bus.
- Clipboard capture through `wl-paste`, text and image history in SQLite,
  thumbnails, and restoring items with `wl-copy`.
- Spotlight data: file and window searches, emoji ranking, and app usage counts.
- Notification history in SQLite, including saved images and retention limits.

These tasks share one binary, with separate commands for the session daemon,
clipboard daemon, notification store, and individual queries. The QML services
start the workers they need and exchange JSON with them. This replaces several
Python workers and frequently launched scripts; other integrations still use
Python and shell scripts.

The Arch package builds and installs the binary automatically. When running from
source, [`scripts/session-daemon.sh`](scripts/session-daemon.sh) finds the local
build. You don't need to start the workers by hand.

## Working on Lume

With the runtime dependencies installed, build the helper and run from the
repository root:

```sh
cargo build --release --locked --manifest-path system/lumeshell-session/Cargo.toml
quickshell --path .
```

Stop any existing Lume instance first. If you use the packaged service, run
`systemctl --user stop lume-shell.service` before starting the development copy.

Run the offline checks before sending a change:

```sh
./scripts/validate.sh --offline
```

For a first contribution, start with the [code map](docs/current-state.md) and
[architecture](docs/architecture.md). The
[validation guide](docs/deploy-and-validation.md) explains the checks.
Bug reports are welcome—include your compositor, Lume version, and steps to
reproduce the problem. A screenshot helps with layout issues.

Version history is in the [changelog](CHANGELOG.md).

## License

[MIT](LICENSE). Third-party assets and dependencies keep their own licenses.
