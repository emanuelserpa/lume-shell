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
struct FunctionalAccents {
    navigation: egui::Color32,
    media: egui::Color32,
    notifications: egui::Color32,
    clock: egui::Color32,
    power: egui::Color32,
    network: egui::Color32,
}

#[derive(Clone, Debug, PartialEq)]
struct Theme {
    light: bool,
    bg: egui::Color32,
    surface: egui::Color32,
    hover: egui::Color32,
    active_surface: egui::Color32,
    fg: egui::Color32,
    muted: egui::Color32,
    accent: egui::Color32,
    accent_foreground: egui::Color32,
    green: egui::Color32,
    yellow: egui::Color32,
    red: egui::Color32,
    error: egui::Color32,
    border: egui::Color32,
    border_strong: egui::Color32,
    functional_accents: Option<FunctionalAccents>,
}

impl Default for Theme {
    fn default() -> Self {
        // Fallback follows Lume Original Dark (canonical default in scripts/theme_catalog.py).
        Self {
            light: false,
            bg: c("#10131C"),
            surface: c("#171C29"),
            hover: c("#202638"),
            active_surface: c("#1C4854"),
            fg: c("#E6EDF7"),
            muted: c("#8996AF"),
            accent: c("#36D9E7"),
            accent_foreground: c("#10131C"),
            green: c("#8CE99A"),
            yellow: c("#FFC857"),
            red: c("#FF5470"),
            error: c("#FF5470"),
            border: c("#262E42"),
            border_strong: c("#343D54"),
            functional_accents: Some(FunctionalAccents {
                navigation: c("#36D9E7"),
                media: c("#BD93F9"),
                notifications: c("#FF6B9D"),
                clock: c("#FFC857"),
                power: c("#8CE99A"),
                network: c("#6C9EFF"),
            }),
        }
    }
}

impl Theme {
    fn raised_surface(&self) -> egui::Color32 {
        self.surface
    }

    fn category_icon_color(&self, category: DeviceCategory, connected: bool) -> egui::Color32 {
        if let Some(accents) = &self.functional_accents {
            let base = match category {
                DeviceCategory::AudioHeadphones | DeviceCategory::AudioSpeaker => accents.media,
                DeviceCategory::InputMouse => accents.navigation,
                DeviceCategory::InputKeyboard => accents.clock,
                DeviceCategory::InputGamepad => accents.power,
                DeviceCategory::Phone | DeviceCategory::Wearable => accents.notifications,
                DeviceCategory::Computer | DeviceCategory::Other => accents.network,
            };
            if connected {
                base
            } else {
                blend_color(self.muted, base, 0.55)
            }
        } else if connected {
            self.accent
        } else {
            self.muted
        }
    }
}

fn c(hex: &str) -> egui::Color32 {
    egui::Color32::from_hex(hex).unwrap_or(egui::Color32::GRAY)
}

fn with_alpha(color: egui::Color32, alpha: f32) -> egui::Color32 {
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    egui::Color32::from_rgba_unmultiplied(r, g, b, a)
}

fn blend_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let [ar, ag, ab, _] = a.to_srgba_unmultiplied();
    let [br, bg, bb, _] = b.to_srgba_unmultiplied();
    let mix = |x: u8, y: u8| -> u8 {
        ((1.0 - t) * f32::from(x) + t * f32::from(y))
            .round()
            .clamp(0.0, 255.0) as u8
    };
    egui::Color32::from_rgb(mix(ar, br), mix(ag, bg), mix(ab, bb))
}

