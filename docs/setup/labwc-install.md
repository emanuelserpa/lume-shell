# labwc integration

Lume runs inside labwc and uses the workspace and window protocols available in
that session. Install it independently of your personal labwc configuration.

## Install

Follow the [Arch package guide](../../packaging/arch/README.md), then install
labwc. Add `wlopm` if you want Lume to turn displays off and back on:

```sh
sudo pacman -S --needed labwc wlopm
```

The Lume package includes the `lumeshell-session` Rust backend and the lockscreen
PAM profiles. The [shared setup guide](wayland-install.md#optional-features)
lists optional feature dependencies. On labwc, night light can use `wlsunset`;
wallpaper changes need a running `awww` or `swww` daemon. Configure a Polkit
agent and the portal backend appropriate to your desktop session separately.

`kanshi` is optional for automatic output layouts. `wtype` is only used by the
legacy workspace shortcut adapter; protocol-based workspace buttons do not
require it. Input methods such as Fcitx5 are personal session choices.

## Start Lume

Run `lume-shell` in a terminal inside labwc to try it. Stop that instance before
configuring autostart.

For a plain labwc session, add this line to `~/.config/labwc/autostart`, preserving
any existing entries:

```sh
lume-shell &
```

If your session already manages `graphical-session.target`, for example through
UWSM, use the packaged service instead:

```sh
systemctl --user daemon-reload
systemctl --user enable --now lume-shell.service
```

Use one startup method. Enabling the unit alone does not set up a graphical
session target. labwc documents environment export and optional target startup
and shutdown in its [session management manual](https://labwc.github.io/labwc.1.html).

Configure keyboard shortcuts in labwc using `lume-shell spotlight toggle`,
`lume-shell spotlight clipboard`, and `lume-shell lock` as the commands.
Monitor layouts stay in labwc or your chosen output manager.

## Idle and locking

Lume already supplies idle timers and starts its session backend automatically.
Do not add `swayidle` or `hyprlock` as requirements for Lume. If you keep an
existing idle manager, disable Lume's overlapping idle actions in Spotlight's
display/energy settings. See [idle, lock, and power](wayland-install.md#idle-lock-and-power)
for defaults and the distinction between idle behavior and opt-in power automations.

`lume-shell lock` uses Lume's native lockscreen. Check the
[lockscreen guide](../guides/lockscreen-prototype.md) for the tested scenarios.

## Compatibility and diagnostics

Workspace/window features depend on what labwc exposes to Quickshell. Lume does
not invent workspaces when the protocol list is empty. Hyprland's display
projection panel and modal submap indicator are not available here.

Use the [shared diagnostics](wayland-install.md#diagnose) and
[compositor compatibility notes](compositor-integration.md) when checking a new
labwc version. Enabling generic Wayland providers does not add missing output
or session actions.
