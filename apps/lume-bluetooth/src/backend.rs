use crate::theme::{palette_path, read_theme, Theme};
use eframe::egui;
use lume_bluetooth_core::{
    AdapterInfo, AgentConfig, AgentPrompt, AgentReply, AuthRequestKind, BluetoothCore, CoreError,
    CoreSnapshot, DeviceCategory, DeviceInfo, ErrorCode, LibdbusTransport,
};
use std::io::{Read, Write};
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const CLIENT_ID: &str = "lume-bluetooth-settings";

#[derive(Clone, Debug)]
pub enum Command {
    Power(bool),
    Discoverable(bool),
    SelectAdapter(String),
    Scan(bool),
    Connect(String),
    Disconnect(String),
    Pair(String),
    CancelPair(String),
    Trust(String, bool),
    Rename(String, String),
    Forget(String),
    Auth(u64, AgentReply),
    Refresh,
}

pub enum Event {
    Snapshot(CoreSnapshot),
    Error(String),
    Theme(Theme),
    Activate,
}

pub enum Activation {
    Listener(UnixListener, PathBuf, u64, u64),
    AlreadyRunning,
    Unavailable,
}

pub fn activation_path_in(dir: &Path, mock: bool) -> PathBuf {
    dir.join(if mock {
        "lume-bluetooth-mock.sock"
    } else {
        "lume-bluetooth.sock"
    })
}

fn activation_path(mock: bool) -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    let metadata = std::fs::metadata(&dir).ok()?;
    if !metadata.is_dir() || metadata.permissions().mode() & 0o077 != 0 {
        return None;
    }
    Some(activation_path_in(&dir, mock))
}

pub fn prepare_activation(mock: bool) -> Activation {
    let Some(path) = activation_path(mock) else {
        return Activation::Unavailable;
    };
    if let Ok(mut stream) = UnixStream::connect(&path) {
        let _ = stream.write_all(b"activate\n");
        return Activation::AlreadyRunning;
    }
    if let Ok(metadata) = std::fs::symlink_metadata(&path) {
        if !metadata.file_type().is_socket() || std::fs::remove_file(&path).is_err() {
            return Activation::Unavailable;
        }
    }
    match UnixListener::bind(&path) {
        Ok(listener) => {
            let Ok(metadata) = std::fs::symlink_metadata(&path) else {
                return Activation::Unavailable;
            };
            let mut perms = metadata.permissions();
            perms.set_mode(0o600);
            if !metadata.file_type().is_socket()
                || std::fs::set_permissions(&path, perms).is_err()
                || listener.set_nonblocking(true).is_err()
            {
                return Activation::Unavailable;
            }
            use std::os::unix::fs::MetadataExt;
            Activation::Listener(listener, path, metadata.dev(), metadata.ino())
        }
        Err(_) => {
            if let Ok(mut stream) = UnixStream::connect(&path) {
                let _ = stream.write_all(b"activate\n");
                Activation::AlreadyRunning
            } else {
                Activation::Unavailable
            }
        }
    }
}

pub fn serve_activation(
    listener: UnixListener,
    path: PathBuf,
    device: u64,
    inode: u64,
    events: mpsc::Sender<Event>,
    repaint: egui::Context,
    shutdown: Arc<AtomicBool>,
) {
    thread::Builder::new()
        .name("lume-bluetooth-activation".into())
        .spawn(move || {
            while !shutdown.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
                        let mut request = [0; 9];
                        if stream.read_exact(&mut request).is_ok() && request == *b"activate\n" {
                            let _ = events.send(Event::Activate);
                            repaint.request_repaint();
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(40));
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            use std::os::unix::fs::MetadataExt;
            if std::fs::symlink_metadata(&path).is_ok_and(|metadata| {
                metadata.file_type().is_socket()
                    && metadata.dev() == device
                    && metadata.ino() == inode
            }) {
                let _ = std::fs::remove_file(path);
            }
        })
        .ok();
}

