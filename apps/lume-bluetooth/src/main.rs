use eframe::egui;
use lume_bluetooth_core::{
    AdapterInfo, AgentConfig, AgentPrompt, AgentReply, AuthRequestKind, BluetoothCore, CoreError,
    CoreSnapshot, DeviceCategory, DeviceInfo, ErrorCode, LibdbusTransport, OperationKind,
    OperationPhase,
};
use serde_json::Value;
use std::io::{Read, Write};
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CLIENT_ID: &str = "lume-bluetooth-settings";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Language {
    PtBr,
    En,
}

impl Language {
    fn current() -> Self {
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
            .unwrap_or_default()
            .to_ascii_lowercase()
            .split(['.', '@'])
            .next()
            .unwrap_or_default()
            .replace('-', "_");
        if locale == "pt_br" {
            Self::PtBr
        } else {
            Self::En
        }
    }
    fn text(self, pt: &'static str, en: &'static str) -> &'static str {
        if self == Self::PtBr {
            pt
        } else {
            en
        }
    }
}

#[derive(Clone, Debug)]
enum Command {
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

enum Event {
    Snapshot(CoreSnapshot),
    Error(String),
    Theme(Theme),
    Activate,
}

enum Activation {
    Listener(UnixListener, PathBuf, u64, u64),
    AlreadyRunning,
    Unavailable,
}

fn activation_path_in(dir: &std::path::Path, mock: bool) -> PathBuf {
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

fn prepare_activation(mock: bool) -> Activation {
    let Some(path) = activation_path(mock) else {
        return Activation::Unavailable;
    };
    if let Ok(mut stream) = UnixStream::connect(&path) {
        let _ = stream.write_all(b"activate\n");
        return Activation::AlreadyRunning;
    }
    if let Ok(metadata) = std::fs::symlink_metadata(&path) {
        if !metadata.file_type().is_socket() {
            return Activation::Unavailable;
        }
        if std::fs::remove_file(&path).is_err() {
            return Activation::Unavailable;
        }
    }
    match UnixListener::bind(&path) {
        Ok(listener) => {
            let Ok(metadata) = std::fs::symlink_metadata(&path) else {
                return Activation::Unavailable;
            };
            if !metadata.file_type().is_socket() {
                return Activation::Unavailable;
            }
            let mut perms = metadata.permissions();
            perms.set_mode(0o600);
            if std::fs::set_permissions(&path, perms).is_err()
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

fn serve_activation(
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
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(40));
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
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

#[derive(Clone, Debug, PartialEq)]
struct Theme {
    light: bool,
    bg: egui::Color32,
    surface: egui::Color32,
    hover: egui::Color32,
    fg: egui::Color32,
    muted: egui::Color32,
    accent: egui::Color32,
    accent_foreground: egui::Color32,
    green: egui::Color32,
    yellow: egui::Color32,
    red: egui::Color32,
    error: egui::Color32,
    border: egui::Color32,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            light: false,
            bg: c("#1e1e2e"),
            surface: c("#313244"),
            hover: c("#45475a"),
            fg: c("#cdd6f4"),
            muted: c("#bac2de"),
            accent: c("#89b4fa"),
            accent_foreground: c("#1e1e2e"),
            green: c("#a6e3a1"),
            yellow: c("#f9e2af"),
            red: c("#f38ba8"),
            error: c("#f38ba8"),
            border: c("#585b70"),
        }
    }
}

impl Theme {
    fn raised_surface(&self) -> egui::Color32 {
        self.surface
    }
}

fn c(hex: &str) -> egui::Color32 {
    egui::Color32::from_hex(hex).unwrap_or(egui::Color32::GRAY)
}

fn draw_line(painter: &egui::Painter, a: egui::Pos2, b: egui::Pos2, color: egui::Color32) {
    painter.line_segment([a, b], egui::Stroke::new(1.8, color));
}

fn draw_bluetooth_logo(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let point = |x: f32, y: f32| {
        egui::pos2(
            rect.left() + x * rect.width(),
            rect.top() + y * rect.height(),
        )
    };
    draw_line(painter, point(0.5, 0.05), point(0.5, 0.95), color);
    draw_line(painter, point(0.5, 0.05), point(0.95, 0.32), color);
    draw_line(painter, point(0.95, 0.32), point(0.12, 0.82), color);
    draw_line(painter, point(0.5, 0.95), point(0.95, 0.68), color);
    draw_line(painter, point(0.95, 0.68), point(0.12, 0.18), color);
}

fn draw_device_icon(
    painter: &egui::Painter,
    rect: egui::Rect,
    category: DeviceCategory,
    color: egui::Color32,
) {
    let p = |x: f32, y: f32| {
        egui::pos2(
            rect.left() + x * rect.width(),
            rect.top() + y * rect.height(),
        )
    };
    let outline = egui::Stroke::new(1.7, color);
    match category {
        DeviceCategory::InputMouse => {
            let body = egui::Rect::from_min_max(p(0.31, 0.18), p(0.69, 0.82));
            painter.rect_stroke(body, 8.0, outline, egui::StrokeKind::Inside);
            draw_line(painter, p(0.5, 0.19), p(0.5, 0.43), color);
            draw_line(painter, p(0.5, 0.31), p(0.5, 0.37), color);
        }
        DeviceCategory::InputKeyboard => {
            let body = egui::Rect::from_min_max(p(0.15, 0.3), p(0.85, 0.7));
            painter.rect_stroke(body, 4.0, outline, egui::StrokeKind::Inside);
            for y in [0.42, 0.55] {
                for x in [0.28, 0.43, 0.58, 0.73] {
                    painter.circle_filled(p(x, y), 1.1, color);
                }
            }
        }
        DeviceCategory::AudioHeadphones | DeviceCategory::AudioSpeaker => {
            painter.add(egui::Shape::line(
                vec![
                    p(0.2, 0.56),
                    p(0.22, 0.39),
                    p(0.31, 0.25),
                    p(0.5, 0.18),
                    p(0.69, 0.25),
                    p(0.78, 0.39),
                    p(0.8, 0.56),
                ],
                outline,
            ));
            painter.rect_filled(
                egui::Rect::from_min_max(p(0.18, 0.48), p(0.34, 0.77)),
                4.0,
                color,
            );
            painter.rect_filled(
                egui::Rect::from_min_max(p(0.66, 0.48), p(0.82, 0.77)),
                4.0,
                color,
            );
        }
        DeviceCategory::InputGamepad => {
            let body = egui::Rect::from_min_max(p(0.13, 0.31), p(0.87, 0.7));
            painter.rect_stroke(body, 9.0, outline, egui::StrokeKind::Inside);
            draw_line(painter, p(0.28, 0.5), p(0.45, 0.5), color);
            draw_line(painter, p(0.365, 0.4), p(0.365, 0.6), color);
            painter.circle_filled(p(0.69, 0.45), 2.0, color);
            painter.circle_filled(p(0.77, 0.56), 2.0, color);
        }
        DeviceCategory::Phone | DeviceCategory::Wearable => {
            let body = egui::Rect::from_min_max(p(0.3, 0.12), p(0.7, 0.88));
            painter.rect_stroke(body, 5.0, outline, egui::StrokeKind::Inside);
            draw_line(painter, p(0.43, 0.22), p(0.57, 0.22), color);
            painter.circle_filled(p(0.5, 0.79), 1.5, color);
        }
        DeviceCategory::Computer => {
            let screen = egui::Rect::from_min_max(p(0.15, 0.2), p(0.85, 0.66));
            painter.rect_stroke(screen, 4.0, outline, egui::StrokeKind::Inside);
            draw_line(painter, p(0.5, 0.66), p(0.5, 0.8), color);
            draw_line(painter, p(0.34, 0.81), p(0.66, 0.81), color);
        }
        DeviceCategory::Other => draw_bluetooth_logo(painter, rect.shrink(8.0), color),
    }
}

fn draw_battery_icon(painter: &egui::Painter, rect: egui::Rect, percent: u8, color: egui::Color32) {
    let body = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width() - 3.0, rect.height()));
    painter.rect_stroke(
        body,
        2.0,
        egui::Stroke::new(1.2, color),
        egui::StrokeKind::Inside,
    );
    painter.rect_filled(
        egui::Rect::from_min_size(
            egui::pos2(body.right() + 0.5, body.center().y - 2.0),
            egui::vec2(2.0, 4.0),
        ),
        1.0,
        color,
    );
    if percent > 0 {
        let inner = body.shrink(2.0);
        painter.rect_filled(
            egui::Rect::from_min_size(
                inner.min,
                egui::vec2(
                    inner.width() * f32::from(percent.min(100)) / 100.0,
                    inner.height(),
                ),
            ),
            1.0,
            color,
        );
    }
}

fn battery_color(theme: &Theme, percent: u8) -> egui::Color32 {
    if percent > 35 {
        theme.green
    } else if percent > 15 {
        theme.yellow
    } else {
        theme.red
    }
}

fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    if let Ok(bytes) = std::fs::read("/usr/share/fonts/noto/NotoSans-Regular.ttf") {
        fonts.font_data.insert(
            "lume-noto-sans".into(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "lume-noto-sans".into());
    }
    ctx.set_fonts(fonts);
}

fn palette_path() -> PathBuf {
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state")
        });
    state.join("lume-shell/current_palette.json")
}

