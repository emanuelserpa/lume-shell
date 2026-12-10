# Hyprland integration

Lume runs inside an existing Hyprland session. It supplies the bar, Spotlight,
notifications, lockscreen, and idle controls. Your monitor layout, keybindings,
and login manager remain part of your Hyprland setup.

## Install

Build and install Lume using the [Arch package guide](../../packaging/arch/README.md).
The package includes Quickshell configuration under `/usr/share/lume-shell`,
the `lume-shell` command, and the compiled `lumeshell-session` Rust backend.
You do not need to build or start that backend separately after installing the package.

For the compositor and its portal integration:

```sh
sudo pacman -S --needed hyprland xdg-desktop-portal-hyprland
```

Use an authentication agent such as `hyprpolkitagent` for actions that require
Polkit authorization, and configure its startup following the agent's instructions.
The [shared setup guide](wayland-install.md#optional-features) lists tools for
clipboard, audio, network, and other optional features. On Hyprland, night light
uses `hyprsunset`. Wallpaper changes need a running `awww` or `swww` daemon.
These tools need their own installation; choosing a wallpaper does not install them.

## Start Lume

To try it, run this from a terminal inside Hyprland:

```sh
lume-shell
```

Stop that foreground instance before enabling automatic startup.

For a session that manages `graphical-session.target` and exports the compositor
environment to the systemd user manager:

```sh
systemctl --user daemon-reload
systemctl --user enable --now lume-shell.service
```

Current Hyprland has native systemd session integration. UWSM is another session
management option, but Lume does not require it. Follow the instructions matching
your installed version in the [Hyprland systemd guide](https://wiki.hypr.land/configuring/extra/systemd/)
or the [UWSM guide](https://wiki.hypr.land/useful-utilities/uwsm/).
Do not add old target-management commands to a session that already handles them.

If your setup does not manage a systemd graphical session, launch `lume-shell`
once through Hyprland's startup configuration instead. Use the startup syntax
for your Hyprland version. Choose either this route or the user service, so only
one Lume instance runs.

## Shortcuts

Bind these commands to your preferred keys in Hyprland:

| Action | Command |
| --- | --- |
| Toggle Spotlight | `lume-shell spotlight toggle` |
| Clipboard history | `lume-shell spotlight clipboard` |
| Theme Studio | `lume-shell spotlight theme` |
| Lock | `lume-shell lock` |

The package does not install personal keybindings or monitor rules.

## Idle, lock, and power

Lume's `IdlePowerState` uses Quickshell idle monitors for dimming, locking,
display power, and suspension on battery. `lumeshell-session` supplies session
and power events, inhibitors, and lid handling. The shell starts it automatically.

Do not enable `hypridle.service` just for Lume. If you already use hypridle,
choose which idle manager will own those actions: disable Lume's idle management
in Spotlight's display/energy settings, or remove the overlapping hypridle
startup and timers. The defaults and configuration location are documented in
[shared session behavior](wayland-install.md#idle-lock-and-power).

Locking uses `lume-shell lock` and the packaged PAM profiles. Hyprlock is not a
Lume dependency or an automatic fallback. See the
[lockscreen guide](../guides/lockscreen-prototype.md) for authentication and
validation limits.

Extra power automations, such as charge-limit restoration and CPU boost
restoration, are opt-in. Configure them through Spotlight (`:tela` or `:energia`);
see [power controls](../guides/power-controls.md). Existing lid-switch bindings
or personal clamshell scripts should also be reviewed before combining them
with Lume's session handling.

## Check the session

For service startup issues:

```sh
systemctl --user status lume-shell.service
journalctl --user -u lume-shell.service -b --no-pager -n 80
```

For dependency and compositor diagnostics:

```sh
/usr/share/lume-shell/scripts/doctor.sh --skip-validate
```

If the foreground command works but the service does not, check the session's
systemd integration and exported Wayland/Hyprland environment. See the
[shared diagnostics](wayland-install.md#diagnose) and
[compositor compatibility notes](compositor-integration.md).
