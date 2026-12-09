# System monitor pill

`bar/SystemMonitor.qml` adds a compact CPU-only pill to the right side of the
top bar. Clicking it opens `bar/SystemMonitorPopup.qml`, which shows average
live CPU frequency in MHz, memory in used/total GiB, CPU temperature with a
range bar, and fan speed with a rotating icon when the fan is running.
Frequency is averaged across online CPUs that expose `scaling_cur_freq`; it is
unavailable when cpufreq data is not exposed. The popup uses the shared
`PopupHeader` and `PopupListRow` components and the active theme's spacing,
typography, icon, radius, and surface tokens. The outer popup is the single
card surface; metric rows use quiet separators rather than nested cards. Local
theme-tinted vector icons identify CPU, memory, temperature, and fan. Its four
metric rows share the same geometry and hierarchy; the small usage bars and
running-fan animation remain domain-specific. The CPU pill is mounted in the
bar and its popup remains reachable from Quick Settings.
The pill queries `scripts/session-daemon.sh usage` (backed by `lumeshell-session`) every 2 seconds while the bar is
mounted (every 1.5 seconds while the details popup is open). CPU load becomes
available after the second sample because it is calculated from counter deltas.
The bar indicator renders a chubby theme-tinted animated cat
(`bar-cat-walk-0`..`bar-cat-walk-7` 8-frame feline walk at `0%–14%` CPU load,
switching to `bar-cat-run-0`..`bar-cat-run-5` 6-frame suspension gallop at
`15%–100%` along CatWalk's `ceil(5000 / sqrt(cpu + 35) - 400)` ms curve floored
at `65ms`, falling back to `bar-cat-idle` while CPU telemetry is unavailable): neutral at normal load,
yellow from 70%, and red from 90%; its tooltip gives the exact percentage and
label, while the popup shows the other metrics.

The calendar dashboard keeps its holiday pills and does not start telemetry
polling. `scripts/session-daemon.sh sensors` (`lumeshell-session`) discovers temperature and fan sensors in
one pass and polls only while the details popup is open. FileView reads a known
file path, while these sensor paths require runtime discovery across hwmon and
thermal-zone directories, so that discovery stays in the testable helper. On
ThinkPad hardware, the fan row also reads the requested PWM percentage so it
can distinguish a stopped fan from a fan commanded to run when the tachometer
still reports zero RPM.

`tests/test_system_usage.py` covers the procfs calculations. QML and runtime
integration are checked by `scripts/validate.sh` and the standard Quickshell
service restart.