fn read_theme(path: &PathBuf) -> Theme {
    let Ok(raw) = std::fs::read(path) else {
        return Theme::default();
    };
    let Ok(root) = serde_json::from_slice::<Value>(&raw) else {
        return Theme::default();
    };
    let colors = root.get("colors").unwrap_or(&root);
    let get = |key: &str, fallback: egui::Color32| {
        colors
            .get(key)
            .and_then(Value::as_str)
            .map(c)
            .unwrap_or(fallback)
    };
    let d = Theme::default();
    let bg = get("backgroundOpaque", d.bg);
    let [r, g, b, _] = bg.to_srgba_unmultiplied();
    let luminance = 0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b);
    Theme {
        light: luminance > 145.0,
        bg,
        surface: get(
            "surfaceContainer",
            get("surfaceElevated", get("surface", d.surface)),
        ),
        hover: get("surfaceHover", d.hover),
        fg: get(
            "onSurface",
            get("surfaceForeground", get("foreground", d.fg)),
        ),
        muted: get("textMuted", d.muted),
        accent: get("primary", get("accent", d.accent)),
        accent_foreground: get("onPrimary", get("primaryForeground", d.accent_foreground)),
        green: get("green", d.green),
        yellow: get("yellow", d.yellow),
        red: get("red", d.red),
        error: get("error", d.error),
        border: get("border", d.border),
    }
}

fn empty_snapshot() -> CoreSnapshot {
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

fn mock_snapshot() -> CoreSnapshot {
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
        DeviceInfo {
            path: "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_01".into(),
            adapter_path: "/org/bluez/hci0".into(),
            address: "AA:BB:CC:DD:EE:01".into(),
            name: "Wireless Mouse".into(),
            alias: "Wireless Mouse".into(),
            icon: "input-mouse".into(),
            class: 0,
            category: DeviceCategory::InputMouse,
            paired: true,
            trusted: false,
            blocked: false,
            connected: true,
            pairing: false,
            rssi: Some(-48),
            battery: Some(78),
            uuids: Vec::new(),
            has_audio: false,
        },
        DeviceInfo {
            path: "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_02".into(),
            adapter_path: "/org/bluez/hci0".into(),
            address: "AA:BB:CC:DD:EE:02".into(),
            name: "Lume Headphones".into(),
            alias: "Lume Headphones".into(),
            icon: "audio-headphones".into(),
            class: 0,
            category: DeviceCategory::AudioHeadphones,
            paired: true,
            trusted: false,
            blocked: false,
            connected: false,
            pairing: false,
            rssi: Some(-61),
            battery: Some(54),
            uuids: Vec::new(),
            has_audio: true,
        },
        DeviceInfo {
            path: "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_03".into(),
            adapter_path: "/org/bluez/hci0".into(),
            address: "AA:BB:CC:DD:EE:03".into(),
            name: "New Keyboard".into(),
            alias: "New Keyboard".into(),
            icon: "input-keyboard".into(),
            class: 0,
            category: DeviceCategory::InputKeyboard,
            paired: false,
            trusted: false,
            blocked: false,
            connected: false,
            pairing: false,
            rssi: Some(-70),
            battery: None,
            uuids: Vec::new(),
            has_audio: false,
        },
    ];
    snapshot.scan_active = true;
    snapshot.scan_owned_by_lume = true;
    snapshot
}

fn mock_snapshot_for(scenario: Option<&str>) -> CoreSnapshot {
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
            if let Some(device) = state.devices.iter().find(|device| !device.paired) {
                let path = device.path.clone();
                apply_mock_command(&mut state, Command::Pair(path));
            }
        }
        _ => {}
    }
    state
}

