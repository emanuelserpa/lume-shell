use eframe::egui;
use lume_bluetooth_core::DeviceCategory;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct FunctionalAccents {
    pub navigation: egui::Color32,
    pub media: egui::Color32,
    pub notifications: egui::Color32,
    pub clock: egui::Color32,
    pub power: egui::Color32,
    pub network: egui::Color32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub light: bool,
    pub bg: egui::Color32,
    pub surface: egui::Color32,
    pub hover: egui::Color32,
    pub fg: egui::Color32,
    pub muted: egui::Color32,
    pub accent: egui::Color32,
    pub accent_foreground: egui::Color32,
    pub green: egui::Color32,
    pub yellow: egui::Color32,
    pub red: egui::Color32,
    pub error: egui::Color32,
    pub border: egui::Color32,
    pub functional_accents: Option<FunctionalAccents>,
}

impl Default for Theme {
    fn default() -> Self {
        // Fallback follows Lume Original Dark (canonical default in scripts/theme_catalog.py).
        Self {
            light: false,
            bg: c("#10131C"),
            surface: c("#171C29"),
            hover: c("#202638"),
            fg: c("#E6EDF7"),
            muted: c("#8996AF"),
            accent: c("#36D9E7"),
            accent_foreground: c("#10131C"),
            green: c("#8CE99A"),
            yellow: c("#FFC857"),
            red: c("#FF5470"),
            error: c("#FF5470"),
            border: c("#262E42"),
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
    pub fn category_icon_color(&self, category: DeviceCategory, connected: bool) -> egui::Color32 {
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

    pub fn apply_visuals(&self, ctx: &egui::Context) {
        let mut visuals = if self.light {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        visuals.panel_fill = self.bg;
        visuals.window_fill = self.surface;
        visuals.window_stroke = egui::Stroke::new(1.0, self.border);
        visuals.window_corner_radius = egui::CornerRadius::same(12);
        visuals.extreme_bg_color = self.surface;
        visuals.faint_bg_color = self.surface;
        visuals.widgets.inactive.bg_fill = self.surface;
        visuals.widgets.inactive.weak_bg_fill = self.surface;
        visuals.widgets.inactive.fg_stroke.color = self.fg;
        visuals.widgets.hovered.bg_fill = self.hover;
        visuals.widgets.hovered.fg_stroke.color = self.fg;
        visuals.widgets.active.bg_fill = self.accent;
        visuals.widgets.active.fg_stroke.color = self.accent_foreground;
        visuals.widgets.noninteractive.fg_stroke.color = self.fg;
        visuals.widgets.open.bg_fill = self.hover;
        visuals.widgets.open.fg_stroke.color = self.fg;
        visuals.selection.bg_fill = with_alpha(self.accent, 0.28);
        visuals.selection.stroke = egui::Stroke::new(1.0, self.accent);
        visuals.hyperlink_color = self.accent;
        visuals.override_text_color = Some(self.fg);
        visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(8);
        visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(8);
        ctx.set_visuals(visuals);
    }
}

pub fn c(hex: &str) -> egui::Color32 {
    egui::Color32::from_hex(hex).unwrap_or(egui::Color32::GRAY)
}

pub fn with_alpha(color: egui::Color32, alpha: f32) -> egui::Color32 {
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    egui::Color32::from_rgba_unmultiplied(r, g, b, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8)
}

pub fn blend_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let [ar, ag, ab, _] = a.to_srgba_unmultiplied();
    let [br, bg, bb, _] = b.to_srgba_unmultiplied();
    let mix = |x: u8, y: u8| {
        ((1.0 - t) * f32::from(x) + t * f32::from(y))
            .round()
            .clamp(0.0, 255.0) as u8
    };
    egui::Color32::from_rgb(mix(ar, br), mix(ag, bg), mix(ab, bb))
}

fn srgb_luminance(color: egui::Color32) -> f32 {
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    let lin = |channel: u8| {
        let s = f32::from(channel) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

pub fn readable_on(bg: egui::Color32) -> egui::Color32 {
    if srgb_luminance(bg) > 0.36 {
        c("#10131C")
    } else {
        c("#FFFFFF")
    }
}

pub fn semibold_family() -> egui::FontFamily {
    egui::FontFamily::Name("semibold".into())
}

pub fn battery_color(theme: &Theme, percent: u8) -> egui::Color32 {
    if percent > 35 {
        theme.green
    } else if percent > 15 {
        theme.yellow
    } else {
        theme.red
    }
}

pub fn palette_path() -> PathBuf {
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state")
        });
    state.join("lume-shell/current_palette.json")
}

fn pick_color(colors: &Value, keys: &[&str]) -> Option<egui::Color32> {
    keys.iter()
        .find_map(|key| colors.get(*key).and_then(Value::as_str))
        .map(c)
}

pub fn read_theme(path: &Path) -> Theme {
    let Ok(raw) = std::fs::read(path) else {
        return Theme::default();
    };
    let Ok(root) = serde_json::from_slice::<Value>(&raw) else {
        return Theme::default();
    };
    let colors = root.get("colors").unwrap_or(&root);
    let d = Theme::default();
    let bg = pick_color(colors, &["backgroundOpaque"]).unwrap_or(d.bg);
    let surface = pick_color(
        colors,
        &[
            "surfaceContainerLow",
            "surface",
            "surfaceContainer",
            "surfaceElevated",
        ],
    )
    .unwrap_or(d.surface);
    let hover = pick_color(
        colors,
        &["surfaceContainer", "surfaceHover", "surfaceElevated"],
    )
    .unwrap_or(d.hover);
    let accent = pick_color(colors, &["primary", "accent"]).unwrap_or(d.accent);
    let accent_foreground = pick_color(colors, &["onPrimary", "primaryForeground"])
        .unwrap_or_else(|| readable_on(accent));
    let border = pick_color(colors, &["outlineVariant", "borderSubtle"]).unwrap_or_else(|| {
        pick_color(colors, &["outline", "border"])
            .map(|strong| blend_color(surface, strong, 0.55))
            .unwrap_or(d.border)
    });
    let red = pick_color(colors, &["red"]).unwrap_or(d.red);

    Theme {
        light: srgb_luminance(bg) > 0.28,
        bg,
        surface,
        hover,
        fg: pick_color(colors, &["onSurface", "surfaceForeground", "foreground"]).unwrap_or(d.fg),
        muted: pick_color(colors, &["onSurfaceVariant", "textMuted", "offWhite"])
            .unwrap_or(d.muted),
        accent,
        accent_foreground,
        green: pick_color(colors, &["green"]).unwrap_or(d.green),
        yellow: pick_color(colors, &["yellow"]).unwrap_or(d.yellow),
        red,
        error: pick_color(colors, &["error"]).unwrap_or(red),
        border,
        functional_accents: root
            .get("functionalAccents")
            .and_then(Value::as_object)
            .filter(|obj| !obj.is_empty())
            .map(|obj| {
                let fa = |k: &str| obj.get(k).and_then(Value::as_str).map(c).unwrap_or(accent);
                FunctionalAccents {
                    navigation: fa("navigation"),
                    media: fa("media"),
                    notifications: fa("notifications"),
                    clock: fa("clock"),
                    power: fa("power"),
                    network: fa("network"),
                }
            }),
    }
}

pub fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut load = |id: &str, path: &str, family: &egui::FontFamily, prepend: bool| {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(id.into(), Arc::new(egui::FontData::from_owned(bytes)));
            let list = fonts.families.entry(family.clone()).or_default();
            if prepend {
                list.insert(0, id.into());
            } else {
                list.push(id.into());
            }
        }
    };
    load(
        "lume-noto-sans",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        &egui::FontFamily::Proportional,
        true,
    );
    load(
        "lume-adwaita-sans",
        "/usr/share/fonts/Adwaita/AdwaitaSans-Regular.ttf",
        &egui::FontFamily::Proportional,
        true,
    );

    let sb = semibold_family();
    load(
        "lume-noto-medium",
        "/usr/share/fonts/noto/NotoSans-Medium.ttf",
        &sb,
        false,
    );
    load(
        "lume-noto-bold",
        "/usr/share/fonts/noto/NotoSans-Bold.ttf",
        &sb,
        false,
    );
    let prop_fallback = fonts
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let sb_list = fonts.families.entry(sb).or_default();
    for name in prop_fallback {
        if !sb_list.contains(&name) {
            sb_list.push(name);
        }
    }
    ctx.set_fonts(fonts);
}

pub fn configure_theme_styles(ctx: &egui::Context) {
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

fn line(painter: &egui::Painter, a: egui::Pos2, b: egui::Pos2, color: egui::Color32) {
    painter.line_segment([a, b], egui::Stroke::new(1.7, color));
}

pub fn draw_bluetooth_logo(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let p = |x: f32, y: f32| {
        egui::pos2(
            rect.left() + x * rect.width(),
            rect.top() + y * rect.height(),
        )
    };
    line(painter, p(0.5, 0.06), p(0.5, 0.94), color);
    line(painter, p(0.5, 0.06), p(0.92, 0.31), color);
    line(painter, p(0.92, 0.31), p(0.14, 0.79), color);
    line(painter, p(0.5, 0.94), p(0.92, 0.69), color);
    line(painter, p(0.92, 0.69), p(0.14, 0.21), color);
}

pub fn draw_search_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let center = egui::pos2(
        rect.left() + rect.width() * 0.44,
        rect.top() + rect.height() * 0.44,
    );
    let r = rect.width().min(rect.height()) * 0.27;
    painter.circle_stroke(center, r, egui::Stroke::new(1.6, color));
    let off = r * 0.72;
    line(
        painter,
        egui::pos2(center.x + off, center.y + off),
        egui::pos2(
            rect.left() + rect.width() * 0.84,
            rect.top() + rect.height() * 0.84,
        ),
        color,
    );
}

pub fn draw_dots_icon(
    painter: &egui::Painter,
    rect: egui::Rect,
    vertical: bool,
    color: egui::Color32,
) {
    for idx in [-1.0_f32, 0.0, 1.0] {
        let pos = if vertical {
            egui::pos2(rect.center().x, rect.center().y + idx * 4.5)
        } else {
            egui::pos2(rect.center().x + idx * 4.5, rect.center().y)
        };
        painter.circle_filled(pos, 1.4, color);
    }
}

pub fn draw_device_icon(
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
    let stroke = egui::Stroke::new(1.65, color);
    match category {
        DeviceCategory::InputMouse => {
            painter.rect_stroke(
                egui::Rect::from_min_max(p(0.27, 0.12), p(0.73, 0.88)),
                7.0,
                stroke,
                egui::StrokeKind::Inside,
            );
            line(painter, p(0.5, 0.25), p(0.5, 0.42), color);
        }
        DeviceCategory::InputKeyboard => {
            painter.rect_stroke(
                egui::Rect::from_min_max(p(0.10, 0.24), p(0.90, 0.76)),
                3.5,
                stroke,
                egui::StrokeKind::Inside,
            );
            for y in [0.42, 0.58] {
                for x in [0.25, 0.42, 0.58, 0.75] {
                    painter.circle_filled(p(x, y), 1.0, color);
                }
            }
        }
        DeviceCategory::AudioHeadphones | DeviceCategory::AudioSpeaker => {
            let arc = [
                p(0.16, 0.58),
                p(0.18, 0.37),
                p(0.29, 0.22),
                p(0.5, 0.15),
                p(0.71, 0.22),
                p(0.82, 0.37),
                p(0.84, 0.58),
            ];
            painter.add(egui::Shape::line(arc.to_vec(), stroke));
            painter.rect_stroke(
                egui::Rect::from_min_max(p(0.14, 0.48), p(0.32, 0.82)),
                3.0,
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.rect_stroke(
                egui::Rect::from_min_max(p(0.68, 0.48), p(0.86, 0.82)),
                3.0,
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        DeviceCategory::InputGamepad => {
            painter.rect_stroke(
                egui::Rect::from_min_max(p(0.08, 0.26), p(0.92, 0.74)),
                8.0,
                stroke,
                egui::StrokeKind::Inside,
            );
            line(painter, p(0.24, 0.5), p(0.42, 0.5), color);
            line(painter, p(0.33, 0.39), p(0.33, 0.61), color);
            painter.circle_filled(p(0.66, 0.44), 1.7, color);
            painter.circle_filled(p(0.76, 0.56), 1.7, color);
        }
        DeviceCategory::Phone | DeviceCategory::Wearable => {
            painter.rect_stroke(
                egui::Rect::from_min_max(p(0.27, 0.10), p(0.73, 0.90)),
                4.0,
                stroke,
                egui::StrokeKind::Inside,
            );
            line(painter, p(0.42, 0.22), p(0.58, 0.22), color);
            painter.circle_filled(p(0.5, 0.79), 1.3, color);
        }
        DeviceCategory::Computer => {
            painter.rect_stroke(
                egui::Rect::from_min_max(p(0.12, 0.16), p(0.88, 0.68)),
                3.5,
                stroke,
                egui::StrokeKind::Inside,
            );
            line(painter, p(0.5, 0.68), p(0.5, 0.83), color);
            line(painter, p(0.32, 0.84), p(0.68, 0.84), color);
        }
        DeviceCategory::Other => draw_bluetooth_logo(painter, rect.shrink(3.0), color),
    }
}

pub fn draw_battery_icon(
    painter: &egui::Painter,
    rect: egui::Rect,
    percent: u8,
    color: egui::Color32,
) {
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
        let fill_w = inner.width() * f32::from(percent.min(100)) / 100.0;
        painter.rect_filled(
            egui::Rect::from_min_size(inner.min, egui::vec2(fill_w, inner.height())),
            1.0,
            color,
        );
    }
}