pub fn empty_snapshot() -> CoreSnapshot {
    CoreSnapshot {
        version: 1,
        bluez_available: false,
        active_adapter_path: None,
        adapters: Vec::new(),
        devices: Vec::new(),
        pending_ops: Vec::new(),
        active_prompt: None,
        scan_active: false,
        scan_owned_by_lume: false,
        scan_expires_at_ms: None,
        agent_registered: false,
        errors: Vec::new(),
    }
}

fn mock_device(
    num: &str,
    name: &str,
    icon: &str,
    category: DeviceCategory,
    paired: bool,
    connected: bool,
    rssi: i16,
    battery: Option<u8>,
    has_audio: bool,
) -> DeviceInfo {
    DeviceInfo {
        path: format!("/org/bluez/hci0/dev_AA_BB_CC_DD_EE_{num}"),
        adapter_path: "/org/bluez/hci0".into(),
        address: format!("AA:BB:CC:DD:EE:{num}"),
        name: name.into(),
        alias: name.into(),
        icon: icon.into(),
        class: 0,
        category,
        paired,
        trusted: false,
        blocked: false,
        connected,
        pairing: false,
        rssi: Some(rssi),
        battery,
        uuids: Vec::new(),
        has_audio,
    }
}

pub fn mock_snapshot() -> CoreSnapshot {
    let mut snapshot = empty_snapshot();
    snapshot.bluez_available = true;
    snapshot.active_adapter_path = Some("/org/bluez/hci0".into());
    snapshot.adapters.push(AdapterInfo {
        path: "/org/bluez/hci0".into(),
        address: "14:5A:FC:18:15:D2".into(),
        name: "Lume Mock Adapter".into(),
        alias: "Laptop Bluetooth".into(),
        powered: true,
        discovering: true,
        discoverable: false,
        discoverable_timeout: 0,
        pairable: true,
        pairable_timeout: 0,
    });
    snapshot.devices = vec![
        mock_device(
            "01",
            "Wireless Mouse",
            "input-mouse",
            DeviceCategory::InputMouse,
            true,
            true,
            -48,
            Some(78),
            false,
        ),
        mock_device(
            "02",
            "Lume Headphones",
            "audio-headphones",
            DeviceCategory::AudioHeadphones,
            true,
            false,
            -61,
            Some(54),
            true,
        ),
        mock_device(
            "03",
            "New Keyboard",
            "input-keyboard",
            DeviceCategory::InputKeyboard,
            false,
            false,
            -70,
            None,
            false,
        ),
    ];
    snapshot.scan_active = true;
    snapshot.scan_owned_by_lume = true;
    snapshot
}

pub fn mock_snapshot_for(scenario: Option<&str>) -> CoreSnapshot {
    let mut state = mock_snapshot();
    match scenario.unwrap_or("default") {
        "disabled" => {
            if let Some(adapter) = state.adapters.first_mut() {
                adapter.powered = false;
                adapter.discovering = false;
            }
            state.scan_active = false;
            state.scan_owned_by_lume = false;
        }
        "no-adapter" => {
            state.adapters.clear();
            state.active_adapter_path = None;
            state.devices.clear();
            state.scan_active = false;
            state.scan_owned_by_lume = false;
        }
        "empty" => {
            state.devices.clear();
            state.scan_active = false;
            state.scan_owned_by_lume = false;
        }
        "low-battery" => {
            if let Some(device) = state.devices.iter_mut().find(|device| device.connected) {
                device.battery = Some(15);
            }
        }
        "error" => state.errors.push(CoreError {
            code: ErrorCode::PermissionDenied,
            detail: "Mock Bluetooth operation failed".into(),
            target_path: None,
            at_ms: now_ms(),
        }),
        "pairing" => {
            if let Some(path) = state
                .devices
                .iter()
                .find(|d| !d.paired)
                .map(|d| d.path.clone())
            {
                apply_mock_command(&mut state, Command::Pair(path));
            }
        }
        _ => {}
    }
    state
}

