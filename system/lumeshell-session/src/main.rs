mod bounded;
mod bluetooth_discovery;
mod bluetooth_service;
mod clipboard_daemon;
mod clipboard_store;
mod compositor;
mod containers;
mod dbus;
mod hw;
mod launcher;
mod netlink;
mod notification_store;
mod paths;
mod policy;
mod power_controls;
mod power_policy;
mod session_settings;
mod status;
mod sysfs;
mod telemetry;

use compositor::CompositorClient;
use std::env;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use sysfs::{LinuxSysfs, SystemState};


fn print_usage() {
    eprintln!(
        "\
lumeshell-session - Lume Shell native session power, telemetry, ScreenSaver, and clamshell helper

USAGE:
  lumeshell-session daemon                        Run D-Bus inhibitors, ScreenSaver, telemetry, and uevent monitor
  lumeshell-session lid-close                     Handle laptop lid close (clamshell / lock+dpms / suspend)
  lumeshell-session lid-open                      Handle laptop lid open (restore internal output / dpms on)
  lumeshell-session idle-suspend                  Suspend only if currently running on battery
  lumeshell-session status                        Print current power, lid, and DRM external state as JSON
  lumeshell-session usage [prev_total prev_idle]  Print CPU and memory usage JSON
  lumeshell-session sensors                       Print hardware temperature and fan RPM JSON
  lumeshell-session network-status [--scan]       Print NetworkManager status JSON via D-Bus
  lumeshell-session bluetooth-status              Print BlueZ adapter and devices JSON via D-Bus
  lumeshell-session bluetooth-action <act> [mac]  Execute quick Bluetooth action JSON via D-Bus
  lumeshell-session bluetooth-discovery           Own popup discovery until this process exits
  lumeshell-session bluetooth-service             Run line-delimited JSON BluetoothCore worker
  lumeshell-session brightness-status             Print active backlight brightness JSON
  lumeshell-session brightness-action <args...>   Set/dim/restore backlight brightness JSON
  lumeshell-session battery-health                Print battery health JSON from sysfs
  lumeshell-session battery-charge-limit-status   Print ThinkPad charge limit JSON from sysfs
  lumeshell-session cpu-boost-status              Print CPU boost state JSON from sysfs
  lumeshell-session energy-profile [args...]      Read or set power profile / Ultra Eco JSON
  lumeshell-session cpu-boost [args...]           Read, set, or restore CPU boost preference JSON
  lumeshell-session battery-charge-limit [args..] Read or set ThinkPad charge threshold JSON
  lumeshell-session migrate-paths                 Migrate legacy XDG paths to lume-shell JSON
  lumeshell-session bar-settings [args...]        Read or persist bar surface/layout/clock JSON
  lumeshell-session workspace-settings [args...]  Read or persist workspace config JSON
  lumeshell-session glass-settings [args...]      Read or persist shell glass alpha JSON
  lumeshell-session font-settings [args...]       Read, list, or persist shell typography JSON
  lumeshell-session power-policy-status           Print opt-in system and user power automation status JSON
  lumeshell-session power-user-automations <0|1> <0|1>
                                                  Save user power automation preferences (Ultra Eco 15%, boost restore)
  lumeshell-session power-system-policy-set <0|1> <0|1> <0|1>
                                                  Update opt-in system power policy via Polkit helper
  lumeshell-session idle-config-get               Print idle-power configuration JSON
  lumeshell-session idle-config-set <args...>     Persist idle-power configuration JSON
  lumeshell-session game-status                   Print running Steam games JSON from /proc
  lumeshell-session recording-status              Print screen-recording status JSON
  lumeshell-session run-bounded <ms> <cmd...>     Execute command with deadline and 64 KiB cap
  lumeshell-session clipboard-daemon              Supervise wl-paste --watch and persist clipboard history
  lumeshell-session clipboard-capture             Capture one clipboard selection (used by wl-paste --watch)
  lumeshell-session clipboard-status              Print recent clipboard history summary JSON
  lumeshell-session launcher <action> [args...]   Serve Spotlight data queries and clipboard actions
  lumeshell-session containers <action> [args..]  Inspect and manage Podman/Docker and Distrobox containers
  lumeshell-session notification-store            Run line-delimited JSON notification SQLite worker
  lumeshell-session dispatch <action> [args...]   Dispatch workspace/window/submap/dpms natively
  lumeshell-session session <action>              Run lock/suspend/logout/reboot/poweroff"
    );
}