fn relative_luminance(color: egui::Color32) -> f32 {
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    let lin = |channel: u8| -> f32 {
        let s = f32::from(channel) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

fn readable_on(bg: egui::Color32) -> egui::Color32 {
    if relative_luminance(bg) > 0.36 {
        c("#10131C")
    } else {
        c("#FFFFFF")
    }
}

fn semibold_family() -> egui::FontFamily {
    egui::FontFamily::Name("semibold".into())
}

fn draw_line(painter: &egui::Painter, a: egui::Pos2, b: egui::Pos2, color: egui::Color32) {
    painter.line_segment([a, b], egui::Stroke::new(1.7, color));
}

fn draw_bluetooth_logo(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let point = |x: f32, y: f32| {
        egui::pos2(
            rect.left() + x * rect.width(),
            rect.top() + y * rect.height(),
        )
    };
    draw_line(painter, point(0.5, 0.06), point(0.5, 0.94), color);
    draw_line(painter, point(0.5, 0.06), point(0.92, 0.31), color);
    draw_line(painter, point(0.92, 0.31), point(0.14, 0.79), color);
    draw_line(painter, point(0.5, 0.94), point(0.92, 0.69), color);
    draw_line(painter, point(0.92, 0.69), point(0.14, 0.21), color);
}

fn draw_search_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let center = egui::pos2(
        rect.left() + rect.width() * 0.44,
        rect.top() + rect.height() * 0.44,
    );
    let radius = rect.width().min(rect.height()) * 0.27;
    painter.circle_stroke(center, radius, egui::Stroke::new(1.6, color));
    let offset = radius * 0.72;
    draw_line(
        painter,
        egui::pos2(center.x + offset, center.y + offset),
        egui::pos2(
            rect.left() + rect.width() * 0.84,
            rect.top() + rect.height() * 0.84,
        ),
        color,
    );
}

fn draw_dots_icon(painter: &egui::Painter, rect: egui::Rect, vertical: bool, color: egui::Color32) {
    for idx in [-1.0_f32, 0.0, 1.0] {
        let pos = if vertical {
            egui::pos2(rect.center().x, rect.center().y + idx * 4.5)
        } else {
            egui::pos2(rect.center().x + idx * 4.5, rect.center().y)
        };
        painter.circle_filled(pos, 1.4, color);
    }
}

fn draw_spinner(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    time_secs: f64,
    color: egui::Color32,
) {
    let base_angle = (time_secs * 5.0) as f32;
    let segments = 12;
    let arc = std::f32::consts::TAU * 0.72;
    let points: Vec<egui::Pos2> = (0..=segments)
        .map(|i| {
            let frac = i as f32 / segments as f32;
            let a = base_angle + frac * arc;
            egui::pos2(center.x + a.cos() * radius, center.y + a.sin() * radius)
        })
        .collect();
    painter.add(egui::Shape::line(points, egui::Stroke::new(1.7, color)));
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
    let outline = egui::Stroke::new(1.65, color);
    match category {
        DeviceCategory::InputMouse => {
            let body = egui::Rect::from_min_max(p(0.27, 0.12), p(0.73, 0.88));
            painter.rect_stroke(body, 7.0, outline, egui::StrokeKind::Inside);
            draw_line(painter, p(0.5, 0.25), p(0.5, 0.42), color);
        }
        DeviceCategory::InputKeyboard => {
            let body = egui::Rect::from_min_max(p(0.10, 0.24), p(0.90, 0.76));
            painter.rect_stroke(body, 3.5, outline, egui::StrokeKind::Inside);
            for y in [0.42, 0.58] {
                for x in [0.25, 0.42, 0.58, 0.75] {
                    painter.circle_filled(p(x, y), 1.0, color);
                }
            }
        }
        DeviceCategory::AudioHeadphones | DeviceCategory::AudioSpeaker => {
            painter.add(egui::Shape::line(
                vec![
                    p(0.16, 0.58),
                    p(0.18, 0.37),
                    p(0.29, 0.22),
                    p(0.5, 0.15),
                    p(0.71, 0.22),
                    p(0.82, 0.37),
                    p(0.84, 0.58),
                ],
                outline,
            ));
            painter.rect_stroke(
                egui::Rect::from_min_max(p(0.14, 0.48), p(0.32, 0.82)),
                3.0,
                outline,
                egui::StrokeKind::Inside,
            );
            painter.rect_stroke(
                egui::Rect::from_min_max(p(0.68, 0.48), p(0.86, 0.82)),
                3.0,
                outline,
                egui::StrokeKind::Inside,
            );
        }
        DeviceCategory::InputGamepad => {
            let body = egui::Rect::from_min_max(p(0.08, 0.26), p(0.92, 0.74));
            painter.rect_stroke(body, 8.0, outline, egui::StrokeKind::Inside);
            draw_line(painter, p(0.24, 0.5), p(0.42, 0.5), color);
            draw_line(painter, p(0.33, 0.39), p(0.33, 0.61), color);
            painter.circle_filled(p(0.66, 0.44), 1.7, color);
            painter.circle_filled(p(0.76, 0.56), 1.7, color);
        }
        DeviceCategory::Phone | DeviceCategory::Wearable => {
            let body = egui::Rect::from_min_max(p(0.27, 0.10), p(0.73, 0.90));
            painter.rect_stroke(body, 4.0, outline, egui::StrokeKind::Inside);
            draw_line(painter, p(0.42, 0.22), p(0.58, 0.22), color);
            painter.circle_filled(p(0.5, 0.79), 1.3, color);
        }
        DeviceCategory::Computer => {
            let screen = egui::Rect::from_min_max(p(0.12, 0.16), p(0.88, 0.68));
            painter.rect_stroke(screen, 3.5, outline, egui::StrokeKind::Inside);
            draw_line(painter, p(0.5, 0.68), p(0.5, 0.83), color);
            draw_line(painter, p(0.32, 0.84), p(0.68, 0.84), color);
        }
        DeviceCategory::Other => draw_bluetooth_logo(painter, rect.shrink(3.0), color),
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
    let mut regular_names = Vec::new();
    for (id, path) in [
        (
            "lume-adwaita-sans",
            "/usr/share/fonts/Adwaita/AdwaitaSans-Regular.ttf",
        ),
        (
            "lume-noto-sans",
            "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        ),
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(id.into(), Arc::new(egui::FontData::from_owned(bytes)));
            regular_names.push(id.to_owned());
        }
    }
    if !regular_names.is_empty() {
        let prop = fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default();
        for name in regular_names.iter().rev() {
            prop.insert(0, name.clone());
        }
    }

    let mut semibold_names = Vec::new();
    for (id, path) in [
        (
            "lume-noto-medium",
            "/usr/share/fonts/noto/NotoSans-Medium.ttf",
        ),
        ("lume-noto-bold", "/usr/share/fonts/noto/NotoSans-Bold.ttf"),
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(id.into(), Arc::new(egui::FontData::from_owned(bytes)));
            semibold_names.push(id.to_owned());
        }
    }
    let fallback_prop = fonts
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut semibold_family = semibold_names;
    for name in fallback_prop {
        if !semibold_family.contains(&name) {
            semibold_family.push(name);
        }
    }
    fonts
        .families
        .insert(egui::FontFamily::Name("semibold".into()), semibold_family);
    ctx.set_fonts(fonts);
}

fn configure_theme_styles(ctx: &egui::Context) {
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        ctx.style_mut_of(theme, |style| {
            style
                .text_styles
                .insert(egui::TextStyle::Body, egui::FontId::proportional(14.5));
            style
                .text_styles
                .insert(egui::TextStyle::Button, egui::FontId::proportional(13.0));
            style
                .text_styles
                .insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
            style.text_styles.insert(
                egui::TextStyle::Heading,
                egui::FontId::new(18.0, semibold_family()),
            );
            style.spacing.button_padding = egui::vec2(10.0, 6.0);
        });
    }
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
    let has_key = |key: &str| colors.get(key).and_then(Value::as_str).is_some();
    let d = Theme::default();
    let bg = get("backgroundOpaque", d.bg);
    let [r, g, b, _] = bg.to_srgba_unmultiplied();
    let luminance = 0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b);
    let light = luminance > 145.0;

    let surface = if has_key("surfaceContainerLow") {
        get("surfaceContainerLow", d.surface)
    } else if has_key("surface") {
        get("surface", d.surface)
    } else if has_key("surfaceContainer") {
        get("surfaceContainer", d.surface)
    } else {
        get("surfaceElevated", d.surface)
    };
    let hover = if has_key("surfaceContainer") {
        get("surfaceContainer", d.hover)
    } else if has_key("surfaceHover") {
        get("surfaceHover", d.hover)
    } else {
        get("surfaceElevated", d.hover)
    };
    let fg = get(
        "onSurface",
        get("surfaceForeground", get("foreground", d.fg)),
    );
    let muted = get(
        "onSurfaceVariant",
        get("textMuted", get("offWhite", d.muted)),
    );
    let accent = get("primary", get("accent", d.accent));
    let accent_foreground = if has_key("onPrimary") {
        get("onPrimary", readable_on(accent))
    } else if has_key("primaryForeground") {
        get("primaryForeground", readable_on(accent))
    } else {
        readable_on(accent)
    };
    let active_surface = if has_key("primaryContainer") {
        get("primaryContainer", blend_color(surface, accent, 0.14))
    } else if has_key("accentMuted") {
        get("accentMuted", blend_color(surface, accent, 0.14))
    } else {
        blend_color(surface, accent, 0.14)
    };
    let border_strong = get("outline", get("border", d.border_strong));
    let border = if has_key("outlineVariant") {
        get("outlineVariant", d.border)
    } else if has_key("borderSubtle") {
        get("borderSubtle", d.border)
    } else {
        blend_color(surface, border_strong, 0.55)
    };

    let functional_accents = root
        .get("functionalAccents")
        .and_then(Value::as_object)
        .filter(|obj| !obj.is_empty())
        .map(|obj| {
            let fa = |key: &str, fallback: egui::Color32| {
                obj.get(key)
                    .and_then(Value::as_str)
                    .map(c)
                    .unwrap_or(fallback)
            };
            FunctionalAccents {
                navigation: fa("navigation", accent),
                media: fa("media", accent),
                notifications: fa("notifications", accent),
                clock: fa("clock", accent),
                power: fa("power", accent),
                network: fa("network", accent),
            }
        });

    Theme {
        light,
        bg,
        surface,
        hover,
        active_surface,
        fg,
        muted,
        accent,
        accent_foreground,
        green: get("green", d.green),
        yellow: get("yellow", d.yellow),
        red: get("red", d.red),
        error: get("error", get("red", d.error)),
        border,
        border_strong,
        functional_accents,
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
    search_open: bool,
    focus_search: bool,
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
        let response = ui.add_sized(egui::vec2(40.0, 22.0), egui::Button::new("").frame(false));
        let rect = response.rect;
        let enabled = on ^ response.clicked();
        let track = if enabled { theme.accent } else { theme.hover };
        ui.painter().rect_filled(rect, 11.0, track);
        if !enabled {
            ui.painter().rect_stroke(
                rect,
                11.0,
                egui::Stroke::new(1.0, theme.border),
                egui::StrokeKind::Inside,
            );
        }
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
                13.0,
                egui::Stroke::new(1.0, theme.accent),
                egui::StrokeKind::Outside,
            );
        }
        response
    }

    fn pill_button(
        ui: &mut egui::Ui,
        label: &str,
        bg: egui::Color32,
        border: egui::Color32,
        text_color: egui::Color32,
        strong: bool,
        enabled: bool,
    ) -> egui::Response {
        let mut rich = egui::RichText::new(label).size(12.5).color(text_color);
        if strong {
            rich = rich.family(semibold_family());
        }
        let button = egui::Button::new(rich)
            .fill(bg)
            .stroke(egui::Stroke::new(1.0, border))
            .corner_radius(8)
            .min_size(egui::vec2(0.0, 28.0));
        ui.add_enabled(enabled, button)
    }

    fn icon_button(
        ui: &mut egui::Ui,
        tooltip: &str,
        active: bool,
        theme: &Theme,
        draw: impl FnOnce(&egui::Painter, egui::Rect, egui::Color32),
    ) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::click());
        let bg = if active {
            with_alpha(theme.accent, 0.16)
        } else if response.hovered() {
            theme.hover
        } else {
            egui::Color32::TRANSPARENT
        };
        if bg != egui::Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, 8.0, bg);
        }
        if active {
            ui.painter().rect_stroke(
                rect,
                8.0,
                egui::Stroke::new(1.0, with_alpha(theme.accent, 0.38)),
                egui::StrokeKind::Inside,
            );
        }
        let icon_color = if active {
            theme.accent
        } else if response.hovered() {
            theme.fg
        } else {
            theme.muted
        };
        draw(ui.painter(), rect.shrink(6.0), icon_color);
        response.on_hover_text(tooltip).with_new_rect(rect)
    }

    fn adapter_footer_label(&self, adapter: &AdapterInfo) -> String {
        let iface = adapter
            .path
            .rsplit('/')
            .next()
            .filter(|part| !part.is_empty())
            .unwrap_or("bluetooth");
        if adapter.alias.is_empty() || adapter.alias.eq_ignore_ascii_case(iface) {
            format!("Bluetooth · {iface}")
        } else {
            format!("{iface} · {}", adapter.alias)
        }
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
        let address = device.address.clone();
        let connected = device.connected;
        let paired = device.paired;
        let trusted = device.trusted;
        let has_audio = device.has_audio;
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

        let hover_bg = ui.painter().add(egui::Shape::Noop);
        let row_response = egui::Frame::new()
            .fill(egui::Color32::TRANSPARENT)
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let (icon_rect, _) =
                        ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
                    draw_device_icon(
                        ui.painter(),
                        icon_rect,
                        device.category,
                        self.theme.category_icon_color(device.category, connected),
                    );

                    let has_battery = connected && battery.is_some_and(|v| v <= 100);
                    let action_width = if pairing || busy {
                        126.0
                    } else if connected {
                        if has_battery {
                            208.0
                        } else {
                            132.0
                        }
                    } else if paired {
                        128.0
                    } else {
                        78.0
                    };
                    let text_width = (ui.available_width() - action_width - 12.0).max(80.0);

                    ui.allocate_ui_with_layout(
                        egui::vec2(text_width, 38.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.set_max_width(text_width);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&name)
                                        .size(14.5)
                                        .family(semibold_family())
                                        .color(self.theme.fg),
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
                                if has_audio {
                                    self.language
                                        .text("Conectado · Áudio", "Connected · Audio")
                                        .to_owned()
                                } else {
                                    self.language.text("Conectado", "Connected").to_owned()
                                }
                            } else if paired {
                                if trusted {
                                    self.language
                                        .text("Desconectado · Confiável", "Disconnected · Trusted")
                                        .to_owned()
                                } else {
                                    self.language
                                        .text("Desconectado", "Disconnected")
                                        .to_owned()
                                }
                            } else {
                                self.language
                                    .text("Disponível para parear", "Available to pair")
                                    .to_owned()
                            };
                            if pairing {
                                secondary.push_str(" · ");
                                secondary.push_str(self.language.text("pareando…", "pairing…"));
                            }
                            ui.add(
                                egui::Label::new(egui::RichText::new(secondary).size(12.0).color(
                                    if connected || pending_kind.is_some() {
                                        self.theme.accent
                                    } else {
                                        self.theme.muted
                                    },
                                ))
                                .truncate(),
                            );
                        },
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if paired || connected {
                            let menu_id = ui.make_persistent_id(format!("device-menu-{path}"));
                            let (dots_rect, dots_resp) = ui
                                .allocate_exact_size(egui::vec2(26.0, 28.0), egui::Sense::click());
                            if dots_resp.hovered() || egui::Popup::is_id_open(ui.ctx(), menu_id) {
                                ui.painter().rect_filled(dots_rect, 7.0, self.theme.hover);
                            }
                            draw_dots_icon(
                                ui.painter(),
                                dots_rect,
                                true,
                                if dots_resp.hovered() {
                                    self.theme.fg
                                } else {
                                    self.theme.muted
                                },
                            );
                            if dots_resp.clicked() {
                                egui::Popup::toggle_id(ui.ctx(), menu_id);
                            }
                            dots_resp.clone().on_hover_text(
                                self.language
                                    .text("Opções do dispositivo", "Device options"),
                            );
                            egui::Popup::from_toggle_button_response(&dots_resp)
                                .id(menu_id)
                                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                .show(|ui| {
                                    ui.set_min_width(175.0);
                                    ui.label(
                                        egui::RichText::new(&address)
                                            .size(11.0)
                                            .color(self.theme.muted),
                                    );
                                    ui.separator();
                                    if connected
                                        && ui
                                            .button(self.language.text("Desconectar", "Disconnect"))
                                            .clicked()
                                    {
                                        self.send(Command::Disconnect(path.clone()));
                                        ui.close();
                                    }
                                    if ui
                                        .button(self.language.text("Renomear…", "Rename…"))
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
                                                egui::RichText::new(self.language.text(
                                                    "Esquecer dispositivo…",
                                                    "Forget device…",
                                                ))
                                                .color(self.theme.red),
                                            )
                                            .clicked()
                                    {
                                        self.forget = Some((path.clone(), name.clone()));
                                        ui.close();
                                    }
                                });
                        }

                        if pairing || busy {
                            if Self::pill_button(
                                ui,
                                if pairing {
                                    self.language.text("Cancelar", "Cancel")
                                } else {
                                    self.language.text("Aguarde…", "Working…")
                                },
                                self.theme.hover,
                                self.theme.border,
                                self.theme.fg,
                                false,
                                pairing,
                            )
                            .clicked()
                            {
                                self.send(Command::CancelPair(path.clone()));
                            }
                        } else if connected {
                            if Self::pill_button(
                                ui,
                                self.language.text("Desconectar", "Disconnect"),
                                with_alpha(self.theme.red, 0.12),
                                with_alpha(self.theme.red, 0.30),
                                self.theme.red,
                                true,
                                true,
                            )
                            .clicked()
                            {
                                self.send(Command::Disconnect(path.clone()));
                            }
                            if let Some(percent) = battery.filter(|value| *value <= 100) {
                                let color = battery_color(&self.theme, percent);
                                egui::Frame::new()
                                    .fill(with_alpha(color, 0.12))
                                    .stroke(egui::Stroke::new(1.0, with_alpha(color, 0.28)))
                                    .corner_radius(8)
                                    .inner_margin(egui::Margin::symmetric(8, 4))
                                    .show(ui, |ui| {
                                        ui.set_min_height(20.0);
                                        ui.with_layout(
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui.set_height(20.0);
                                                ui.spacing_mut().item_spacing.x = 5.0;
                                                let (rect, _) = ui.allocate_exact_size(
                                                    egui::vec2(16.0, 10.0),
                                                    egui::Sense::hover(),
                                                );
                                                draw_battery_icon(
                                                    ui.painter(),
                                                    rect,
                                                    percent,
                                                    color,
                                                );
                                                ui.label(
                                                    egui::RichText::new(format!("{percent}%"))
                                                        .size(12.0)
                                                        .family(semibold_family())
                                                        .color(color),
                                                );
                                            },
                                        );
                                    })
                                    .response
                                    .on_hover_text(
                                        self.language.text("Nível de bateria", "Battery level"),
                                    );
                            }
                        } else if paired {
                            if Self::pill_button(
                                ui,
                                self.language.text("Conectar", "Connect"),
                                with_alpha(self.theme.accent, 0.14),
                                with_alpha(self.theme.accent, 0.36),
                                self.theme.accent,
                                true,
                                true,
                            )
                            .clicked()
                            {
                                self.send(Command::Connect(path.clone()));
                            }
                        } else if Self::pill_button(
                            ui,
                            self.language.text("Parear", "Pair"),
                            self.theme.hover,
                            self.theme.border,
                            self.theme.fg,
                            true,
                            true,
                        )
                        .clicked()
                        {
                            self.send(Command::Pair(path.clone()));
                        }
                    });
                });
            });
        if ui.rect_contains_pointer(row_response.response.rect) {
            ui.painter().set(
                hover_bg,
                egui::Shape::rect_filled(
                    row_response.response.rect.shrink(3.0),
                    9.0,
                    with_alpha(self.theme.hover, 0.55),
                ),
            );
        }
    }

    fn render_group_header(
        &self,
        ui: &mut egui::Ui,
        title: &str,
        connected_count: Option<usize>,
        show_scan_spinner: bool,
    ) {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(title.to_uppercase())
                    .size(11.5)
                    .family(semibold_family())
                    .color(self.theme.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if let Some(count) = connected_count {
                    ui.label(
                        egui::RichText::new(format!(
                            "{count} {}",
                            self.language.text(
                                if count == 1 {
                                    "dispositivo"
                                } else {
                                    "dispositivos"
                                },
                                if count == 1 { "device" } else { "devices" }
                            )
                        ))
                        .size(11.5)
                        .color(self.theme.muted),
                    );
                } else if show_scan_spinner {
                    ui.label(
                        egui::RichText::new(self.language.text("Buscando…", "Scanning…"))
                            .size(11.5)
                            .color(self.theme.accent),
                    );
                    let (spin_rect, _) =
                        ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                    draw_spinner(
                        ui.painter(),
                        spin_rect.center(),
                        4.8,
                        ui.input(|i| i.time),
                        self.theme.accent,
                    );
                    ui.ctx().request_repaint_after(Duration::from_millis(50));
                }
            });
        });
    }

    fn render_grouped_devices(
        &mut self,
        ui: &mut egui::Ui,
        devices: &[lume_bluetooth_core::DeviceInfo],
        active_group: bool,
    ) {
        let border = if active_group {
            with_alpha(self.theme.accent, 0.30)
        } else {
            self.theme.border
        };
        egui::Frame::new()
            .fill(self.theme.raised_surface())
            .stroke(egui::Stroke::new(1.0, border))
            .corner_radius(12)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (idx, device) in devices.iter().enumerate() {
                    if idx > 0 {
                        let available = ui.available_width();
                        let (div_rect, _) = ui
                            .allocate_exact_size(egui::vec2(available, 1.0), egui::Sense::hover());
                        ui.painter().line_segment(
                            [
                                egui::pos2(div_rect.left() + 14.0, div_rect.center().y),
                                egui::pos2(div_rect.right() - 14.0, div_rect.center().y),
                            ],
                            egui::Stroke::new(1.0, self.theme.border),
                        );
                    }
                    self.device_row(ui, device);
                }
            });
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

        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::F)) {
            self.search_open = true;
            self.focus_search = true;
        }
        if self.search_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.search.clear();
            self.search_open = false;
        }

        let t = self.theme.clone();
        let mut visuals = if t.light {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        visuals.panel_fill = t.bg;
        visuals.window_fill = t.surface;
        visuals.window_stroke = egui::Stroke::new(1.0, t.border);
        visuals.window_corner_radius = egui::CornerRadius::same(12);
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
        visuals.widgets.open.bg_fill = t.hover;
        visuals.widgets.open.fg_stroke.color = t.fg;
        visuals.selection.bg_fill = with_alpha(t.accent, 0.28);
        visuals.selection.stroke = egui::Stroke::new(1.0, t.accent);
        visuals.hyperlink_color = t.accent;
        visuals.override_text_color = Some(t.fg);
        visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(8);
        visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(8);
        ctx.set_visuals(visuals);

        // Paint opaque canonical window background on Wayland compositors.
        ui.painter().rect_filled(ui.max_rect(), 0.0, t.bg);

        let active_adapter = self.snapshot.active_adapter().cloned();

        egui::Frame::new()
            .inner_margin(egui::Margin {
                left: 16,
                right: 16,
                top: 14,
                bottom: 14,
            })
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 10.0);

                // 1. Header Bar
                ui.horizontal(|ui| {
                    let (logo, _) =
                        ui.allocate_exact_size(egui::vec2(18.0, 22.0), egui::Sense::hover());
                    draw_bluetooth_logo(ui.painter(), logo, t.accent);
                    ui.label(
                        egui::RichText::new("Bluetooth")
                            .size(18.5)
                            .family(semibold_family())
                            .color(t.fg),
                    );
                    if self.snapshot.adapters.len() > 1 {
                        let current = active_adapter
                            .as_ref()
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
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let opts_id = ui.make_persistent_id("header-options-menu");
                        let (opts_rect, opts_resp) =
                            ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::click());
                        let opts_open = egui::Popup::is_id_open(ui.ctx(), opts_id);
                        if opts_open || opts_resp.hovered() {
                            ui.painter().rect_filled(opts_rect, 8.0, t.hover);
                        }
                        draw_dots_icon(
                            ui.painter(),
                            opts_rect,
                            false,
                            if opts_open || opts_resp.hovered() {
                                t.fg
                            } else {
                                t.muted
                            },
                        );
                        if opts_resp.clicked() {
                            egui::Popup::toggle_id(ui.ctx(), opts_id);
                        }
                        opts_resp
                            .clone()
                            .on_hover_text(self.language.text("Opções", "Options"));
                        egui::Popup::from_toggle_button_response(&opts_resp)
                            .id(opts_id)
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                            .show(|ui| {
                                ui.set_min_width(210.0);
                                if ui
                                    .button(self.language.text("Atualizar dispositivos", "Refresh devices"))
                                    .clicked()
                                {
                                    self.send(Command::Refresh);
                                    ui.close();
                                }
                                if let Some(adapter) = &active_adapter {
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
                                    ui.separator();
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{} · {}",
                                            adapter.alias, adapter.address
                                        ))
                                        .size(11.0)
                                        .color(t.muted),
                                    );
                                }
                            });

                        let search_active = self.search_open || !self.search.is_empty();
                        let search_btn = Self::icon_button(
                            ui,
                            self.language
                                .text("Pesquisar dispositivos (Ctrl+F)", "Search devices (Ctrl+F)"),
                            search_active,
                            &t,
                            draw_search_icon,
                        );
                        if search_btn.clicked() {
                            if search_active {
                                self.search.clear();
                                self.search_open = false;
                            } else {
                                self.search_open = true;
                                self.focus_search = true;
                            }
                        }
                    });
                });

                // 2. Collapsible Search Bar (global filter across all sections)
                if self.search_open || !self.search.is_empty() {
                    let search_frame = egui::Frame::new()
                        .fill(t.surface)
                        .stroke(egui::Stroke::new(1.0, t.border))
                        .corner_radius(10)
                        .inner_margin(egui::Margin::symmetric(10, 6));
                    search_frame.show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (s_rect, _) = ui.allocate_exact_size(
                                egui::vec2(16.0, 16.0),
                                egui::Sense::hover(),
                            );
                            draw_search_icon(ui.painter(), s_rect, t.muted);
                            let clear_w = if self.search.is_empty() { 0.0 } else { 24.0 };
                            let input_w = (ui.available_width() - clear_w - 8.0).max(80.0);
                            let edit = ui.add(
                                egui::TextEdit::singleline(&mut self.search)
                                    .frame(egui::Frame::NONE)
                                    .desired_width(input_w)
                                    .hint_text(self.language.text(
                                        "Pesquisar dispositivos ou endereço…",
                                        "Search devices or address…",
                                    )),
                            );
                            if self.focus_search {
                                edit.request_focus();
                                self.focus_search = false;
                            }
                            if !self.search.is_empty()
                                && ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("×").size(15.0).color(t.muted),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text(self.language.text("Limpar busca", "Clear search"))
                                    .clicked()
                            {
                                self.search.clear();
                                self.focus_search = true;
                            }
                        });
                    });
                }

                // 3. Divider
                let div_w = ui.available_width();
                let (div_rect, _) =
                    ui.allocate_exact_size(egui::vec2(div_w, 1.0), egui::Sense::hover());
                ui.painter().line_segment(
                    [div_rect.left_center(), div_rect.right_center()],
                    egui::Stroke::new(1.0, t.border),
                );

                // 4. Primary Adapter Power Card
                if let Some(adapter) = &active_adapter {
                    egui::Frame::new()
                        .fill(t.surface)
                        .stroke(egui::Stroke::new(1.0, t.border))
                        .corner_radius(12)
                        .inner_margin(egui::Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.label(
                                        egui::RichText::new(if adapter.powered {
                                            self.language
                                                .text("Bluetooth ligado", "Bluetooth enabled")
                                        } else {
                                            self.language
                                                .text("Bluetooth desligado", "Bluetooth off")
                                        })
                                        .size(15.0)
                                        .family(semibold_family())
                                        .color(t.fg),
                                    );
                                    let (vis_text, vis_color) = if !adapter.powered {
                                        (
                                            self.language.text(
                                                "Ative para conectar dispositivos",
                                                "Turn on to connect devices",
                                            ),
                                            t.muted,
                                        )
                                    } else if adapter.discoverable {
                                        (
                                            self.language.text(
                                                "Visível para dispositivos próximos",
                                                "Visible to nearby devices",
                                            ),
                                            t.accent,
                                        )
                                    } else {
                                        (
                                            self.language.text(
                                                "Não visível para outros dispositivos",
                                                "Not visible to other devices",
                                            ),
                                            t.muted,
                                        )
                                    };
                                    ui.label(
                                        egui::RichText::new(vis_text).size(12.0).color(vis_color),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = 10.0;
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

                                        if adapter.powered {
                                            let vis_btn = Self::pill_button(
                                                ui,
                                                self.language.text("Visível", "Visible"),
                                                if adapter.discoverable {
                                                    with_alpha(t.accent, 0.16)
                                                } else {
                                                    t.hover
                                                },
                                                if adapter.discoverable {
                                                    with_alpha(t.accent, 0.38)
                                                } else {
                                                    t.border
                                                },
                                                if adapter.discoverable { t.accent } else { t.muted },
                                                adapter.discoverable,
                                                true,
                                            )
                                            .on_hover_text(if adapter.discoverable {
                                                self.language.text(
                                                    "Ocultar este computador",
                                                    "Hide this computer",
                                                )
                                            } else {
                                                self.language.text(
                                                    "Tornar este computador visível para pareamento",
                                                    "Make this computer visible for pairing",
                                                )
                                            });
                                            if vis_btn.clicked() {
                                                self.send(Command::Discoverable(!adapter.discoverable));
                                            }
                                        }
                                    },
                                );
                            });
                        });
                }

                // 5. Single Status / Error Banner
                if !self.snapshot.bluez_available {
                    egui::Frame::new()
                        .fill(t.surface)
                        .stroke(egui::Stroke::new(1.0, t.border))
                        .corner_radius(10)
                        .inner_margin(egui::Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(
                                    self.language
                                        .text("Aguardando o serviço BlueZ…", "Waiting for BlueZ…"),
                                )
                                .size(13.0)
                                .color(t.muted),
                            );
                        });
                } else if active_adapter.is_none() {
                    egui::Frame::new()
                        .fill(t.surface)
                        .stroke(egui::Stroke::new(1.0, t.border))
                        .corner_radius(10)
                        .inner_margin(egui::Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(self.language.text(
                                    "Nenhum adaptador Bluetooth encontrado.",
                                    "No Bluetooth adapter found.",
                                ))
                                .size(13.0)
                                .color(t.muted),
                            );
                        });
                }

                let error_banner = self
                    .error
                    .clone()
                    .or_else(|| self.snapshot.errors.last().map(|e| e.detail.clone()));
                if let Some(err_text) = error_banner {
                    let dismissible = self.error.is_some();
                    egui::Frame::new()
                        .fill(with_alpha(t.red, 0.12))
                        .stroke(egui::Stroke::new(1.0, with_alpha(t.red, 0.35)))
                        .corner_radius(10)
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(&err_text).size(12.5).color(t.error),
                                );
                                if dismissible {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        egui::RichText::new("×")
                                                            .size(14.0)
                                                            .color(t.error),
                                                    )
                                                    .frame(false),
                                                )
                                                .clicked()
                                            {
                                                self.error = None;
                                            }
                                        },
                                    );
                                }
                            });
                        });
                }

                // 6. Device Sections Scroll Area
                let footer_reserve = 56.0;
                let list_height = (ui.available_height() - footer_reserve).max(90.0);
                egui::ScrollArea::vertical()
                    .max_height(list_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        let active = self.snapshot.active_adapter_path.as_deref();
                        let query = self.search.trim().to_lowercase();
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
                        let connected: Vec<_> =
                            devices.iter().filter(|d| d.connected).cloned().collect();
                        let paired: Vec<_> = devices
                            .iter()
                            .filter(|d| d.paired && !d.connected)
                            .cloned()
                            .collect();
                        let nearby: Vec<_> = devices
                            .iter()
                            .filter(|d| !d.paired && !d.connected)
                            .cloned()
                            .collect();

                        if !query.is_empty() && devices.is_empty() {
                            egui::Frame::new()
                                .fill(t.surface)
                                .stroke(egui::Stroke::new(1.0, t.border))
                                .corner_radius(12)
                                .inner_margin(egui::Margin::symmetric(14, 14))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(self.language.text(
                                                "Nenhum dispositivo corresponde à busca.",
                                                "No devices match this search.",
                                            ))
                                            .size(13.0)
                                            .color(t.muted),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if Self::pill_button(
                                                    ui,
                                                    self.language.text("Limpar", "Clear"),
                                                    t.hover,
                                                    t.border,
                                                    t.fg,
                                                    false,
                                                    true,
                                                )
                                                .clicked()
                                                {
                                                    self.search.clear();
                                                }
                                            },
                                        );
                                    });
                                });
                        } else {
                            if !connected.is_empty() {
                                self.render_group_header(
                                    ui,
                                    self.language.text("Conectados", "Connected devices"),
                                    Some(connected.len()),
                                    false,
                                );
                                self.render_grouped_devices(ui, &connected, true);
                                ui.add_space(6.0);
                            }

                            if !paired.is_empty() {
                                self.render_group_header(
                                    ui,
                                    self.language.text("Pareados", "Paired devices"),
                                    None,
                                    false,
                                );
                                self.render_grouped_devices(ui, &paired, false);
                                ui.add_space(6.0);
                            }

                            self.render_group_header(
                                ui,
                                self.language.text("Dispositivos próximos", "Nearby devices"),
                                None,
                                self.snapshot.scan_active,
                            );
                            if !nearby.is_empty() {
                                self.render_grouped_devices(ui, &nearby, false);
                            } else {
                                egui::Frame::new()
                                    .fill(t.surface)
                                    .stroke(egui::Stroke::new(1.0, t.border))
                                    .corner_radius(12)
                                    .inner_margin(egui::Margin::symmetric(14, 14))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        let empty_msg = if !self.snapshot.bluez_available {
                                            self.language.text(
                                                "O Bluetooth está indisponível no momento.",
                                                "Bluetooth is currently unavailable.",
                                            )
                                        } else if active_adapter.is_none() {
                                            self.language.text(
                                                "Conecte um adaptador Bluetooth para começar.",
                                                "Connect a Bluetooth adapter to get started.",
                                            )
                                        } else if !active_adapter
                                            .as_ref()
                                            .is_some_and(|a| a.powered)
                                        {
                                            self.language.text(
                                                "Ative o Bluetooth para procurar dispositivos.",
                                                "Turn on Bluetooth to find devices.",
                                            )
                                        } else if self.snapshot.scan_active {
                                            self.language.text(
                                                "Procurando dispositivos por perto…",
                                                "Searching for nearby devices…",
                                            )
                                        } else {
                                            self.language.text(
                                                "Nenhum dispositivo próximo encontrado.",
                                                "No nearby devices found.",
                                            )
                                        };
                                        ui.label(
                                            egui::RichText::new(empty_msg)
                                                .size(13.0)
                                                .color(t.muted),
                                        );
                                    });
                            }
                        }
                    });

                // 7. Footer Bar
                let foot_w = ui.available_width();
                let (foot_div, _) =
                    ui.allocate_exact_size(egui::vec2(foot_w, 1.0), egui::Sense::hover());
                ui.painter().line_segment(
                    [foot_div.left_center(), foot_div.right_center()],
                    egui::Stroke::new(1.0, t.border),
                );
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    let foot_label = active_adapter
                        .as_ref()
                        .map(|a| self.adapter_footer_label(a))
                        .unwrap_or_else(|| "Bluetooth".to_owned());
                    ui.label(egui::RichText::new(foot_label).size(12.0).color(t.muted));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let scanning = self.snapshot.scan_active && self.snapshot.scan_owned_by_lume;
                        let can_scan =
                            scanning || active_adapter.as_ref().is_some_and(|a| a.powered);
                        let label = if scanning {
                            self.language.text("Parar busca", "Stop discovery")
                        } else {
                            self.language.text("Buscar dispositivos", "Find devices")
                        };
                        let resp = if scanning {
                            Self::pill_button(
                                ui,
                                label,
                                with_alpha(t.accent, 0.14),
                                with_alpha(t.accent, 0.36),
                                t.accent,
                                true,
                                can_scan,
                            )
                        } else {
                            Self::pill_button(
                                ui,
                                label,
                                t.surface,
                                t.border,
                                if can_scan { t.fg } else { t.muted },
                                true,
                                can_scan,
                            )
                        };
                        if resp.clicked() {
                            self.send(Command::Scan(!scanning));
                        }
                    });
                });
            });

        // Modals
        if let Some((path, name)) = self.rename.clone() {
            let mut open = true;
            let mut save = false;
            let mut cancel = false;
            egui::Window::new(self.language.text("Renomear dispositivo", "Rename device"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(&ctx, |ui| {
                    ui.spacing_mut().item_spacing.y = 10.0;
                    ui.label(egui::RichText::new(&name).size(13.0).color(t.muted));
                    ui.text_edit_singleline(&mut self.rename_value);
                    ui.horizontal(|ui| {
                        if Self::pill_button(
                            ui,
                            self.language.text("Cancelar", "Cancel"),
                            t.hover,
                            t.border,
                            t.fg,
                            false,
                            true,
                        )
                        .clicked()
                        {
                            cancel = true;
                        }
                        if Self::pill_button(
                            ui,
                            self.language.text("Salvar", "Save"),
                            with_alpha(t.accent, 0.16),
                            with_alpha(t.accent, 0.38),
                            t.accent,
                            true,
                            !self.rename_value.trim().is_empty(),
                        )
                        .clicked()
                        {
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
            let mut cancel = false;
            egui::Window::new(self.language.text("Esquecer dispositivo", "Forget device"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(&ctx, |ui| {
                    ui.spacing_mut().item_spacing.y = 10.0;
                    ui.label(
                        egui::RichText::new(
                            self.language
                                .text("Remover o pareamento de", "Remove pairing for"),
                        )
                        .color(t.muted),
                    );
                    ui.label(
                        egui::RichText::new(name)
                            .family(semibold_family())
                            .size(15.0)
                            .color(t.fg),
                    );
                    ui.horizontal(|ui| {
                        if Self::pill_button(
                            ui,
                            self.language.text("Cancelar", "Cancel"),
                            t.hover,
                            t.border,
                            t.fg,
                            false,
                            true,
                        )
                        .clicked()
                        {
                            cancel = true;
                        }
                        if Self::pill_button(
                            ui,
                            self.language.text("Esquecer", "Forget"),
                            with_alpha(t.red, 0.14),
                            with_alpha(t.red, 0.35),
                            t.red,
                            true,
                            true,
                        )
                        .clicked()
                        {
                            confirm = true;
                        }
                    });
                });
            if cancel {
                open = false;
            }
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
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(&ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.label(
                    egui::RichText::new(format!(
                        "{} · {}",
                        prompt.device_name, prompt.device_address
                    ))
                    .family(semibold_family())
                    .color(t.fg),
                );
                match prompt.auth {
                    AuthRequestKind::RequestPinCode => {
                        ui.label(self.language.text(
                            "Digite o PIN solicitado pelo dispositivo.",
                            "Enter the PIN requested by the device.",
                        ));
                        ui.add(egui::TextEdit::singleline(&mut self.pin).password(true));
                        if Self::pill_button(
                            ui,
                            self.language.text("Confirmar", "Confirm"),
                            with_alpha(t.accent, 0.16),
                            with_alpha(t.accent, 0.38),
                            t.accent,
                            true,
                            true,
                        )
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
                        if Self::pill_button(
                            ui,
                            self.language.text("Confirmar", "Confirm"),
                            with_alpha(t.accent, 0.16),
                            with_alpha(t.accent, 0.38),
                            t.accent,
                            true,
                            true,
                        )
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
                            if Self::pill_button(
                                ui,
                                self.language.text("Confirmar", "Confirm"),
                                with_alpha(t.accent, 0.16),
                                with_alpha(t.accent, 0.38),
                                t.accent,
                                true,
                                true,
                            )
                            .clicked()
                            {
                                self.send(Command::Auth(prompt.request_id, AgentReply::Accept));
                            }
                            if Self::pill_button(
                                ui,
                                self.language.text("Recusar", "Reject"),
                                with_alpha(t.red, 0.14),
                                with_alpha(t.red, 0.35),
                                t.red,
                                true,
                                true,
                            )
                            .clicked()
                            {
                                self.send(Command::Auth(prompt.request_id, AgentReply::Reject));
                            }
                        });
                    }
                    AuthRequestKind::DisplayPinCode { ref pincode } => {
                        ui.label(
                            egui::RichText::new(format!("PIN: {pincode}"))
                                .family(semibold_family())
                                .size(16.0),
                        );
                        if Self::pill_button(
                            ui,
                            self.language.text("Entendi", "OK"),
                            with_alpha(t.accent, 0.16),
                            with_alpha(t.accent, 0.38),
                            t.accent,
                            true,
                            true,
                        )
                        .clicked()
                        {
                            self.send(Command::Auth(prompt.request_id, AgentReply::Accept));
                        }
                    }
                    AuthRequestKind::DisplayPasskey { passkey, .. } => {
                        ui.label(
                            egui::RichText::new(format!("Código: {passkey:06}"))
                                .family(semibold_family())
                                .size(16.0),
                        );
                        if Self::pill_button(
                            ui,
                            self.language.text("Entendi", "OK"),
                            with_alpha(t.accent, 0.16),
                            with_alpha(t.accent, 0.38),
                            t.accent,
                            true,
                            true,
                        )
                        .clicked()
                        {
                            self.send(Command::Auth(prompt.request_id, AgentReply::Accept));
                        }
                    }
                    _ => {
                        ui.label(self.language.text(
                            "Autorizar solicitação do dispositivo?",
                            "Authorize this device request?",
                        ));
                        if Self::pill_button(
                            ui,
                            self.language.text("Autorizar", "Authorize"),
                            with_alpha(t.accent, 0.16),
                            with_alpha(t.accent, 0.38),
                            t.accent,
                            true,
                            true,
                        )
                        .clicked()
                        {
                            self.send(Command::Auth(prompt.request_id, AgentReply::Accept));
                        }
                    }
                }
                if Self::pill_button(
                    ui,
                    self.language.text("Cancelar pareamento", "Cancel pairing"),
                    t.hover,
                    t.border,
                    t.fg,
                    false,
                    true,
                )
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
            .with_inner_size([480.0, 560.0])
            .with_min_inner_size([400.0, 400.0]),
        ..Default::default()
    };
    eframe::run_native(
        "lume-bluetooth",
        native,
        Box::new(move |cc| {
            configure_fonts(&cc.egui_ctx);
            configure_theme_styles(&cc.egui_ctx);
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
                search_open: false,
                focus_search: false,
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
        std::fs::write(&path, r##"{"colors":{"backgroundOpaque":"#f0f0f0","surface":"#202020","surfaceContainerLow":"#262626","surfaceContainer":"#292929","surfaceHover":"#303030","foreground":"#eeeeee","textMuted":"#bbbbbb","primary":"#ffcc00","onPrimary":"#111111","green":"#00dd00","yellow":"#dddd00","red":"#dd0000","error":"#ee0000","outlineVariant":"#444444","border":"#555555"}}"##).unwrap();
        let theme = read_theme(&path);
        let _ = std::fs::remove_file(path);
        assert_eq!(theme.bg, c("#f0f0f0"));
        assert_eq!(theme.surface, c("#262626"));
        assert_eq!(theme.hover, c("#292929"));
        assert_eq!(theme.border, c("#444444"));
        assert_eq!(theme.accent, c("#ffcc00"));
        assert_eq!(theme.fg, c("#eeeeee"));
        assert_eq!(theme.accent_foreground, c("#111111"));
        assert!(theme.light);
        assert!(theme.functional_accents.is_none());
    }

    #[test]
    fn reads_lume_original_functional_accents_and_accessible_foreground() {
        let path = std::env::temp_dir().join(format!("lume-bt-original-{}", std::process::id()));
        std::fs::write(&path, r##"{"id":"lume-original-light","colors":{"backgroundOpaque":"#EEF1F8","surface":"#FFFFFF","surfaceElevated":"#E0E6F0","border":"#BAC5D8","borderSubtle":"#CFD8E8","foreground":"#252D42","textMuted":"#505D73","accent":"#006F80"},"functionalAccents":{"navigation":"#006F80","media":"#6D41B8","notifications":"#B8246B","clock":"#8F5800","power":"#1E703E","network":"#2D57B0"}}"##).unwrap();
        let theme = read_theme(&path);
        let _ = std::fs::remove_file(path);
        assert!(theme.light);
        assert_eq!(theme.surface, c("#FFFFFF"));
        assert_eq!(theme.border, c("#CFD8E8"));
        assert_eq!(theme.accent_foreground, c("#FFFFFF"));
        assert_eq!(
            theme.category_icon_color(DeviceCategory::AudioHeadphones, true),
            c("#6D41B8")
        );
        assert_eq!(
            theme.category_icon_color(DeviceCategory::InputMouse, true),
            c("#006F80")
        );
    }

    #[test]
    fn chameleon_keeps_tonal_category_colors_when_functional_accents_absent() {
        let path = std::env::temp_dir().join(format!("lume-bt-chameleon-{}", std::process::id()));
        std::fs::write(&path, r##"{"id":"chameleon","colors":{"backgroundOpaque":"#15130b","surfaceContainerLow":"#1e1c13","surfaceContainer":"#222017","outline":"#969080","outlineVariant":"#4a4739","onSurface":"#e8e2d4","onSurfaceVariant":"#cdc6b4","primary":"#dac76f","onPrimary":"#393000"}}"##).unwrap();
        let theme = read_theme(&path);
        let _ = std::fs::remove_file(path);
        assert!(!theme.light);
        assert_eq!(theme.surface, c("#1e1c13"));
        assert_eq!(theme.border, c("#4a4739"));
        assert!(theme.functional_accents.is_none());
        assert_eq!(
            theme.category_icon_color(DeviceCategory::AudioHeadphones, true),
            c("#dac76f")
        );
        assert_eq!(
            theme.category_icon_color(DeviceCategory::InputKeyboard, false),
            c("#cdc6b4")
        );
    }

    #[test]
    fn malformed_or_missing_palette_uses_semantic_fallback() {
        let path = std::env::temp_dir().join(format!("lume-bt-missing-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        assert_eq!(read_theme(&path), Theme::default());
        assert_eq!(Theme::default().bg, c("#10131C"));
        assert_eq!(Theme::default().accent, c("#36D9E7"));
    }

    #[test]
    fn configures_text_styles_for_both_dark_and_light_themes() {
        let ctx = egui::Context::default();
        configure_theme_styles(&ctx);
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            let style = ctx.style_of(theme);
            assert_eq!(
                style.text_styles.get(&egui::TextStyle::Body),
                Some(&egui::FontId::proportional(14.5))
            );
            assert_eq!(
                style.text_styles.get(&egui::TextStyle::Button),
                Some(&egui::FontId::proportional(13.0))
            );
        }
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