fn apply_mock_command(state: &mut CoreSnapshot, command: Command) {
    match command {
        Command::Power(on) => {
            for adapter in &mut state.adapters {
                adapter.powered = on;
            }
        }
        Command::Discoverable(on) => {
            if let Some(adapter) = state
                .adapters
                .iter_mut()
                .find(|a| Some(a.path.as_str()) == state.active_adapter_path.as_deref())
            {
                adapter.discoverable = on;
            }
        }
        Command::SelectAdapter(path) => {
            if state.adapters.iter().any(|a| a.path == path) {
                state.active_adapter_path = Some(path);
            }
        }
        Command::Scan(on) => {
            state.scan_active = on;
            state.scan_owned_by_lume = on;
        }
        Command::Connect(path) => {
            if let Some(device) = state.devices.iter_mut().find(|d| d.path == path) {
                device.connected = true;
            }
        }
        Command::Disconnect(path) => {
            if let Some(device) = state.devices.iter_mut().find(|d| d.path == path) {
                device.connected = false;
            }
        }
        Command::Pair(path) => {
            if let Some(device) = state.devices.iter().find(|d| d.path == path) {
                let name = device.display_name().to_owned();
                let address = device.address.clone();
                if let Some(device) = state.devices.iter_mut().find(|d| d.path == path) {
                    device.pairing = true;
                }
                state.active_prompt = Some(AgentPrompt {
                    request_id: 1,
                    device_path: path,
                    device_name: name,
                    device_address: address,
                    auth: AuthRequestKind::RequestConfirmation { passkey: 553_221 },
                    initiator_client_id: Some(CLIENT_ID.into()),
                    expires_at_ms: now_ms() + 30_000,
                });
            }
        }
        Command::CancelPair(path) => {
            if let Some(device) = state.devices.iter_mut().find(|d| d.path == path) {
                device.pairing = false;
            }
            if state
                .active_prompt
                .as_ref()
                .is_some_and(|prompt| prompt.device_path == path)
            {
                state.active_prompt = None;
            }
        }
        Command::Trust(path, trusted) => {
            if let Some(device) = state.devices.iter_mut().find(|d| d.path == path) {
                device.trusted = trusted;
            }
        }
        Command::Rename(path, alias) => {
            if let Some(device) = state.devices.iter_mut().find(|d| d.path == path) {
                device.alias = alias;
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
                    if let Some(device) = state.devices.iter_mut().find(|d| d.path == path) {
                        device.paired = true;
                    }
                }
            }
            state.active_prompt = None;
        }
        Command::Auth(_, _) | Command::Refresh => {}
    }
}

