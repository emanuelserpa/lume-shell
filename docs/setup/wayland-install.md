# Generic Wayland integration

Lume needs the Wayland surfaces and protocols used by Quickshell. Workspace and
window controls depend on what the compositor exposes. Check the
[compatibility notes](compositor-integration.md) for capabilities and known limits;
protocol support does not imply that every session action is implemented.

## Install and start

Install the [Lume package](../../packaging/arch/README.md) and its dependencies.
It supplies `lume-shell`, `lume-shell.service`, and the native Rust backend at
`/usr/lib/lume-shell/lumeshell-session`. QML services start its session,
clipboard, and notification workers as needed. There is no separate session
backend service to enable manually.

Run `lume-shell` from a terminal inside your Wayland session to try it.
For automatic startup, use either your compositor's autostart mechanism or the
packaged user service. For the latter, your session must export its compositor
environment to systemd and manage `graphical-session.target`:

```sh
systemctl --user daemon-reload
systemctl --user enable --now lume-shell.service
```

Enabling the unit does not configure that session lifecycle. Follow the
[Hyprland](hyprland-install.md) or [labwc](labwc-install.md) guide, or your
compositor's own session documentation. Stop any foreground copy before starting
the service; do not also launch it through compositor autostart.

## Optional features

The [package recipe](../../packaging/arch/PKGBUILD) lists package dependencies.
Install and configure the services for the features you use:

| Feature | Tools or services |
| --- | --- |
| Audio | PipeWire and WirePlumber |
| Network controls | NetworkManager; `network-manager-applet` for the advanced editor |
| Bluetooth | BlueZ with its Bluetooth service |
| Clipboard | `wl-clipboard` (`wl-paste` and `wl-copy`) |
| Backlight and battery | `brightnessctl` and UPower; supported hardware required |
| Power profiles | `power-profiles-daemon` or a compatible provider such as `tuned-ppd` |
| File search | `fd` for broader Spotlight searches |
| Wallpaper | A running `awww` or `swww` daemon |
| Night light | `hyprsunset` on Hyprland, or `wlsunset` on compatible compositors |
| Screenshots | `grim` and `slurp`; other actions may use `swappy` or `grimblast` |
| Interface fonts | Noto Sans and Nerd Font symbols |
| Protocol diagnostics | `wayland-utils` (`wayland-info`) |

Desktop portals and a Polkit authentication agent belong to the surrounding
session. Choose implementations appropriate to your compositor. Installing a
package does not necessarily enable its service or session daemon.

## Idle, lock, and power

Lume uses Quickshell idle monitors and `lumeshell-session` for session events and
power handling. Idle management is enabled by default: dim after 270 seconds,
lock after 300, turn displays off after 305, and suspend on battery after 420.
The effective behavior also depends on inhibitors and compositor support.
Configure it in Spotlight's display/energy settings; preferences are stored in
`$XDG_CONFIG_HOME/lume-shell/idle-power.json` (normally `~/.config/lume-shell/idle-power.json`).

Use one idle manager. If you keep hypridle or swayidle, turn off Lume's idle
management rather than configuring both to lock, dim, or suspend. Lume's native
lock command is `lume-shell lock`; the package installs its PAM profiles.
An external locker is not an automatic fallback. See the
[lockscreen guide](../guides/lockscreen-prototype.md) for validation limits.

System power automations are separate from these idle timers. AC/battery policy,
charge-limit restoration, deep-sleep override, and CPU boost restoration are
opt-in through Spotlight (`:tela` or `:energia`). See
[power controls](../guides/power-controls.md) for supported hardware and behavior.

## Provider mode

The default `auto` mode uses Hyprland's native metadata in a Hyprland session
and shared Wayland protocols elsewhere. Mango keeps a small `mmsg` stream for
the focused output, which the workspace protocol does not report.

Set `LUME_COMPOSITOR_MODE` in the environment inherited by the Quickshell
process:

- `auto`: select the normal provider for the active session.
- `wayland`: select protocol providers for workspaces and windows; output
  focused state falls back to the first screen.
- `hyprland`: enable Hyprland integration when the active session is Hyprland.
  The shell reports a configuration error if another session is active.

For a one-off run of the installed package:

```sh
LUME_COMPOSITOR_MODE=wayland lume-shell
```

For the installed systemd service, run `systemctl --user edit
lume-shell.service` and add this drop-in, then restart that service:

```ini
[Service]
Environment=LUME_COMPOSITOR_MODE=wayland
```

This mode selects workspace and window providers; it does not change
compositor-specific logout, lock, theme, or screenshot commands.

## Diagnose

Run `/usr/share/lume-shell/scripts/doctor.sh --skip-validate` from the session
(or `scripts/doctor.sh --skip-validate` from a source checkout). When `wayland-info` is
installed, the report lists compositor-advertised protocols. Quickshell's
`WindowManager` does not currently expose whether an empty workspace list means
“protocol absent” or “no workspace object received”; the report therefore
labels empty runtime lists as unreported instead of declaring the protocol
unsupported.

The original dwl build may expose window listing without the control protocol
used by Quickshell's task list, and may lack common workspaces. Patched builds
can differ. Lume hides controls whose protocol state is empty; no fake
workspaces are created.
