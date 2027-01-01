# Theme management

Theme Studio supports choosing a principal color extracted from the active
wallpaper. It offers Automatic and up to five perceptually distinct candidates,
previews Dark/Light/OLED locally, and applies only after confirmation. The
preference is stored by wallpaper content hash in
`$XDG_STATE_HOME/lume-shell/wallpaper-color-preferences.json`; choosing Automatic
removes the manual override. Preview generation does not write active palette
files or synchronize adapters. See [Cores do wallpaper](../plans/wallpaper-color-plan.md)
for the interaction and acceptance details.

Theme Studio uses compact horizontal tabs for Wallpapers, Themes,
Integrations and Bar, with tonal selection matching the shell. The right-hand
preview shows the active wallpaper and locally generated palette; it hides on
narrow layouts. Height follows the content within the available screen area,
without depending on the card's own height. Wallpaper offers source colors;
Appearance offers the variant selector and Cancel/Apply. Keyboard zones reveal
their section.
The official catalog contains 8 curated families (17 variants) with **Lume
Original** (`lume-original` Dark/Light/OLED, default for fresh installs) and
**Chameleon** featured first. Multi-variant families are: **Lume Original**
(Dark/Light/OLED), **Chameleon** (Dark/Light/OLED), **Catppuccin**
(Latte/Frappé/Macchiato/Mocha) and **Rosé Pine** (Main/Moon/Dawn).
Single-variant official themes (**Gruvbox**, **Nord**, **Everforest** and
**Dracula** Classic) appear as individual entries. Legacy OSS palettes (`tokyo-night`,
`kanagawa`, `solarized-dark`, `ghostty`) remain preserved when already active on
upgraded setups; commercial `dracula-pro*` definitions are not bundled and resolve
safely to `dracula` in memory without overwriting user files.

Community themes use the declarative `schemaVersion: 1` JSON format in
`$XDG_DATA_HOME/lume-shell/themes/` (see [Declarative Theme Schema & Adapters](theme-schema.md)).
All external adapters start **disabled (opt-in)** on fresh installations and are
configured explicitly from the **Integrações** tab or via `set-adapter`.

The Appearance section also exposes a glass opacity slider. It updates the
wallpaper stage and the shared glass surfaces immediately and persists the
requested alpha in
`$XDG_STATE_HOME/lume-shell/glass.json` (or
`~/.local/state/lume-shell/glass.json`). The preference applies across themes.
`Theme.qml` clamps it to the supported compositor range: Hyprland surfaces keep
their blur cap, while labwc retains an opaque floor and disables the slider
because it has no background blur. Mango popup cards keep their near-opaque
fallback. Text and icons remain opaque. The slider works with mouse, wheel and
the Spotlight arrow keys; Enter restores its default value.

In **Temas → Aparência → Transparência e desfoque**, **Desfoque do Lume**
enables or disables background blur independently of the opacity slider.
The choice is saved as `blur` in the same `glass.json`, applies across themes,
and is reapplied when the shell starts. Hyprland uses the existing native
glass-settings layer rules; SwayFX uses bounded `compositor-dispatch.sh
shell-blur on|off` IPC for the `quickshell` namespace. Neither path changes the
compositor-wide blur preference. The transparent bar scrim stays unblurred.
Unsupported Sway IPC responses are shown as an inline error rather than reported
as an applied effect; labwc continues to hide the blur control.

`GlassState` serializes alpha, blur and resync requests through `SettingsBinding`
so rapid toggles and simultaneous opacity changes preserve the latest choices.
`tst_glass_state.qml` covers saved-state restoration, rapid changes, errors and
retry; `test_compositor_dispatch.py` checks the isolated SwayFX commands with a
fake IPC executable, without changing the live desktop.

For clean-install portability work on Fedora Silverblue/Ublue with Hyprland,
see [Portabilidade de temas — Hyprland Atomic](theme-portability.md).
That guide describes proposed improvements, not completed setup automation.

Zen Browser uses its native theme editor independently of the shell.
The experimental adapter was removed; see [the investigation and cleanup
notes](zen-theme.md).

## Dependencies

- Python 3.
- Pillow (`python-pillow` on Arch) for wallpaper color extraction.
- The Material You color implementation is vendored under
  `scripts/vendor/materialyoucolor`; it is included in this repository.
- The generated GTK fallback stylesheet lives in
  `scripts/templates/gtk-chameleon.css`; `theme-manager.py` fills its semantic
  color tokens from the active palette.
- Wallpaper changes require a configured `awww` or `swww` backend. Theme
  adapters such as Kitty, Ghostty, Hyprland, GTK, qt5ct/qt6ct, KDE, and labwc are optional;
  an unavailable adapter does not prevent Quickshell from applying its palette.

The clean-install package list in `docs/hyprland-install.md` includes Pillow.

## Selecting and reverting themes

The theme choice is persisted under
`$XDG_STATE_HOME/lume-shell/theme.json` (or
`~/.local/state/lume-shell/theme.json` when `XDG_STATE_HOME` is unset), and
the canonical palette snapshot is written to
`$XDG_STATE_HOME/lume-shell/current_palette.json` with a compatibility symlink
at `~/.local/state/quickshell/current_palette.json`.
Use the Settings theme section or run:

```bash
python3 ~/.config/lume-shell/scripts/theme-manager.py list
python3 ~/.config/lume-shell/scripts/theme-manager.py set lume-original
python3 ~/.config/lume-shell/scripts/theme-manager.py diagnose --human
```