fn run_daemon(sys: Arc<LinuxSysfs>, actions: Arc<CompositorClient>) -> io::Result<()> {
    // Exit automatically if the parent lume-shell process terminates or restarts.
    unsafe {
        libc::prctl(
            libc::PR_SET_PDEATHSIG,
            libc::SIGTERM as libc::c_ulong,
            0usize,
            0usize,
            0usize,
        );
    }

    let stdout_lock = Arc::new(Mutex::new(io::stdout()));
    let emit: dbus::EventEmitter = Arc::new(move |line: &str| {
        if let Ok(mut out) = stdout_lock.lock() {
            let _ = writeln!(out, "{line}");
            let _ = out.flush();
        }
    });

    let sys_emit = Arc::clone(&emit);
    let sys_actions = Arc::clone(&actions);
    thread::Builder::new()
        .name("lume-dbus-system".to_string())
        .spawn(move || {
            dbus::run_system_bus_loop(sys_actions, sys_emit);
        })?;

    let ss_emit = Arc::clone(&emit);
    thread::Builder::new()
        .name("lume-dbus-screensaver".to_string())
        .spawn(move || {
            dbus::run_screensaver_loop(ss_emit);
        })?;

    let usage_emit = Arc::clone(&emit);
    thread::Builder::new()
        .name("lume-usage-telemetry".to_string())
        .spawn(move || {
            let proc_root = Path::new("/proc");
            let sys_root = Path::new("/sys");
            let (first_json, mut prev_total, mut prev_idle) =
                telemetry::usage_json(proc_root, sys_root, 0, 0, Some("usage"));
            usage_emit(&first_json);
            loop {
                thread::sleep(Duration::from_secs(2));
                let (json, total, idle) =
                    telemetry::usage_json(proc_root, sys_root, prev_total, prev_idle, Some("usage"));
                prev_total = total;
                prev_idle = idle;
                usage_emit(&json);
            }
        })?;

    policy::run_netlink_loop(sys.as_ref(), actions.as_ref(), &|line| emit(line))
}

