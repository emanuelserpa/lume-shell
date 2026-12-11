# Build and validation

## Arch package

Build the package from the current checkout:

```sh
cd packaging/arch
makepkg --cleanbuild
```

The local build does not install or restart the running shell. See
[`packaging/arch/README.md`](../packaging/arch/README.md) for package contents
and release builds.

## Automated checks

Run the offline project validator before committing or deploying. It does not
query live hardware/network helpers or send commands to the running shell:

```sh
./scripts/validate.sh --offline
```

Use `--live` only when you want to query actual hardware and network helpers.
The Spotlight latency probe is separate and opt-in with
`--spotlight-latency`; it toggles the live launcher. `--visual` runs the
compositor/environment checks.

During development, choose the scope for the affected domain:

```sh
./scripts/validate.sh --scope ui
./scripts/validate.sh --scope themes
./scripts/validate.sh --scope spotlight
./scripts/validate.sh --scope clipboard
./scripts/validate.sh --scope power
./scripts/validate.sh --scope network
./scripts/validate.sh --scope bluetooth
./scripts/validate.sh --scope settings
```

Every scope compiles Python sources, builds and tests the Rust session helper,
runs shared command/path/backend contracts and the subsystem's QML regression
tests, plus its Python tests and QML static checks. `ui` checks all QML and QML
tests; other scopes lint the subsystem files and run only its mapped QML tests
from [the current-state map](current-state.md).
Shared compositor-boundary and theme-color guards also run. Targeted runs omit
some repository-wide checks, so they do not replace the full offline validator
before integration or release. Success prints one summary line; `--verbose`
shows passing checks. Failures include the failing file/test, diagnostics and a
reproduction command. The `bluetooth` scope reports that no Bluetooth QML
behavior test exists yet; its status/action backend contracts still run.

For visual checks, see [`visual-regression-checklist.md`](visual-regression-checklist.md).
Automated checks do not replace visual review of Wayland surfaces, popup
placement, monitor behavior, and font rendering.

## Release gate

Run the local validator on the intended commit before tagging. The current
release workflow first runs a `validate` job (`./scripts/validate.sh --offline --skip-qmllint`,
covering unit tests, QML behavior tests, syntax/module checks, and Markdown links)
and builds/publishes the Arch package and SHA-256 checksum only when validation
passes. Publication approval still depends on the repository's `release`
Environment settings on GitHub.