`set` writes the active palette and synchronizes **only explicitly enabled**
external adapters (opt-in stored in `$XDG_STATE_HOME/lume-shell/adapter-preferences.json`).
Confirmed consent requires explicit boolean entries (`schemaVersion: 1`); legacy or
unconfigured setups classify integrations conservatively as `fresh`, `awaiting_consent`,
`ambiguous`, or `third_party` without automatically enabling or overwriting external files.
Corrupted preference files fail closed (`disabled`).

Every managed write records provenance (operation type, content hash, managed keys/block,
and captured pre-Lume values) in `$XDG_STATE_HOME/lume-shell/adapter-ownership.json`
using symlink-safe `O_CREAT|O_EXCL` atomic writes. `restore-adapter <id>` removes only
verified unmodified Lume-owned files/blocks and restores previously captured keys cleanly
while preserving newer unrelated user edits; modified or ambiguous targets report
`conflict` rather than deleting files. Partial failures and skipped syncs remain
surfaced in JSON responses and in Theme Studio.

Kitty loads a generated color file for new windows and updates open windows with
`kitten @ set-colors` through a user-owned Unix socket (`allow_remote_control
socket-only` inside private `XDG_RUNTIME_DIR`). Ghostty, Hyprland, Hyprlock,
labwc, Mango, GTK 3/4, libadwaita, Qt 5/6, Btop, Fastfetch, Omarchy and ReGreet
remain independent and optional; running applications (especially Qt 5/6 and GTK 4 /
libadwaita) may still require restart and Flatpak runtime themes remain outside
global automatic overrides (`diagnose` distinguishes verified config files from
unverified runtime appearance).

Under `scripts/theme_system/`, `qt_environment.py` detects Qt configuration and
`qt_adapters.py` owns safe qt5ct/qt6ct palette writes and KDE color updates.
Theme Manager retains consent and synchronization orchestration. Kvantum is not
an active adapter; the restore path only removes legacy generated files when an
ownership record or explicit Lume marker proves ownership, and leaves unknown or
user-edited files in place.

Rapid selections update the shell palette immediately and debounce adapter
application by 150 ms. `ThemeState` retains only the latest pending selection
while a helper is running, then applies it after that helper finishes; it never
changes the command of a running process. Older helper responses cannot replace
the newer selection or its adapter status. Wallpaper refreshes wait for pending
theme selections. CLI operations hold an exclusive `theme-manager.lock` in the
state directory for their full duration, preventing concurrent shell, CLI, and
wallpaper operations from interleaving adapter writes. An application already in
progress finishes before the latest selection is synchronized.

Adapter failures are isolated: a failed Kitty, Hyprland, GTK, or labwc update
does not prevent the other adapters from being attempted, and `get` reports
which outputs remain out of sync. This status verifies generated files and
settings; it cannot prove that an already-running application reloaded them.
Recovery tests use temporary configuration directories so they do not alter the
active desktop preferences.

To revert from a wallpaper-derived Chameleon palette, select any static theme, such as
`lume-original` or `catppuccin-mocha`. The palette cache lives beside the theme
state and is regenerated when the wallpaper path or modification time changes.

Chameleon palettes expose Material tonal surface containers and paired
`secondaryContainer`/`onSecondaryContainer` and
`errorContainer`/`onErrorContainer` roles. `Theme.qml` provides compatibility
fallbacks for built-in palettes that do not yet define those roles.

## Wallpaper flow

The wallpaper gallery and `wallpaper-action.py` apply a wallpaper with the
configured backend, update the current-wallpaper cache, and refresh Chameleon
colors. Wallpaper selection is persisted separately in
`$XDG_STATE_HOME/lume-shell/wallpaper.json`. On session startup, `restore`
reapplies the saved wallpaper when available.

The gallery loads only its five visible thumbnails. WebP/AVIF previews use
Pillow and JPEG-XL uses ImageMagick to generate cached JPEGs for Qt. Arrow keys
or the wheel select an image; Enter or double-click applies it through
awww/swww. Folder selection uses zenity; Spotlight temporarily unmaps so the
native picker remains accessible, then returns to theme mode.

```bash
python3 ~/.config/lume-shell/scripts/wallpaper-action.py get
python3 ~/.config/lume-shell/scripts/wallpaper-action.py restore
```

The CLI returns a JSON envelope with `ok`, `error`, and `version` fields.
Theme manager actions are `get`, `list`, `set <id>`, `next`,
`diagnose [--human]` (strictly read-only), `set-adapter <id> <on|off>`,
`retry-adapter <id>`, `restore-adapter <id>`, `validate-theme <file>`,
`import-theme <file> [--overwrite]`, `remove-theme <id>`,
`export-theme <id> [out.json]`, `update-wallpaper [path]`,
`wallpaper-colors [path]`, `preview-wallpaper-color <path> <hex|auto> <variant>`,
and `set-wallpaper-color <path> <hex|auto> <variant>`.
`ThemeState.qml` decodes these responses through the shared
`CommandResult.js` normalizer; helper failures remain visible in the Settings
window header and in the Quickshell log. Wallpaper listing, preview, apply, and
random-selection failures are shown in the gallery status row and logged.

## Validation

After changing theme logic, run `./scripts/validate.sh` and follow the theme,
contrast, popup, transparency, and wallpaper items in
`docs/visual-regression-checklist.md`. The automated checks do not replace
checking the rendered shell under the active compositor.

Theme unit tests verify WCAG AA contrast (4.5:1) for normal foreground text on
card surfaces and for generated Material foreground/container role pairs.
Small metadata and disabled text remain separate semantic roles and require
visual review in `docs/visual-regression-checklist.md`.