pub fn apply_mock_command(state: &mut CoreSnapshot, command: Command) {
    match command {
        Command::Power(on) => {
            for adapter in &mut state.adapters {
                adapter.powered = on;
            }
        }
        Command::Discoverable(on) => {
            if let Some(a) = state
                .adapters
                .iter_mut()
                .find(|a| Some(a.path.as_str()) == state.active_adapter_path.as_deref())
            {
                a.discoverable = on;
            }
        }
        Command::SelectAdapter(path) if state.adapters.iter().any(|a| a.path == path) => {
            state.active_adapter_path = Some(path);
        }
        Command::Scan(on) => {
            state.scan_active = on;
            state.scan_owned_by_lume = on;
        }
        Command::Connect(path) => {
            if let Some(d) = state.devices.iter_mut().find(|d| d.path == path) {
                d.connected = true;
            }
        }
        Command::Disconnect(path) => {
            if let Some(d) = state.devices.iter_mut().find(|d| d.path == path) {
                d.connected = false;
            }
        }
        Command::Pair(path) => {
            if let Some(d) = state.devices.iter_mut().find(|d| d.path == path) {
                d.pairing = true;
                state.active_prompt = Some(AgentPrompt {
                    request_id: 1,
                    device_path: path,
                    device_name: d.display_name().to_owned(),
                    device_address: d.address.clone(),
                    auth: AuthRequestKind::RequestConfirmation { passkey: 553_221 },
                    initiator_client_id: Some(CLIENT_ID.into()),
                    expires_at_ms: now_ms() + 30_000,
                });
            }
        }
        Command::CancelPair(path) => {
            if let Some(d) = state.devices.iter_mut().find(|d| d.path == path) {
                d.pairing = false;
            }
            if state
                .active_prompt
                .as_ref()
                .is_some_and(|p| p.device_path == path)
            {
                state.active_prompt = None;
            }
        }
        Command::Trust(path, trusted) => {
            if let Some(d) = state.devices.iter_mut().find(|d| d.path == path) {
                d.trusted = trusted;
            }
        }
        Command::Rename(path, alias) => {
            if let Some(d) = state.devices.iter_mut().find(|d| d.path == path) {
                d.alias = alias;
            }
        }
        Command::Forget(path) => state.devices.retain(|d| d.path != path),
        Command::Auth(id, reply)
            if state
                .active_prompt
                .as_ref()
                .is_some_and(|p| p.request_id == id) =>
        {
            if matches!(reply, AgentReply::Accept) {
                if let Some(path) = state.active_prompt.as_ref().map(|p| p.device_path.clone()) {
                    if let Some(d) = state.devices.iter_mut().find(|d| d.path == path) {
                        d.paired = true;
                    }
                }
            }
            state.active_prompt = None;
        }
        Command::SelectAdapter(_) | Command::Auth(_, _) | Command::Refresh => {}
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn connect_core(
    events: &std::sync::mpsc::Sender<Event>,
    repaint: &egui::Context,
    shutdown: &AtomicBool,
) -> Option<BluetoothCore<LibdbusTransport>> {
    while !shutdown.load(Ordering::Acquire) {
        match LibdbusTransport::connect() {
            Ok(transport) => {
                let mut core = BluetoothCore::new(transport, AgentConfig::default());
                core.register_client(CLIENT_ID);
                return Some(core);
            }
            Err(e) => {
                let _ = events.send(Event::Error(e.message));
                repaint.request_repaint();
                thread::sleep(Duration::from_secs(2));
            }
        }
    }
    None
}

fn emit_snapshot(
    last: &mut CoreSnapshot,
    next: CoreSnapshot,
    events: &std::sync::mpsc::Sender<Event>,
    repaint: &egui::Context,
) {
    if next != *last {
        *last = next.clone();
        let _ = events.send(Event::Snapshot(next));
        repaint.request_repaint();
    }
}

pub fn spawn_backend(
    commands: Receiver<Command>,
    events: std::sync::mpsc::Sender<Event>,
    repaint: egui::Context,
    mock: Option<CoreSnapshot>,
    shutdown: Arc<AtomicBool>,
) {
    if let Some(mut state) = mock {
        thread::Builder::new()
            .name("lume-bluetooth-mock".into())
            .spawn(move || {
                let _ = events.send(Event::Snapshot(state.clone()));
                repaint.request_repaint();
                while let Ok(command) = commands.recv() {
                    apply_mock_command(&mut state, command);
                    let _ = events.send(Event::Snapshot(state.clone()));
                    repaint.request_repaint();
                }
            })
            .ok();
        return;
    }

    thread::Builder::new()
        .name("lume-bluetooth-bluez".into())
        .spawn(move || {
            let Some(mut core) = connect_core(&events, &repaint, &shutdown) else {
                return;
            };
            let mut last = match core.init(now_ms()) {
                Ok(s) => s,
                Err(e) => {
                    let _ = events.send(Event::Error(e.detail));
                    core.snapshot()
                }
            };
            let _ = events.send(Event::Snapshot(last.clone()));
            repaint.request_repaint();

            let theme_file = palette_path();
            let mut theme_stamp = std::fs::metadata(&theme_file)
                .and_then(|m| m.modified())
                .ok();

            while !shutdown.load(Ordering::Acquire) {
                while let Ok(command) = commands.try_recv() {
                    let t = now_ms();
                    let result = match command {
                        Command::Power(on) => core.set_powered(None, on, t).map(|_| ()),
                        Command::Discoverable(on) => core.set_discoverable(None, on, t).map(|_| ()),
                        Command::SelectAdapter(path) => {
                            core.select_adapter(&path).map_err(|code| CoreError {
                                code,
                                detail: "Could not select Bluetooth adapter".into(),
                                target_path: Some(path),
                                at_ms: t,
                            })
                        }
                        Command::Scan(true) => {
                            core.start_discovery(CLIENT_ID, None, t, Some(30_000))
                        }
                        Command::Scan(false) => core.stop_discovery(CLIENT_ID, t),
                        Command::Connect(path) => core.connect_device(&path, t).map(|_| ()),
                        Command::Disconnect(path) => core.disconnect_device(&path, t).map(|_| ()),
                        Command::Pair(path) => core.pair_device(&path, CLIENT_ID, t).map(|_| ()),
                        Command::CancelPair(path) => core.cancel_pairing(&path, t).map(|_| ()),
                        Command::Trust(path, trust) => {
                            core.set_trusted(&path, trust, t).map(|_| ())
                        }
                        Command::Rename(path, name) => {
                            core.rename_device(&path, &name, t).map(|_| ())
                        }
                        Command::Forget(path) => core.remove_device(&path, t).map(|_| ()),
                        Command::Auth(id, reply) => core.submit_agent_reply(id, reply, t),
                        Command::Refresh => core.sync_from_bluez(t),
                    };
                    if let Err(err) = result {
                        let _ = events.send(Event::Error(err.detail));
                    }
                    if let Err(err) = core.sync_from_bluez(now_ms()) {
                        let _ = events.send(Event::Error(err.detail));
                    }
                    emit_snapshot(&mut last, core.snapshot(), &events, &repaint);
                }

                match core.poll_and_process(500, now_ms()) {
                    Ok(snapshot) => emit_snapshot(&mut last, snapshot, &events, &repaint),
                    Err(err) => {
                        let _ = events.send(Event::Error(err.detail));
                        repaint.request_repaint();
                        thread::sleep(Duration::from_secs(1));
                        while !shutdown.load(Ordering::Acquire) {
                            let Some(mut next_core) = connect_core(&events, &repaint, &shutdown)
                            else {
                                break;
                            };
                            match next_core.init(now_ms()) {
                                Ok(snapshot) => {
                                    core = next_core;
                                    emit_snapshot(&mut last, snapshot, &events, &repaint);
                                    break;
                                }
                                Err(e) => {
                                    let _ = events.send(Event::Error(e.detail));
                                    thread::sleep(Duration::from_secs(1));
                                }
                            }
                        }
                    }
                }

                let stamp = std::fs::metadata(&theme_file)
                    .and_then(|m| m.modified())
                    .ok();
                if stamp != theme_stamp {
                    theme_stamp = stamp;
                    let _ = events.send(Event::Theme(read_theme(&theme_file)));
                    repaint.request_repaint();
                }
            }
            core.unregister_client(CLIENT_ID, now_ms());
        })
        .ok();
}