fn spawn_mock_backend(
    commands: Receiver<Command>,
    events: mpsc::Sender<Event>,
    repaint: egui::Context,
    mut state: CoreSnapshot,
) {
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
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn spawn_backend(
    commands: Receiver<Command>,
    events: mpsc::Sender<Event>,
    repaint: egui::Context,
    mock: Option<CoreSnapshot>,
    shutdown: Arc<AtomicBool>,
) {
    if let Some(state) = mock {
        spawn_mock_backend(commands, events, repaint, state);
        return;
    }
    thread::Builder::new()
        .name("lume-bluetooth-bluez".into())
        .spawn(move || {
            let mut core = loop {
                if shutdown.load(Ordering::Acquire) {
                    return;
                }
                match LibdbusTransport::connect() {
                    Ok(transport) => break BluetoothCore::new(transport, AgentConfig::default()),
                    Err(e) => {
                        let _ = events.send(Event::Error(e.message));
                        repaint.request_repaint();
                        thread::sleep(Duration::from_secs(2));
                    }
                }
            };
            core.register_client(CLIENT_ID);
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
                    let result = match command {
                        Command::Power(on) => core.set_powered(None, on, now_ms()).map(|_| ()),
                        Command::Discoverable(on) => {
                            core.set_discoverable(None, on, now_ms()).map(|_| ())
                        }
                        Command::SelectAdapter(path) => {
                            core.select_adapter(&path).map_err(|code| {
                                lume_bluetooth_core::CoreError {
                                    code,
                                    detail: "Could not select Bluetooth adapter".into(),
                                    target_path: Some(path),
                                    at_ms: now_ms(),
                                }
                            })
                        }
                        Command::Scan(true) => {
                            core.start_discovery(CLIENT_ID, None, now_ms(), Some(30_000))
                        }
                        Command::Scan(false) => core.stop_discovery(CLIENT_ID, now_ms()),
                        Command::Connect(path) => core.connect_device(&path, now_ms()).map(|_| ()),
                        Command::Disconnect(path) => {
                            core.disconnect_device(&path, now_ms()).map(|_| ())
                        }
                        Command::Pair(path) => {
                            core.pair_device(&path, CLIENT_ID, now_ms()).map(|_| ())
                        }
                        Command::CancelPair(path) => {
                            core.cancel_pairing(&path, now_ms()).map(|_| ())
                        }
                        Command::Trust(path, trust) => {
                            core.set_trusted(&path, trust, now_ms()).map(|_| ())
                        }
                        Command::Rename(path, name) => {
                            core.rename_device(&path, &name, now_ms()).map(|_| ())
                        }
                        Command::Forget(path) => core.remove_device(&path, now_ms()).map(|_| ()),
                        Command::Auth(id, reply) => core.submit_agent_reply(id, reply, now_ms()),
                        Command::Refresh => core.sync_from_bluez(now_ms()),
                    };
                    if let Err(err) = result {
                        let _ = events.send(Event::Error(err.detail));
                    }
                    if let Err(err) = core.sync_from_bluez(now_ms()) {
                        let _ = events.send(Event::Error(err.detail));
                    }
                    let snapshot = core.snapshot();
                    if snapshot != last {
                        last = snapshot.clone();
                        let _ = events.send(Event::Snapshot(snapshot));
                        repaint.request_repaint();
                    }
                }

                match core.poll_and_process(500, now_ms()) {
                    Ok(snapshot) => {
                        if snapshot != last {
                            last = snapshot.clone();
                            let _ = events.send(Event::Snapshot(snapshot));
                            repaint.request_repaint();
                        }
                    }
                    Err(err) => {
                        let _ = events.send(Event::Error(err.detail));
                        repaint.request_repaint();
                        thread::sleep(Duration::from_secs(1));
                        let mut recovered = false;
                        while !recovered && !shutdown.load(Ordering::Acquire) {
                            match LibdbusTransport::connect() {
                                Ok(transport) => {
                                    core = BluetoothCore::new(transport, AgentConfig::default());
                                    core.register_client(CLIENT_ID);
                                    match core.init(now_ms()) {
                                        Ok(snapshot) => {
                                            last = snapshot.clone();
                                            let _ = events.send(Event::Snapshot(snapshot));
                                            recovered = true;
                                        }
                                        Err(e) => {
                                            let _ = events.send(Event::Error(e.detail));
                                            thread::sleep(Duration::from_secs(1));
                                        }
                                    }
                                }
                                Err(e) => {
                                    let _ = events.send(Event::Error(e.message));
                                    thread::sleep(Duration::from_secs(2));
                                }
                            }
                        }
                        repaint.request_repaint();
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

struct App {
    snapshot: CoreSnapshot,
    events: Receiver<Event>,
    commands: SyncSender<Command>,
    language: Language,
    theme: Theme,
    error: Option<String>,
    search: String,
    rename: Option<(String, String)>,
    forget: Option<(String, String)>,
    pin: String,
    rename_value: String,
    shutdown: Arc<AtomicBool>,
}

impl Drop for App {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
    }
}

impl App {
    fn toggle(ui: &mut egui::Ui, on: bool, theme: &Theme, label: &str) -> egui::Response {
        let response = ui.add_sized(egui::vec2(40.0, 24.0), egui::Button::new("").frame(false));
        let rect = response.rect;
        let enabled = on ^ response.clicked();
        let track = if enabled { theme.accent } else { theme.hover };
        ui.painter().rect_filled(rect, 12.0, track);
        let radius = rect.height() * 0.5 - 3.0;
        let x = if enabled {
            rect.right() - radius - 3.0
        } else {
            rect.left() + radius + 3.0
        };
        ui.painter().circle_filled(
            egui::pos2(x, rect.center().y),
            radius,
            if enabled {
                theme.accent_foreground
            } else {
                theme.fg
            },
        );
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), on, label)
        });
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect.expand(3.0),
                14.0,
                egui::Stroke::new(1.0, theme.accent),
                egui::StrokeKind::Outside,
            );
        }
        response
    }

    fn send(&mut self, command: Command) {
        match self.commands.try_send(command) {
            Ok(()) => {
                self.error = None;
            }
            Err(TrySendError::Full(_)) => {
                self.error = Some(
                    self.language
                        .text(
                            "A fila Bluetooth está ocupada. Tente novamente.",
                            "Bluetooth is busy. Try again.",
                        )
                        .into(),
                )
            }
            Err(TrySendError::Disconnected(_)) => {
                self.error = Some(
                    self.language
                        .text(
                            "O serviço Bluetooth foi encerrado.",
                            "The Bluetooth service stopped.",
                        )
                        .into(),
                )
            }
        }
    }
    fn device_row(&mut self, ui: &mut egui::Ui, device: &lume_bluetooth_core::DeviceInfo) {
        let path = device.path.clone();
        let name = device.display_name().to_owned();
        let connected = device.connected;
        let paired = device.paired;
        let trusted = device.trusted;
        let battery = device.battery;
        let pairing = device.pairing;
        let pending_kind = self
            .snapshot
            .pending_ops
            .iter()
            .find(|operation| {
                operation.target_path == path
                    && matches!(
                        operation.phase,
                        OperationPhase::Requested | OperationPhase::Pending
                    )
            })
            .map(|operation| operation.kind);
        let busy = pending_kind.is_some();
        egui::Frame::new()
            .fill(if connected {
                self.theme.raised_surface()
            } else {
                self.theme.bg
            })
            .corner_radius(12)
            .inner_margin(egui::Margin::symmetric(12, 18))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (icon_rect, _) =
                        ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
                    ui.painter().rect_filled(icon_rect, 8.0, self.theme.hover);
                    draw_device_icon(ui.painter(), icon_rect, device.category, self.theme.accent);
                    let action_width = if pairing {
                        202.0
                    } else if connected {
                        74.0
                    } else {
                        144.0
                    };
                    let name_width = (ui.available_width() - action_width - 20.0).max(48.0);
                    let text_height = if connected && battery.is_some() {
                        56.0
                    } else {
                        40.0
                    };
                    ui.allocate_ui_with_layout(
                        egui::vec2(name_width, text_height),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_max_width(name_width);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&name).size(16.0).color(self.theme.fg),
                                )
                                .truncate(),
                            );
                            let mut secondary = if let Some(kind) = pending_kind {
                                match kind {
                                    OperationKind::Connect => {
                                        self.language.text("Conectando…", "Connecting…").to_owned()
                                    }
                                    OperationKind::Disconnect => self
                                        .language
                                        .text("Desconectando…", "Disconnecting…")
                                        .to_owned(),
                                    OperationKind::Pair => {
                                        self.language.text("Pareando…", "Pairing…").to_owned()
                                    }
                                    OperationKind::Remove => {
                                        self.language.text("Removendo…", "Removing…").to_owned()
                                    }
                                    OperationKind::Rename => {
                                        self.language.text("Renomeando…", "Renaming…").to_owned()
                                    }
                                    _ => self.language.text("Aguarde…", "Working…").to_owned(),
                                }
                            } else if connected {
                                self.language.text("Conectado", "Connected").to_owned()
                            } else if paired {
                                self.language
                                    .text("Desconectado", "Disconnected")
                                    .to_owned()
                            } else {
                                self.language
                                    .text("Disponível para parear", "Available to pair")
                                    .to_owned()
                            };
                            if pairing {
                                secondary.push_str(" · ");
                                secondary.push_str(self.language.text("pareando…", "pairing…"));
                            }
                            ui.label(egui::RichText::new(secondary).small().color(if connected {
                                self.theme.accent
                            } else {
                                self.theme.muted
                            }));
                            if connected {
                                if let Some(percent) = battery.filter(|value| *value <= 100) {
                                    let color = battery_color(&self.theme, percent);
                                    ui.horizontal(|ui| {
                                        let (rect, _) = ui.allocate_exact_size(
                                            egui::vec2(18.0, 11.0),
                                            egui::Sense::hover(),
                                        );
                                        draw_battery_icon(ui.painter(), rect, percent, color);
                                        ui.label(
                                            egui::RichText::new(format!("{percent}%"))
                                                .small()
                                                .color(color),
                                        )
                                        .on_hover_text(
                                            self.language.text("Nível de bateria", "Battery level"),
                                        );
                                    });
                                }
                            }
                        },
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.menu_button(self.language.text("Ações", "Actions"), |ui| {
                            if connected
                                && ui
                                    .button(self.language.text("Desconectar", "Disconnect"))
                                    .clicked()
                            {
                                self.send(Command::Disconnect(path.clone()));
                                ui.close();
                            }
                            if ui
                                .button(self.language.text("Renomear", "Rename"))
                                .clicked()
                            {
                                self.rename_value = name.clone();
                                self.rename = Some((path.clone(), name.clone()));
                                ui.close();
                            }
                            let trust_label = if trusted {
                                self.language.text("Remover confiança", "Untrust")
                            } else {
                                self.language.text("Confiar", "Trust")
                            };
                            if ui.button(trust_label).clicked() {
                                self.send(Command::Trust(path.clone(), !trusted));
                                ui.close();
                            }
                            if paired
                                && ui
                                    .button(
                                        self.language
                                            .text("Esquecer dispositivo…", "Forget device…"),
                                    )
                                    .clicked()
                            {
                                self.forget = Some((path.clone(), name.clone()));
                                ui.close();
                            }
                        });
                        if pairing || busy {
                            if ui
                                .add_enabled(
                                    pairing,
                                    egui::Button::new(if pairing {
                                        self.language.text("Cancelar pareamento", "Cancel pairing")
                                    } else {
                                        self.language.text("Aguarde…", "Working…")
                                    }),
                                )
                                .clicked()
                            {
                                self.send(Command::CancelPair(path.clone()));
                            }
                        } else if connected {
                            // Connected-device actions live in the compact details menu.
                        } else if paired {
                            if ui
                                .add_enabled(
                                    !busy,
                                    egui::Button::new(
                                        egui::RichText::new(
                                            self.language.text("Conectar", "Connect"),
                                        )
                                        .strong()
                                        .color(self.theme.accent_foreground),
                                    )
                                    .fill(self.theme.accent),
                                )
                                .clicked()
                            {
                                self.send(Command::Connect(path.clone()));
                            }
                        } else if ui
                            .add_enabled(
                                !busy,
                                egui::Button::new(
                                    egui::RichText::new(self.language.text("Parear", "Pair"))
                                        .strong()
                                        .color(self.theme.accent_foreground),
                                )
                                .fill(self.theme.accent),
                            )
                            .clicked()
                        {
                            self.send(Command::Pair(path.clone()));
                        }
                    });
                });
            });
        ui.add_space(6.0);
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Snapshot(s) => self.snapshot = s,
                Event::Error(e) => self.error = Some(e),
                Event::Theme(t) => self.theme = t,
                Event::Activate => ctx.send_viewport_cmd(egui::ViewportCommand::Focus),
            }
        }
        let t = self.theme.clone();
        let mut visuals = if t.light {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        visuals.panel_fill = t.bg;
        visuals.window_fill = t.bg;
        visuals.extreme_bg_color = t.surface;
        visuals.faint_bg_color = t.surface;
        visuals.widgets.inactive.bg_fill = t.surface;
        visuals.widgets.inactive.weak_bg_fill = t.surface;
        visuals.widgets.inactive.fg_stroke.color = t.fg;
        visuals.widgets.hovered.bg_fill = t.hover;
        visuals.widgets.hovered.fg_stroke.color = t.fg;
        visuals.widgets.active.bg_fill = t.accent;
        visuals.widgets.active.fg_stroke.color = t.accent_foreground;
        visuals.widgets.noninteractive.fg_stroke.color = t.fg;
        visuals.widgets.open.fg_stroke.color = t.fg;
        visuals.selection.bg_fill = t.accent;
        visuals.selection.stroke.color = t.accent_foreground;
        visuals.hyperlink_color = t.accent;
        visuals.override_text_color = Some(t.fg);
        visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(8);
        visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(8);
        ctx.set_visuals(visuals);

        // eframe's native surface can be transparent on some Wayland
        // compositors; paint the complete content region with the canonical
        // palette background so the settings window remains an opaque surface.
        ui.painter().rect_filled(ui.max_rect(), 0.0, t.bg);

        egui::Frame::new()
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
                ui.horizontal(|ui| {
                    let (logo, _) =
                        ui.allocate_exact_size(egui::vec2(20.0, 24.0), egui::Sense::hover());
                    draw_bluetooth_logo(ui.painter(), logo, t.accent);
                    ui.heading(
                        egui::RichText::new(self.language.text("Bluetooth", "Bluetooth"))
                            .color(t.fg),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let adapter = self.snapshot.active_adapter().cloned();
                        ui.menu_button(self.language.text("Opções", "Options"), |ui| {
                            if ui
                                .button(self.language.text("Atualizar", "Refresh"))
                                .clicked()
                            {
                                self.send(Command::Refresh);
                                ui.close();
                            }
                            if let Some(adapter) = &adapter {
                                let mut discoverable = adapter.discoverable;
                                if ui
                                    .add_enabled(
                                        adapter.powered,
                                        egui::Checkbox::new(
                                            &mut discoverable,
                                            self.language.text(
                                                "Visível para dispositivos próximos",
                                                "Visible to nearby devices",
                                            ),
                                        ),
                                    )
                                    .changed()
                                {
                                    self.send(Command::Discoverable(discoverable));
                                }
                            }
                        });
                        if self.snapshot.adapters.len() > 1 {
                            let current = self
                                .snapshot
                                .active_adapter()
                                .map(|a| a.alias.as_str())
                                .unwrap_or("");
                            let active_path = self.snapshot.active_adapter_path.clone();
                            let adapters = self.snapshot.adapters.clone();
                            egui::ComboBox::from_id_salt("adapter")
                                .selected_text(current)
                                .show_ui(ui, |ui| {
                                    for a in &adapters {
                                        if ui
                                            .selectable_label(
                                                active_path.as_deref() == Some(&a.path),
                                                &a.alias,
                                            )
                                            .clicked()
                                        {
                                            self.send(Command::SelectAdapter(a.path.clone()));
                                        }
                                    }
                                });
                        }
                    });
                });
                if !self.snapshot.bluez_available {
                    ui.colored_label(
                        t.muted,
                        self.language
                            .text("Aguardando BlueZ…", "Waiting for BlueZ…"),
                    );
                }
                let active_adapter = self.snapshot.active_adapter().cloned();
                if let Some(adapter) = &active_adapter {
                    egui::Frame::new()
                        .fill(t.raised_surface())
                        .corner_radius(11)
                        .inner_margin(egui::Margin::symmetric(12, 14))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        egui::RichText::new(if adapter.powered {
                                            self.language.text("Ligado", "On")
                                        } else {
                                            self.language.text("Desligado", "Off")
                                        })
                                        .color(t.fg),
                                    );
                                    let visible_label = if adapter.discoverable {
                                        self.language.text(
                                            "Visível para dispositivos próximos",
                                            "Visible to nearby devices",
                                        )
                                    } else {
                                        self.language.text(
                                            "Não visível para outros dispositivos",
                                            "Not visible to other devices",
                                        )
                                    };
                                    ui.label(
                                        egui::RichText::new(visible_label).small().color(t.muted),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let toggle = Self::toggle(
                                            ui,
                                            adapter.powered,
                                            &t,
                                            if adapter.powered {
                                                self.language
                                                    .text("Bluetooth ligado", "Bluetooth on")
                                            } else {
                                                self.language
                                                    .text("Bluetooth desligado", "Bluetooth off")
                                            },
                                        )
                                        .on_hover_text(if adapter.powered {
                                            self.language
                                                .text("Desligar Bluetooth", "Turn Bluetooth off")
                                        } else {
                                            self.language
                                                .text("Ligar Bluetooth", "Turn Bluetooth on")
                                        });
                                        if toggle.clicked() {
                                            self.send(Command::Power(!adapter.powered));
                                        }
                                    },
                                );
                            });
                        });
                }
                if !self.snapshot.bluez_available {
                    ui.colored_label(
                        t.error,
                        self.language
                            .text("Aguardando BlueZ…", "Waiting for BlueZ…"),
                    );
                } else if active_adapter.is_none() {
                    ui.colored_label(
                        t.muted,
                        self.language.text(
                            "Nenhum adaptador Bluetooth encontrado.",
                            "No Bluetooth adapter found.",
                        ),
                    );
                }
                if let Some(err) = &self.error {
                    ui.colored_label(t.error, err);
                }
                if let Some(err) = self.snapshot.errors.last() {
                    ui.colored_label(t.error, &err.detail);
                }
                ui.add_space(3.0);
                let list_height = (ui.available_height() - 62.0).max(80.0);
                egui::ScrollArea::vertical()
                    .max_height(list_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let active = self.snapshot.active_adapter_path.as_deref();
                        let query = self.search.to_lowercase();
                        let available: Vec<_> = self
                            .snapshot
                            .devices
                            .iter()
                            .filter(|d| active == Some(d.adapter_path.as_str()))
                            .cloned()
                            .collect();
                        let devices: Vec<_> = available
                            .iter()
                            .filter(|d| {
                                query.is_empty()
                                    || d.display_name().to_lowercase().contains(&query)
                                    || d.address.to_lowercase().contains(&query)
                            })
                            .cloned()
                            .collect();
                        let connected = devices
                            .iter()
                            .filter(|d| d.connected)
                            .cloned()
                            .collect::<Vec<_>>();
                        let paired = devices
                            .iter()
                            .filter(|d| d.paired && !d.connected)
                            .cloned()
                            .collect::<Vec<_>>();
                        let nearby = devices
                            .iter()
                            .filter(|d| !d.paired && !d.connected)
                            .cloned()
                            .collect::<Vec<_>>();
                        for (label, group) in [
                            (self.language.text("Conectados", "Connected"), connected),
                            (self.language.text("Pareados", "Paired"), paired),
                            (
                                self.language
                                    .text("Dispositivos próximos", "Nearby devices"),
                                nearby,
                            ),
                        ] {
                            let nearby_section = label
                                == self
                                    .language
                                    .text("Dispositivos próximos", "Nearby devices");
                            let group_empty = group.is_empty();
                            if group.is_empty() && !nearby_section {
                                continue;
                            }
                            ui.add_space(12.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(label)
                                        .size(12.0)
                                        .color(t.muted)
                                        .strong(),
                                );
                                if nearby_section {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if !self.search.is_empty()
                                                && ui.small_button("×").clicked()
                                            {
                                                self.search.clear();
                                            }
                                            ui.add(
                                                egui::TextEdit::singleline(&mut self.search)
                                                    .hint_text(self.language.text(
                                                        "Pesquisar dispositivos",
                                                        "Search devices",
                                                    ))
                                                    .desired_width(150.0)
                                                    .margin(egui::Margin::symmetric(6, 4)),
                                            );
                                            if self.snapshot.scan_active {
                                                ui.label(
                                                    egui::RichText::new(
                                                        self.language
                                                            .text("Buscando…", "Scanning…"),
                                                    )
                                                    .small()
                                                    .color(t.accent),
                                                );
                                            }
                                        },
                                    );
                                } else if label == self.language.text("Conectados", "Connected") {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "{} {}",
                                                    group.len(),
                                                    self.language
                                                        .text("dispositivo(s)", "device(s)")
                                                ))
                                                .small()
                                                .color(t.muted),
                                            );
                                        },
                                    );
                                }
                            });
                            for device in &group {
                                self.device_row(ui, device);
                            }
                            if nearby_section && group_empty {
                                if !self.search.is_empty() && devices.is_empty() {
                                    ui.horizontal(|ui| {
                                        ui.label(self.language.text(
                                            "Nenhum dispositivo corresponde à busca.",
                                            "No devices match this search.",
                                        ));
                                        if ui
                                            .small_button(self.language.text("Limpar", "Clear"))
                                            .clicked()
                                        {
                                            self.search.clear();
                                        }
                                    });
                                } else if !self.snapshot.bluez_available {
                                    ui.colored_label(
                                        t.muted,
                                        self.language.text(
                                            "O Bluetooth está indisponível no momento.",
                                            "Bluetooth is currently unavailable.",
                                        ),
                                    );
                                } else if active_adapter.is_none() {
                                    ui.colored_label(
                                        t.muted,
                                        self.language.text(
                                            "Conecte um adaptador Bluetooth para começar.",
                                            "Connect a Bluetooth adapter to get started.",
                                        ),
                                    );
                                } else if !active_adapter
                                    .as_ref()
                                    .is_some_and(|adapter| adapter.powered)
                                {
                                    ui.colored_label(
                                        t.muted,
                                        self.language.text(
                                            "Ative o Bluetooth para procurar dispositivos.",
                                            "Turn on Bluetooth to find devices.",
                                        ),
                                    );
                                } else if self.snapshot.scan_active {
                                    ui.colored_label(
                                        t.muted,
                                        self.language.text(
                                            "Nenhum dispositivo encontrado ainda.",
                                            "No devices found yet.",
                                        ),
                                    );
                                } else {
                                    ui.colored_label(
                                        t.muted,
                                        self.language.text(
                                            "Nenhum dispositivo próximo encontrado.",
                                            "No nearby devices found.",
                                        ),
                                    );
                                }
                            }
                            if label == self.language.text("Pareados", "Paired") {
                                ui.separator();
                            }
                        }
                    });
                let scanning = self.snapshot.scan_active && self.snapshot.scan_owned_by_lume;
                let can_scan = scanning || active_adapter.as_ref().is_some_and(|a| a.powered);
                let action = egui::Button::new(if scanning {
                    self.language.text("Parar descoberta", "Stop discovery")
                } else {
                    self.language.text("Buscar dispositivos", "Find devices")
                })
                .fill(t.bg)
                .stroke(egui::Stroke::new(1.0, t.border))
                .corner_radius(12);
                let action = ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), 50.0),
                    egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                    |ui| ui.add_enabled(can_scan, action),
                );
                if action.inner.clicked() {
                    self.send(Command::Scan(!scanning));
                }
            });

        if let Some((path, name)) = self.rename.clone() {
            let mut open = true;
            let mut save = false;
            let mut cancel = false;
            egui::Window::new(self.language.text("Renomear dispositivo", "Rename device"))
                .open(&mut open)
                .collapsible(false)
                .show(&ctx, |ui| {
                    ui.label(&name);
                    ui.text_edit_singleline(&mut self.rename_value);
                    ui.horizontal(|ui| {
                        if ui
                            .button(self.language.text("Cancelar", "Cancel"))
                            .clicked()
                        {
                            cancel = true;
                        }
                        if ui.button(self.language.text("Salvar", "Save")).clicked() {
                            save = true;
                        }
                    });
                });
            if cancel {
                open = false;
            }
            if save {
                self.send(Command::Rename(path, self.rename_value.clone()));
                open = false;
            }
            if !open {
                self.rename = None;
            }
        }
        if let Some((path, name)) = self.forget.clone() {
            let mut open = true;
            let mut confirm = false;
            egui::Window::new(self.language.text("Esquecer dispositivo", "Forget device"))
                .open(&mut open)
                .show(&ctx, |ui| {
                    ui.label(
                        self.language
                            .text("Remover o pareamento de", "Remove pairing for"),
                    );
                    ui.label(egui::RichText::new(name).strong());
                    if ui
                        .button(self.language.text("Esquecer", "Forget"))
                        .clicked()
                    {
                        confirm = true;
                    }
                });
            if confirm {
                self.send(Command::Forget(path));
                open = false;
            }
            if !open {
                self.forget = None;
            }
        }
        if let Some(prompt) = self.snapshot.active_prompt.clone() {
            let mut open = true;
            egui::Window::new(
                self.language
                    .text("Confirmação Bluetooth", "Bluetooth confirmation"),
            )
            .open(&mut open)
            .collapsible(false)
            .show(&ctx, |ui| {
                ui.label(format!(
                    "{} · {}",
                    prompt.device_name, prompt.device_address
                ));
                match prompt.auth {
                    AuthRequestKind::RequestPinCode => {
                        ui.label(self.language.text(
                            "Digite o PIN solicitado pelo dispositivo.",
                            "Enter the PIN requested by the device.",
                        ));
                        ui.add(egui::TextEdit::singleline(&mut self.pin).password(true));
                        if ui
                            .button(self.language.text("Confirmar", "Confirm"))
                            .clicked()
                        {
                            let pin = std::mem::take(&mut self.pin);
                            self.send(Command::Auth(prompt.request_id, AgentReply::PinCode(pin)));
                        }
                    }
                    AuthRequestKind::RequestPasskey => {
                        ui.label(
                            self.language
                                .text("Digite a chave numérica.", "Enter the passkey."),
                        );
                        ui.add(egui::TextEdit::singleline(&mut self.pin).password(true));
                        if ui
                            .button(self.language.text("Confirmar", "Confirm"))
                            .clicked()
                        {
                            if let Ok(n) = self.pin.parse::<u32>() {
                                self.send(Command::Auth(prompt.request_id, AgentReply::Passkey(n)));
                                self.pin.clear();
                            }
                        }
                    }
                    AuthRequestKind::RequestConfirmation { passkey } => {
                        ui.label(format!(
                            "{}: {passkey:06}",
                            self.language.text(
                                "Confirme se o código corresponde",
                                "Confirm the code matches"
                            )
                        ));
                        ui.horizontal(|ui| {
                            if ui
                                .button(self.language.text("Confirmar", "Confirm"))
                                .clicked()
                            {
                                self.send(Command::Auth(prompt.request_id, AgentReply::Accept));
                            }
                            if ui.button(self.language.text("Recusar", "Reject")).clicked() {
                                self.send(Command::Auth(prompt.request_id, AgentReply::Reject));
                            }
                        });
                    }
                    AuthRequestKind::DisplayPinCode { ref pincode } => {
                        ui.label(format!("PIN: {pincode}"));
                        if ui.button(self.language.text("Entendi", "OK")).clicked() {
                            self.send(Command::Auth(prompt.request_id, AgentReply::Accept));
                        }
                    }
                    AuthRequestKind::DisplayPasskey { passkey, .. } => {
                        ui.label(format!("Código: {passkey:06}"));
                        if ui.button(self.language.text("Entendi", "OK")).clicked() {
                            self.send(Command::Auth(prompt.request_id, AgentReply::Accept));
                        }
                    }
                    _ => {
                        ui.label(self.language.text(
                            "Autorizar solicitação do dispositivo?",
                            "Authorize this device request?",
                        ));
                        if ui
                            .button(self.language.text("Autorizar", "Authorize"))
                            .clicked()
                        {
                            self.send(Command::Auth(prompt.request_id, AgentReply::Accept));
                        }
                    }
                }
                if ui
                    .button(self.language.text("Cancelar pareamento", "Cancel pairing"))
                    .clicked()
                {
                    self.send(Command::Auth(prompt.request_id, AgentReply::Cancel));
                }
            });
            if !open {
                self.send(Command::Auth(prompt.request_id, AgentReply::Cancel));
            }
        }
    }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let scenario = args
        .iter()
        .find_map(|arg| arg.strip_prefix("--mock-state=").map(str::to_owned));
    let mock = args.iter().any(|arg| arg == "--mock") || scenario.is_some();
    let mock_state = mock.then(|| mock_snapshot_for(scenario.as_deref()));
    let activation = prepare_activation(mock);
    if matches!(&activation, Activation::AlreadyRunning) {
        return Ok(());
    }
    let (command_tx, command_rx) = mpsc::sync_channel(32);
    let (event_tx, event_rx) = mpsc::channel();
    let shutdown = Arc::new(AtomicBool::new(false));
    let language = Language::current();
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(language.text("Bluetooth — Lume Shell", "Bluetooth — Lume Shell"))
            .with_inner_size([440.0, 580.0])
            .with_min_inner_size([380.0, 380.0]),
        ..Default::default()
    };
    eframe::run_native(
        "lume-bluetooth",
        native,
        Box::new(move |cc| {
            configure_fonts(&cc.egui_ctx);
            cc.egui_ctx.style_mut_of(egui::Theme::Dark, |style| {
                style
                    .text_styles
                    .insert(egui::TextStyle::Body, egui::FontId::proportional(16.0));
                style
                    .text_styles
                    .insert(egui::TextStyle::Button, egui::FontId::proportional(14.0));
                style
                    .text_styles
                    .insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
                style
                    .text_styles
                    .insert(egui::TextStyle::Heading, egui::FontId::proportional(20.0));
                style.spacing.button_padding = egui::vec2(9.0, 8.0);
            });
            if let Activation::Listener(listener, path, device, inode) = activation {
                serve_activation(
                    listener,
                    path,
                    device,
                    inode,
                    event_tx.clone(),
                    cc.egui_ctx.clone(),
                    shutdown.clone(),
                );
            }
            spawn_backend(
                command_rx,
                event_tx.clone(),
                cc.egui_ctx.clone(),
                mock_state,
                shutdown.clone(),
            );
            let theme = read_theme(&palette_path());
            Ok(Box::new(App {
                snapshot: empty_snapshot(),
                events: event_rx,
                commands: command_tx,
                language,
                theme,
                error: None,
                search: String::new(),
                rename: None,
                forget: None,
                pin: String::new(),
                rename_value: String::new(),
                shutdown,
            }))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_canonical_palette_colors() {
        let path = std::env::temp_dir().join(format!("lume-bt-palette-{}", std::process::id()));
        std::fs::write(&path, r##"{"colors":{"backgroundOpaque":"#f0f0f0","surface":"#202020","surfaceContainer":"#292929","surfaceHover":"#303030","foreground":"#eeeeee","textMuted":"#bbbbbb","primary":"#ffcc00","onPrimary":"#111111","green":"#00dd00","yellow":"#dddd00","red":"#dd0000","error":"#ee0000","border":"#555555"}}"##).unwrap();
        let theme = read_theme(&path);
        let _ = std::fs::remove_file(path);
        assert_eq!(theme.bg, c("#f0f0f0"));
        assert_eq!(theme.surface, c("#292929"));
        assert_eq!(theme.accent, c("#ffcc00"));
        assert_eq!(theme.fg, c("#eeeeee"));
        assert_eq!(theme.accent_foreground, c("#111111"));
        assert!(theme.light);
    }

    #[test]
    fn malformed_or_missing_palette_uses_semantic_fallback() {
        let path = std::env::temp_dir().join(format!("lume-bt-missing-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        assert_eq!(read_theme(&path), Theme::default());
    }

    #[test]
    fn mock_activation_uses_a_separate_endpoint_from_the_real_window() {
        let runtime = std::path::Path::new("/run/user/1000");
        let real = activation_path_in(runtime, false);
        let mock = activation_path_in(runtime, true);
        assert_eq!(real.file_name().unwrap(), "lume-bluetooth.sock");
        assert_eq!(mock.file_name().unwrap(), "lume-bluetooth-mock.sock");
        assert_ne!(real, mock);
    }

    #[test]
    fn mock_visual_states_cover_disabled_empty_missing_adapter_and_low_battery() {
        assert!(!mock_snapshot_for(Some("disabled")).adapters[0].powered);
        let empty = mock_snapshot_for(Some("empty"));
        assert!(empty.devices.is_empty());
        assert!(mock_snapshot_for(Some("no-adapter"))
            .active_adapter()
            .is_none());
        let low = mock_snapshot_for(Some("low-battery"));
        assert_eq!(
            low.devices.iter().find(|d| d.connected).unwrap().battery,
            Some(15)
        );
    }

    #[test]
    fn battery_thresholds_follow_theme_semantics_and_keep_zero_red() {
        let theme = Theme::default();
        assert_eq!(battery_color(&theme, 36), theme.green);
        assert_eq!(battery_color(&theme, 35), theme.yellow);
        assert_eq!(battery_color(&theme, 16), theme.yellow);
        assert_eq!(battery_color(&theme, 15), theme.red);
        assert_eq!(battery_color(&theme, 0), theme.red);
    }

    #[test]
    fn snapshot_starts_in_unavailable_state_until_backend_loads() {
        let state = empty_snapshot();
        assert!(!state.bluez_available);
        assert!(state.adapters.is_empty());
        assert!(state.devices.is_empty());
    }

    #[test]
    fn mock_pairing_requires_confirmation_and_never_trusts_implicitly() {
        let mut state = mock_snapshot();
        let path = "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_03".to_owned();
        apply_mock_command(&mut state, Command::Pair(path.clone()));
        let prompt = state.active_prompt.as_ref().unwrap();
        assert_eq!(prompt.device_path, path);
        assert!(matches!(
            prompt.auth,
            AuthRequestKind::RequestConfirmation { passkey: 553_221 }
        ));
        let device = state.devices.iter().find(|d| d.path == path).unwrap();
        assert!(!device.paired);
        assert!(!device.trusted);
        assert!(!device.connected);

        apply_mock_command(&mut state, Command::Auth(1, AgentReply::Accept));
        let device = state.devices.iter().find(|d| d.path == path).unwrap();
        assert!(device.paired);
        assert!(!device.trusted);
        assert!(!device.connected);
    }

    #[test]
    fn mock_connect_keeps_trust_separate_and_forget_removes_device() {
        let mut state = mock_snapshot();
        let path = "/org/bluez/hci0/dev_AA_BB_CC_DD_EE_02".to_owned();
        apply_mock_command(&mut state, Command::Connect(path.clone()));
        let device = state.devices.iter().find(|d| d.path == path).unwrap();
        assert!(device.connected);
        assert!(!device.trusted);
        apply_mock_command(&mut state, Command::Forget(path.clone()));
        assert!(!state.devices.iter().any(|d| d.path == path));
    }

    #[test]
    fn mock_cancel_pairing_clears_pending_prompt() {
        let mut state = mock_snapshot();
        let path = state.devices[2].path.clone();
        apply_mock_command(&mut state, Command::Pair(path.clone()));
        assert!(state.active_prompt.is_some());
        apply_mock_command(&mut state, Command::CancelPair(path));
        assert!(state.active_prompt.is_none());
        assert!(!state.devices[2].pairing);
    }
}