fn invoked_as(arg0: &str, name: &str) -> bool {
    Path::new(arg0).file_name().and_then(|n| n.to_str()) == Some(name)
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    if let Some(arg0) = args.first() {
        if invoked_as(arg0, "lumeshell-battery-charge-limit") {
            return power_policy::run_charge_limit_cli(&args[1..]);
        }
        if invoked_as(arg0, "lumeshell-cpu-boost") {
            return power_controls::run_cpu_boost_privileged_cli(&args[1..]);
        }
        if invoked_as(arg0, "lumeshell-power-profile") {
            return power_controls::run_power_profile_privileged_cli(&args[1..]);
        }
    }

    let Some(cmd) = args.get(1).map(String::as_str) else {
        print_usage();
        return ExitCode::from(2);
    };

    let sys = Arc::new(LinuxSysfs);
    let actions = Arc::new(CompositorClient);

    match cmd {
        "daemon" => {
            if let Err(err) = run_daemon(sys, actions) {
                eprintln!("lumeshell-session daemon failed: {err}");
                return ExitCode::FAILURE;
            }
        }
        "lid-close" | "close" => policy::handle_lid_close(sys.as_ref(), actions.as_ref()),
        "lid-open" | "open" => policy::handle_lid_open(sys.as_ref(), actions.as_ref()),
        "idle-suspend" => policy::handle_idle_suspend(sys.as_ref(), actions.as_ref()),
        "mark-locked" => sysfs::mark_lock_ready(),
        "clear-locked" => sysfs::clear_lock_ready(),
        "status" => {
            println!(
                r#"{{"on_ac":{},"lid_closed":{},"external_drm":{}}}"#,
                sys.is_on_ac(),
                sys.is_lid_closed(),
                sys.has_external_drm()
            );
        }
        "usage" => {
            let prev_total = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);
            let prev_idle = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(0);
            let (json, _, _) =
                telemetry::usage_json(Path::new("/proc"), Path::new("/sys"), prev_total, prev_idle, None);
            println!("{json}");
        }
        "sensors" => {
            println!(
                "{}",
                telemetry::sensors_json(Path::new("/sys/class/hwmon"), Path::new("/sys/class/thermal"))
            );
        }
        "network-status" => {
            let do_scan = args.iter().skip(2).any(|a| a == "--scan");
            println!("{}", status::network_status_json(do_scan));
        }
        "bluetooth-status" => {
            println!("{}", status::bluetooth_status_json());
        }
        "bluetooth-action" => {
            return bluetooth_discovery::run_action(&args[2..]);
        }
        "bluetooth-discovery" => {
            if let Err(err) = bluetooth_discovery::run() {
                eprintln!("Bluetooth discovery stopped: {err}");
                return ExitCode::from(1);
            }
        }
        "bluetooth-service" => {
            if let Err(err) = bluetooth_service::run() {
                eprintln!("Bluetooth service failed: {err}");
                return ExitCode::from(1);
            }
        }
        "brightness-status" => {
            println!("{}", hw::brightness_status_json(Path::new("/sys/class/backlight")));
        }
        "brightness-action" => {
            let (json, code) = hw::brightness_action(&args[2..]);
            println!("{json}");
            return ExitCode::from(code.clamp(0, 255) as u8);
        }
        "battery-health" => {
            println!("{}", hw::battery_health_json(Path::new("/sys/class/power_supply")));
        }
        "battery-charge-limit-status" => {
            println!(
                "{}",
                hw::battery_charge_limit_status_json(Path::new("/sys/class/power_supply"))
            );
        }
        "cpu-boost-status" => {
            println!("{}", hw::cpu_boost_status_json(Path::new("/sys")));
        }
        "energy-profile" => {
            let (json, code) = power_controls::energy_profile_cli(&args[2..]);
            println!("{json}");
            return ExitCode::from(code.clamp(0, 255) as u8);
        }
        "cpu-boost" => {
            let (json, code) = power_controls::cpu_boost_cli(&args[2..]);
            println!("{json}");
            return ExitCode::from(code.clamp(0, 255) as u8);
        }
        "battery-charge-limit" => {
            let (json, code) = power_controls::battery_charge_limit_cli(&args[2..]);
            println!("{json}");
            return ExitCode::from(code.clamp(0, 255) as u8);
        }
        "migrate-paths" => {
            let (json, code) = session_settings::migrate_paths_cli();
            println!("{json}");
            return ExitCode::from(code.clamp(0, 255) as u8);
        }
        "bar-settings" => {
            let (json, code) = session_settings::bar_settings_cli(&args[2..]);
            println!("{json}");
            return ExitCode::from(code.clamp(0, 255) as u8);
        }
        "workspace-settings" => {
            let (json, code) = session_settings::workspace_settings_cli(&args[2..]);
            println!("{json}");
            return ExitCode::from(code.clamp(0, 255) as u8);
        }
        "glass-settings" => {
            let (json, code) = session_settings::glass_settings_cli(&args[2..]);
            println!("{json}");
            return ExitCode::from(code.clamp(0, 255) as u8);
        }
        "font-settings" => {
            let (json, code) = session_settings::font_settings_cli(&args[2..]);
            println!("{json}");
            return ExitCode::from(code.clamp(0, 255) as u8);
        }
        "power-policy-status" => {
            println!("{}", power_policy::policy_status_json());
        }
        "power-user-automations" => {
            let (json, code) = power_policy::set_user_automations(&args[2..]);
            println!("{json}");
            return ExitCode::from(code.clamp(0, 255) as u8);
        }
        "power-system-policy-set" => {
            let (json, code) = power_policy::set_system_policy_via_helper(&args[2..]);
            println!("{json}");
            return ExitCode::from(code.clamp(0, 255) as u8);
        }
        "idle-config-get" => {
            println!("{}", power_policy::idle_config_get_json());
        }
        "idle-config-set" => {
            let (json, code) = power_policy::idle_config_set(&args[2..]);
            println!("{json}");
            return ExitCode::from(code.clamp(0, 255) as u8);
        }
        "game-status" => {
            let (proc_root, steamapps) = hw::default_game_paths();
            println!("{}", hw::game_status_json(&proc_root, &steamapps));
        }
        "recording-status" => {
            let pkg_script = Path::new("/usr/share/lume-shell/scripts/screen-recording.py");
            let dev_script = env::current_exe().ok().and_then(|exe| {
                exe.parent()
                    .and_then(|p| p.parent())
                    .and_then(|p| p.parent())
                    .and_then(|p| p.parent())
                    .map(|p| p.join("scripts/screen-recording.py"))
            });
            let fallback = env::var_os("LUMESHELL_SCRIPTS_DIR")
                .map(|d| Path::new(&d).join("screen-recording.py"))
                .filter(|p| p.is_file())
                .or_else(|| dev_script.filter(|p| p.is_file()))
                .or_else(|| pkg_script.is_file().then(|| pkg_script.to_path_buf()));
            println!("{}", hw::recording_status_json(fallback.as_deref()));
        }
        "run-bounded" => {
            let code = bounded::exec_bounded(&args[2..]);
            return ExitCode::from(code.clamp(0, 255) as u8);
        }
        "clipboard-daemon" => {
            let cfg = clipboard_store::ClipboardPaths::default_xdg();
            return clipboard_daemon::run_daemon(&cfg);
        }
        "clipboard-capture" => {
            clipboard_daemon::drain_watch_stdin();
            let cfg = clipboard_store::ClipboardPaths::default_xdg();
            clipboard_daemon::capture_clipboard(&cfg);
        }
        "clipboard-status" => {
            let cfg = clipboard_store::ClipboardPaths::default_xdg();
            println!("{}", clipboard_daemon::status_json(&cfg));
        }
        "launcher" => return launcher::run_cli(&args[2..]),
        "containers" => return containers::run_cli(&args[2..]),
        "notification-store" => {
            let cfg = notification_store::NotificationPaths::default_xdg();
            return notification_store::serve(&cfg);
        }
        "dispatch" => match compositor::dispatch_compositor(&args[2..]) {
            Ok(Some(out)) => print!("{out}"),
            Ok(None) => {}
            Err(err) => {
                eprintln!("{err}");
                return ExitCode::from(1);
            }
        },
        "session" => {
            if let Err(err) = compositor::run_session_action(args.get(2).map(String::as_str)) {
                eprintln!("{err}");
                return ExitCode::from(1);
            }
        }
        "-h" | "--help" | "help" => print_usage(),
        other => {
            eprintln!("unknown subcommand: {other}");
            print_usage();
            return ExitCode::from(2);
        }
    }

    ExitCode::SUCCESS
}

