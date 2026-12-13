mod backend;
mod theme;

use backend::{
    empty_snapshot, mock_snapshot_for, prepare_activation, serve_activation, spawn_backend,
    Activation, Command, Event,
};
use eframe::egui;
use lume_bluetooth_core::{
    AdapterInfo, AgentReply, AuthRequestKind, CoreSnapshot, DeviceInfo, OperationKind,
    OperationPhase,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::Arc;
use theme::{
    battery_color, configure_fonts, configure_theme_styles, draw_battery_icon, draw_bluetooth_logo,
    draw_device_icon, draw_dots_icon, draw_search_icon, palette_path, read_theme, semibold_family,
    with_alpha, Theme,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Language {
    PtBr,
    En,
}

impl Language {
    fn current() -> Self {
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .find_map(|name| std::env::var(name).ok().filter(|v| !v.is_empty()))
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

#[derive(Clone, Copy)]
enum PillTone {
    Accent,
    Danger,
    Neutral,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowAction {
    CancelPair,
    Busy,
    Disconnect,
    Connect,
    Pair,
}

fn card_frame(theme: &Theme, border: egui::Color32, margin: egui::Margin) -> egui::Frame {
    egui::Frame::new()
        .fill(theme.surface)
        .stroke(egui::Stroke::new(1.0, border))
        .corner_radius(12)
        .inner_margin(margin)
}

fn pill_button(
    ui: &mut egui::Ui,
    theme: &Theme,
    label: &str,
    tone: PillTone,
    enabled: bool,
) -> egui::Response {
    let (bg, border, text_color, strong) = match tone {
        PillTone::Accent => (
            with_alpha(theme.accent, 0.14),
            with_alpha(theme.accent, 0.36),
            theme.accent,
            true,
        ),
        PillTone::Danger => (
            with_alpha(theme.red, 0.12),
            with_alpha(theme.red, 0.30),
            theme.red,
            true,
        ),
        PillTone::Neutral => (theme.hover, theme.border, theme.fg, false),
    };
    let mut text =
        egui::RichText::new(label)
            .size(12.5)
            .color(if enabled { text_color } else { theme.muted });
    if strong {
        text = text.family(semibold_family());
    }
    ui.add_enabled(
        enabled,
        egui::Button::new(text)
            .fill(bg)
            .stroke(egui::Stroke::new(1.0, border))
            .corner_radius(8)
            .min_size(egui::vec2(0.0, 28.0)),
    )
}

fn icon_button(
    ui: &mut egui::Ui,
    theme: &Theme,
    tooltip: &str,
    active: bool,
    draw: impl FnOnce(&egui::Painter, egui::Rect, egui::Color32),
) -> egui::Response {
    let button = egui::Button::new("")
        .frame_when_inactive(active)
        .fill(if active {
            with_alpha(theme.accent, 0.16)
        } else {
            egui::Color32::TRANSPARENT
        })
        .stroke(if active {
            egui::Stroke::new(1.0, with_alpha(theme.accent, 0.38))
        } else {
            egui::Stroke::NONE
        })
        .corner_radius(8)
        .min_size(egui::vec2(30.0, 30.0));
    let response = ui.add(button);
    let color = if active {
        theme.accent
    } else if response.hovered() || response.has_focus() {
        theme.fg
    } else {
        theme.muted
    };
    draw(ui.painter(), response.rect.shrink(6.0), color);
    response.on_hover_text(tooltip)
}

fn menu_icon_button(
    ui: &mut egui::Ui,
    theme: &Theme,
    tooltip: &str,
    vertical: bool,
    size: f32,
    content: impl FnOnce(&mut egui::Ui),
) {
    let response = ui.add(
        egui::Button::new("")
            .frame_when_inactive(false)
            .corner_radius(8)
            .min_size(egui::vec2(size, size)),
    );
    let color = if response.hovered() || response.has_focus() {
        theme.fg
    } else {
        theme.muted
    };
    draw_dots_icon(ui.painter(), response.rect, vertical, color);
    let response = response.on_hover_text(tooltip);
    egui::Popup::menu(&response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(content);
}

fn divider_line(ui: &mut egui::Ui, color: egui::Color32, inset: f32) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().line_segment(
        [
            egui::pos2(rect.left() + inset, rect.center().y),
            egui::pos2(rect.right() - inset, rect.center().y),
        ],
        egui::Stroke::new(1.0, color),
    );
}

fn battery_badge(ui: &mut egui::Ui, theme: &Theme, lang: Language, percent: u8) {
    let color = battery_color(theme, percent);
    egui::Frame::new()
        .fill(with_alpha(color, 0.12))
        .stroke(egui::Stroke::new(1.0, with_alpha(color, 0.28)))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.set_min_height(20.0);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_height(20.0);
                ui.spacing_mut().item_spacing.x = 5.0;
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(16.0, 10.0), egui::Sense::hover());
                draw_battery_icon(ui.painter(), rect, percent, color);
                ui.label(
                    egui::RichText::new(format!("{percent}%"))
                        .size(12.0)
                        .family(semibold_family())
                        .color(color),
                );
            });
        })
        .response
        .on_hover_text(lang.text("Nível de bateria", "Battery level"));
}

fn row_action(device: &DeviceInfo, pending: Option<OperationKind>) -> RowAction {
    if device.pairing {
        RowAction::CancelPair
    } else if pending.is_some() {
        RowAction::Busy
    } else if device.connected {
        RowAction::Disconnect
    } else if device.paired {
        RowAction::Connect
    } else {
        RowAction::Pair
    }
}

fn row_subtitle(
    device: &DeviceInfo,
    pending: Option<OperationKind>,
    lang: Language,
) -> (String, bool) {
    let mut text = match pending {
        Some(OperationKind::Connect) => lang.text("Conectando…", "Connecting…").to_owned(),
        Some(OperationKind::Disconnect) => lang.text("Desconectando…", "Disconnecting…").to_owned(),
        Some(OperationKind::Pair) => lang.text("Pareando…", "Pairing…").to_owned(),
        Some(OperationKind::Remove) => lang.text("Removendo…", "Removing…").to_owned(),
        Some(OperationKind::Rename) => lang.text("Renomeando…", "Renaming…").to_owned(),
        Some(_) => lang.text("Aguarde…", "Working…").to_owned(),
        None if device.connected && device.has_audio => lang
            .text("Conectado · Áudio", "Connected · Audio")
            .to_owned(),
        None if device.connected => lang.text("Conectado", "Connected").to_owned(),
        None if device.paired && device.trusted => lang
            .text("Desconectado · Confiável", "Disconnected · Trusted")
            .to_owned(),
        None if device.paired => lang.text("Desconectado", "Disconnected").to_owned(),
        None => lang
            .text("Disponível para parear", "Available to pair")
            .to_owned(),
    };
    if device.pairing {
        text.push_str(" · ");
        text.push_str(lang.text("pareando…", "pairing…"));
    }
    (text, device.connected || pending.is_some())
}

fn modal_window(
    title: &str,
    open: &mut bool,
    ctx: &egui::Context,
    body: impl FnOnce(&mut egui::Ui),
) {
    egui::Window::new(title)
        .open(open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            body(ui);
        });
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
        ui.painter()
            .rect_filled(rect, 11.0, if enabled { theme.accent } else { theme.hover });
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

    fn send(&mut self, command: Command) {
        match self.commands.try_send(command) {
            Ok(()) => self.error = None,
            Err(TrySendError::Full(_)) => {
                self.error = Some(
                    self.language
                        .text(
                            "A fila Bluetooth está ocupada. Tente novamente.",
                            "Bluetooth is busy. Try again.",
                        )
                        .into(),
                );
            }
            Err(TrySendError::Disconnected(_)) => {
                self.error = Some(
                    self.language
                        .text(
                            "O serviço Bluetooth foi encerrado.",
                            "The Bluetooth service stopped.",
                        )
                        .into(),
                );
            }
        }
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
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
    }

    fn render_header(
        &mut self,
        ui: &mut egui::Ui,
        active_adapter: Option<&AdapterInfo>,
        t: &Theme,
    ) {
        ui.horizontal(|ui| {
            let (logo, _) = ui.allocate_exact_size(egui::vec2(18.0, 22.0), egui::Sense::hover());
            draw_bluetooth_logo(ui.painter(), logo, t.accent);
            ui.label(
                egui::RichText::new("Bluetooth")
                    .size(18.5)
                    .family(semibold_family())
                    .color(t.fg),
            );
            if self.snapshot.adapters.len() > 1 {
                let current = active_adapter.map(|a| a.alias.as_str()).unwrap_or("");
                let active_path = self.snapshot.active_adapter_path.clone();
                let adapters = self.snapshot.adapters.clone();
                egui::ComboBox::from_id_salt("adapter")
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        for a in &adapters {
                            if ui
                                .selectable_label(active_path.as_deref() == Some(&a.path), &a.alias)
                                .clicked()
                            {
                                self.send(Command::SelectAdapter(a.path.clone()));
                            }
                        }
                    });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                menu_icon_button(
                    ui,
                    t,
                    self.language.text("Opções", "Options"),
                    false,
                    30.0,
                    |ui| {
                        ui.set_min_width(210.0);
                        if ui
                            .button(
                                self.language
                                    .text("Atualizar dispositivos", "Refresh devices"),
                            )
                            .clicked()
                        {
                            self.send(Command::Refresh);
                            ui.close();
                        }
                        if let Some(adapter) = active_adapter {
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
                    },
                );

                let search_active = self.search_open || !self.search.is_empty();
                if icon_button(
                    ui,
                    t,
                    self.language
                        .text("Pesquisar dispositivos (Ctrl+F)", "Search devices (Ctrl+F)"),
                    search_active,
                    draw_search_icon,
                )
                .clicked()
                {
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
    }

    fn render_search_bar(&mut self, ui: &mut egui::Ui, t: &Theme) {
        if !self.search_open && self.search.is_empty() {
            return;
        }
        let has_query = !self.search.is_empty();
        let mut focus_after_clear = false;
        let lang = self.language;
        let search = &mut self.search;
        let focus_search = &mut self.focus_search;
        card_frame(t, t.border, egui::Margin::symmetric(10, 6))
            .corner_radius(10)
            .show(ui, |ui| {
                egui::containers::Sides::new()
                    .shrink_left()
                    .height(22.0)
                    .show(
                        ui,
                        |ui| {
                            let (s_rect, _) = ui
                                .allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                            draw_search_icon(ui.painter(), s_rect, t.muted);
                            let edit = ui.add(
                                egui::TextEdit::singleline(search)
                                    .frame(egui::Frame::NONE)
                                    .desired_width(ui.available_width())
                                    .hint_text(lang.text(
                                        "Pesquisar dispositivos ou endereço…",
                                        "Search devices or address…",
                                    )),
                            );
                            if *focus_search {
                                edit.request_focus();
                                *focus_search = false;
                            }
                        },
                        |ui| {
                            if has_query
                                && ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("×").size(15.0).color(t.muted),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text(lang.text("Limpar busca", "Clear search"))
                                    .clicked()
                            {
                                focus_after_clear = true;
                            }
                        },
                    );
            });
        if focus_after_clear {
            self.search.clear();
            self.focus_search = true;
        }
    }

    fn render_power_card(&mut self, ui: &mut egui::Ui, adapter: &AdapterInfo, t: &Theme) {
        card_frame(t, t.border, egui::Margin::symmetric(14, 12)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        egui::RichText::new(if adapter.powered {
                            self.language.text("Bluetooth ligado", "Bluetooth enabled")
                        } else {
                            self.language.text("Bluetooth desligado", "Bluetooth off")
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
                    ui.label(egui::RichText::new(vis_text).size(12.0).color(vis_color));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let tip = if adapter.powered {
                        self.language
                            .text("Desligar Bluetooth", "Turn Bluetooth off")
                    } else {
                        self.language.text("Ligar Bluetooth", "Turn Bluetooth on")
                    };
                    if Self::toggle(ui, adapter.powered, t, tip)
                        .on_hover_text(tip)
                        .clicked()
                    {
                        self.send(Command::Power(!adapter.powered));
                    }
                    if adapter.powered {
                        let tone = if adapter.discoverable {
                            PillTone::Accent
                        } else {
                            PillTone::Neutral
                        };
                        let vis_tip = if adapter.discoverable {
                            self.language
                                .text("Ocultar este computador", "Hide this computer")
                        } else {
                            self.language.text(
                                "Tornar este computador visível para pareamento",
                                "Make this computer visible for pairing",
                            )
                        };
                        if pill_button(ui, t, self.language.text("Visível", "Visible"), tone, true)
                            .on_hover_text(vis_tip)
                            .clicked()
                        {
                            self.send(Command::Discoverable(!adapter.discoverable));
                        }
                    }
                });
            });
        });
    }

    fn render_banners(&mut self, ui: &mut egui::Ui, has_adapter: bool, t: &Theme) {
        let info_msg = if !self.snapshot.bluez_available {
            Some(
                self.language
                    .text("Aguardando o serviço BlueZ…", "Waiting for BlueZ…"),
            )
        } else if !has_adapter {
            Some(self.language.text(
                "Nenhum adaptador Bluetooth encontrado.",
                "No Bluetooth adapter found.",
            ))
        } else {
            None
        };
        if let Some(msg) = info_msg {
            card_frame(t, t.border, egui::Margin::symmetric(12, 10))
                .corner_radius(10)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(egui::RichText::new(msg).size(13.0).color(t.muted));
                });
        }

        let err_text = self
            .error
            .clone()
            .or_else(|| self.snapshot.errors.last().map(|e| e.detail.clone()));
        if let Some(err) = err_text {
            let dismissible = self.error.is_some();
            egui::Frame::new()
                .fill(with_alpha(t.red, 0.12))
                .stroke(egui::Stroke::new(1.0, with_alpha(t.red, 0.35)))
                .corner_radius(10)
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(&err).size(12.5).color(t.error));
                        if dismissible {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new("×").size(14.0).color(t.error),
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
    }

    fn device_row(&mut self, ui: &mut egui::Ui, device: &DeviceInfo) {
        let pending = self
            .snapshot
            .pending_ops
            .iter()
            .find(|op| {
                op.target_path == device.path
                    && matches!(
                        op.phase,
                        OperationPhase::Requested | OperationPhase::Pending
                    )
            })
            .map(|op| op.kind);
        let action = row_action(device, pending);
        let (subtitle, accent_subtitle) = row_subtitle(device, pending, self.language);
        let name = device.display_name().to_owned();
        let path = device.path.clone();
        let t = &self.theme;
        let lang = self.language;
        let mut next_cmd: Option<Command> = None;
        let mut open_rename = false;
        let mut open_forget = false;

        let hover_bg = ui.painter().add(egui::Shape::Noop);
        let row_resp = egui::Frame::new()
            .fill(egui::Color32::TRANSPARENT)
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                egui::containers::Sides::new()
                    .shrink_left()
                    .truncate()
                    .spacing(12.0)
                    .height(38.0)
                    .show(
                        ui,
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            let (icon_rect, _) = ui
                                .allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
                            draw_device_icon(
                                ui.painter(),
                                icon_rect,
                                device.category,
                                t.category_icon_color(device.category, device.connected),
                            );
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&name)
                                            .size(14.5)
                                            .family(semibold_family())
                                            .color(t.fg),
                                    )
                                    .truncate(),
                                );
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&subtitle).size(12.0).color(
                                            if accent_subtitle { t.accent } else { t.muted },
                                        ),
                                    )
                                    .truncate(),
                                );
                            });
                        },
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if device.paired || device.connected {
                                menu_icon_button(
                                    ui,
                                    t,
                                    lang.text("Opções do dispositivo", "Device options"),
                                    true,
                                    26.0,
                                    |ui| {
                                        ui.set_min_width(175.0);
                                        ui.label(
                                            egui::RichText::new(&device.address)
                                                .size(11.0)
                                                .color(t.muted),
                                        );
                                        ui.separator();
                                        if ui.button(lang.text("Renomear…", "Rename…")).clicked()
                                        {
                                            open_rename = true;
                                            ui.close();
                                        }
                                        let trust_label = if device.trusted {
                                            lang.text("Remover confiança", "Untrust")
                                        } else {
                                            lang.text("Confiar", "Trust")
                                        };
                                        if ui.button(trust_label).clicked() {
                                            next_cmd =
                                                Some(Command::Trust(path.clone(), !device.trusted));
                                            ui.close();
                                        }
                                        if device.paired
                                            && ui
                                                .button(
                                                    egui::RichText::new(lang.text(
                                                        "Esquecer dispositivo…",
                                                        "Forget device…",
                                                    ))
                                                    .color(t.red),
                                                )
                                                .clicked()
                                        {
                                            open_forget = true;
                                            ui.close();
                                        }
                                    },
                                );
                            }

                            let (btn_label, tone, cmd) = match action {
                                RowAction::CancelPair => (
                                    lang.text("Cancelar", "Cancel"),
                                    PillTone::Neutral,
                                    Some(Command::CancelPair(path.clone())),
                                ),
                                RowAction::Busy => {
                                    (lang.text("Aguarde…", "Working…"), PillTone::Neutral, None)
                                }
                                RowAction::Disconnect => (
                                    lang.text("Desconectar", "Disconnect"),
                                    PillTone::Danger,
                                    Some(Command::Disconnect(path.clone())),
                                ),
                                RowAction::Connect => (
                                    lang.text("Conectar", "Connect"),
                                    PillTone::Accent,
                                    Some(Command::Connect(path.clone())),
                                ),
                                RowAction::Pair => (
                                    lang.text("Parear", "Pair"),
                                    PillTone::Neutral,
                                    Some(Command::Pair(path.clone())),
                                ),
                            };
                            if pill_button(ui, t, btn_label, tone, cmd.is_some()).clicked() {
                                next_cmd = cmd;
                            }
                            if action == RowAction::Disconnect {
                                if let Some(pct) = device.battery.filter(|v| *v <= 100) {
                                    battery_badge(ui, t, lang, pct);
                                }
                            }
                        },
                    );
            });
        if ui.rect_contains_pointer(row_resp.response.rect) {
            ui.painter().set(
                hover_bg,
                egui::Shape::rect_filled(
                    row_resp.response.rect.shrink(3.0),
                    9.0,
                    with_alpha(self.theme.hover, 0.55),
                ),
            );
        }
        if open_rename {
            self.rename_value = name.clone();
            self.rename = Some((path.clone(), name.clone()));
        }
        if open_forget {
            self.forget = Some((path.clone(), name));
        }
        if let Some(cmd) = next_cmd {
            self.send(cmd);
        }
    }

    fn render_section(
        &mut self,
        ui: &mut egui::Ui,
        title: &str,
        devices: &[DeviceInfo],
        active_group: bool,
        show_count: bool,
        scanning: bool,
        empty_msg: Option<&str>,
    ) {
        let t = &self.theme;
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(title.to_uppercase())
                    .size(11.5)
                    .family(semibold_family())
                    .color(t.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if show_count {
                    let count = devices.len();
                    let unit = self.language.text(
                        if count == 1 {
                            "dispositivo"
                        } else {
                            "dispositivos"
                        },
                        if count == 1 { "device" } else { "devices" },
                    );
                    ui.label(
                        egui::RichText::new(format!("{count} {unit}"))
                            .size(11.5)
                            .color(t.muted),
                    );
                } else if scanning {
                    ui.label(
                        egui::RichText::new(self.language.text("Buscando…", "Scanning…"))
                            .size(11.5)
                            .color(t.accent),
                    );
                    ui.add(egui::Spinner::new().size(12.0).color(t.accent));
                }
            });
        });

        let border = if active_group {
            with_alpha(t.accent, 0.30)
        } else {
            t.border
        };
        if let Some(msg) = empty_msg.filter(|_| devices.is_empty()) {
            card_frame(t, t.border, egui::Margin::symmetric(14, 14)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new(msg).size(13.0).color(t.muted));
            });
            return;
        }
        card_frame(t, border, egui::Margin::ZERO).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (idx, device) in devices.iter().enumerate() {
                if idx > 0 {
                    divider_line(ui, self.theme.border, 14.0);
                }
                self.device_row(ui, device);
            }
        });
    }

    fn render_device_groups(
        &mut self,
        ui: &mut egui::Ui,
        active_adapter: Option<&AdapterInfo>,
        t: &Theme,
    ) {
        let list_height = (ui.available_height() - 56.0).max(90.0);
        egui::ScrollArea::vertical()
            .max_height(list_height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                let active = self.snapshot.active_adapter_path.as_deref();
                let query = self.search.trim().to_lowercase();
                let devices: Vec<_> = self
                    .snapshot
                    .devices
                    .iter()
                    .filter(|d| active == Some(d.adapter_path.as_str()))
                    .filter(|d| {
                        query.is_empty()
                            || d.display_name().to_lowercase().contains(&query)
                            || d.address.to_lowercase().contains(&query)
                    })
                    .cloned()
                    .collect();

                if !query.is_empty() && devices.is_empty() {
                    card_frame(t, t.border, egui::Margin::symmetric(14, 14)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::containers::Sides::new().shrink_left().show(
                            ui,
                            |ui| {
                                ui.label(
                                    egui::RichText::new(self.language.text(
                                        "Nenhum dispositivo corresponde à busca.",
                                        "No devices match this search.",
                                    ))
                                    .size(13.0)
                                    .color(t.muted),
                                );
                            },
                            |ui| {
                                if pill_button(
                                    ui,
                                    t,
                                    self.language.text("Limpar", "Clear"),
                                    PillTone::Neutral,
                                    true,
                                )
                                .clicked()
                                {
                                    self.search.clear();
                                }
                            },
                        );
                    });
                    return;
                }

                let connected: Vec<_> = devices.iter().filter(|d| d.connected).cloned().collect();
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

                if !connected.is_empty() {
                    self.render_section(
                        ui,
                        self.language.text("Conectados", "Connected devices"),
                        &connected,
                        true,
                        true,
                        false,
                        None,
                    );
                    ui.add_space(6.0);
                }
                if !paired.is_empty() {
                    self.render_section(
                        ui,
                        self.language.text("Pareados", "Paired devices"),
                        &paired,
                        false,
                        false,
                        false,
                        None,
                    );
                    ui.add_space(6.0);
                }
                let empty_nearby = if !self.snapshot.bluez_available {
                    self.language.text(
                        "O Bluetooth está indisponível no momento.",
                        "Bluetooth is currently unavailable.",
                    )
                } else if active_adapter.is_none() {
                    self.language.text(
                        "Conecte um adaptador Bluetooth para começar.",
                        "Connect a Bluetooth adapter to get started.",
                    )
                } else if !active_adapter.is_some_and(|a| a.powered) {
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
                self.render_section(
                    ui,
                    self.language
                        .text("Dispositivos próximos", "Nearby devices"),
                    &nearby,
                    false,
                    false,
                    self.snapshot.scan_active,
                    Some(empty_nearby),
                );
            });
    }

    fn render_footer(
        &mut self,
        ui: &mut egui::Ui,
        active_adapter: Option<&AdapterInfo>,
        t: &Theme,
    ) {
        divider_line(ui, t.border, 0.0);
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let foot_label = active_adapter
                .map(|a| {
                    let iface = a
                        .path
                        .rsplit('/')
                        .next()
                        .filter(|p| !p.is_empty())
                        .unwrap_or("bluetooth");
                    if a.alias.is_empty() || a.alias.eq_ignore_ascii_case(iface) {
                        format!("Bluetooth · {iface}")
                    } else {
                        format!("{iface} · {}", a.alias)
                    }
                })
                .unwrap_or_else(|| "Bluetooth".to_owned());
            ui.label(egui::RichText::new(foot_label).size(12.0).color(t.muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let scanning = self.snapshot.scan_active && self.snapshot.scan_owned_by_lume;
                let can_scan = scanning || active_adapter.is_some_and(|a| a.powered);
                let (label, tone) = if scanning {
                    (
                        self.language.text("Parar busca", "Stop discovery"),
                        PillTone::Accent,
                    )
                } else {
                    (
                        self.language.text("Buscar dispositivos", "Find devices"),
                        PillTone::Neutral,
                    )
                };
                if pill_button(ui, t, label, tone, can_scan).clicked() {
                    self.send(Command::Scan(!scanning));
                }
            });
        });
    }

    fn render_dialogs(&mut self, ctx: &egui::Context, t: &Theme) {
        if let Some((path, name)) = self.rename.clone() {
            let (mut open, mut save, mut cancel) = (true, false, false);
            modal_window(
                self.language.text("Renomear dispositivo", "Rename device"),
                &mut open,
                ctx,
                |ui| {
                    ui.label(egui::RichText::new(&name).size(13.0).color(t.muted));
                    ui.text_edit_singleline(&mut self.rename_value);
                    ui.horizontal(|ui| {
                        cancel = pill_button(
                            ui,
                            t,
                            self.language.text("Cancelar", "Cancel"),
                            PillTone::Neutral,
                            true,
                        )
                        .clicked();
                        save = pill_button(
                            ui,
                            t,
                            self.language.text("Salvar", "Save"),
                            PillTone::Accent,
                            !self.rename_value.trim().is_empty(),
                        )
                        .clicked();
                    });
                },
            );
            if save {
                self.send(Command::Rename(path, self.rename_value.clone()));
            }
            if !open || cancel || save {
                self.rename = None;
            }
        }

        if let Some((path, name)) = self.forget.clone() {
            let (mut open, mut confirm, mut cancel) = (true, false, false);
            modal_window(
                self.language.text("Esquecer dispositivo", "Forget device"),
                &mut open,
                ctx,
                |ui| {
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
                        cancel = pill_button(
                            ui,
                            t,
                            self.language.text("Cancelar", "Cancel"),
                            PillTone::Neutral,
                            true,
                        )
                        .clicked();
                        confirm = pill_button(
                            ui,
                            t,
                            self.language.text("Esquecer", "Forget"),
                            PillTone::Danger,
                            true,
                        )
                        .clicked();
                    });
                },
            );
            if confirm {
                self.send(Command::Forget(path));
            }
            if !open || cancel || confirm {
                self.forget = None;
            }
        }

        if let Some(prompt) = self.snapshot.active_prompt.clone() {
            let mut open = true;
            let mut reply: Option<AgentReply> = None;
            let lang = self.language;
            modal_window(
                lang.text("Confirmação Bluetooth", "Bluetooth confirmation"),
                &mut open,
                ctx,
                |ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "{} · {}",
                            prompt.device_name, prompt.device_address
                        ))
                        .family(semibold_family())
                        .color(t.fg),
                    );
                    match prompt.auth {
                        AuthRequestKind::RequestPinCode | AuthRequestKind::RequestPasskey => {
                            let is_pin = matches!(prompt.auth, AuthRequestKind::RequestPinCode);
                            ui.label(if is_pin {
                                lang.text(
                                    "Digite o PIN solicitado pelo dispositivo.",
                                    "Enter the PIN requested by the device.",
                                )
                            } else {
                                lang.text("Digite a chave numérica.", "Enter the passkey.")
                            });
                            ui.add(egui::TextEdit::singleline(&mut self.pin).password(true));
                            if pill_button(
                                ui,
                                t,
                                lang.text("Confirmar", "Confirm"),
                                PillTone::Accent,
                                true,
                            )
                            .clicked()
                            {
                                if is_pin {
                                    reply =
                                        Some(AgentReply::PinCode(std::mem::take(&mut self.pin)));
                                } else if let Ok(n) = self.pin.parse::<u32>() {
                                    self.pin.clear();
                                    reply = Some(AgentReply::Passkey(n));
                                }
                            }
                        }
                        AuthRequestKind::RequestConfirmation { passkey } => {
                            ui.label(format!(
                                "{}: {passkey:06}",
                                lang.text(
                                    "Confirme se o código corresponde",
                                    "Confirm the code matches"
                                )
                            ));
                            ui.horizontal(|ui| {
                                if pill_button(
                                    ui,
                                    t,
                                    lang.text("Confirmar", "Confirm"),
                                    PillTone::Accent,
                                    true,
                                )
                                .clicked()
                                {
                                    reply = Some(AgentReply::Accept);
                                }
                                if pill_button(
                                    ui,
                                    t,
                                    lang.text("Recusar", "Reject"),
                                    PillTone::Danger,
                                    true,
                                )
                                .clicked()
                                {
                                    reply = Some(AgentReply::Reject);
                                }
                            });
                        }
                        AuthRequestKind::DisplayPinCode { ref pincode } => {
                            ui.label(
                                egui::RichText::new(format!("PIN: {pincode}"))
                                    .family(semibold_family())
                                    .size(16.0),
                            );
                            if pill_button(
                                ui,
                                t,
                                lang.text("Entendi", "OK"),
                                PillTone::Accent,
                                true,
                            )
                            .clicked()
                            {
                                reply = Some(AgentReply::Accept);
                            }
                        }
                        AuthRequestKind::DisplayPasskey { passkey, .. } => {
                            ui.label(
                                egui::RichText::new(format!("Código: {passkey:06}"))
                                    .family(semibold_family())
                                    .size(16.0),
                            );
                            if pill_button(
                                ui,
                                t,
                                lang.text("Entendi", "OK"),
                                PillTone::Accent,
                                true,
                            )
                            .clicked()
                            {
                                reply = Some(AgentReply::Accept);
                            }
                        }
                        _ => {
                            ui.label(lang.text(
                                "Autorizar solicitação do dispositivo?",
                                "Authorize this device request?",
                            ));
                            if pill_button(
                                ui,
                                t,
                                lang.text("Autorizar", "Authorize"),
                                PillTone::Accent,
                                true,
                            )
                            .clicked()
                            {
                                reply = Some(AgentReply::Accept);
                            }
                        }
                    }
                    if pill_button(
                        ui,
                        t,
                        lang.text("Cancelar pareamento", "Cancel pairing"),
                        PillTone::Neutral,
                        true,
                    )
                    .clicked()
                    {
                        reply = Some(AgentReply::Cancel);
                    }
                },
            );
            if !open {
                reply = Some(AgentReply::Cancel);
            }
            if let Some(auth_reply) = reply {
                self.send(Command::Auth(prompt.request_id, auth_reply));
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.drain_events(&ctx);

        let t = self.theme.clone();
        t.apply_visuals(&ctx);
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
                self.render_header(ui, active_adapter.as_ref(), &t);
                self.render_search_bar(ui, &t);
                divider_line(ui, t.border, 0.0);
                if let Some(adapter) = &active_adapter {
                    self.render_power_card(ui, adapter, &t);
                }
                self.render_banners(ui, active_adapter.is_some(), &t);
                self.render_device_groups(ui, active_adapter.as_ref(), &t);
                self.render_footer(ui, active_adapter.as_ref(), &t);
            });

        self.render_dialogs(&ctx, &t);
    }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let scenario = args
        .iter()
        .find_map(|a| a.strip_prefix("--mock-state=").map(str::to_owned));
    let mock = args.iter().any(|a| a == "--mock") || scenario.is_some();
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
    use backend::{activation_path_in, apply_mock_command, mock_snapshot};
    use lume_bluetooth_core::DeviceCategory;
    use theme::c;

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
    fn row_presentation_derives_status_and_primary_action() {
        let state = mock_snapshot();
        assert_eq!(row_action(&state.devices[0], None), RowAction::Disconnect);
        assert_eq!(
            row_subtitle(&state.devices[0], None, Language::PtBr),
            ("Conectado".into(), true)
        );
        assert_eq!(row_action(&state.devices[1], None), RowAction::Connect);
        assert_eq!(
            row_action(&state.devices[1], Some(OperationKind::Connect)),
            RowAction::Busy
        );
        assert_eq!(
            row_subtitle(
                &state.devices[1],
                Some(OperationKind::Connect),
                Language::En
            ),
            ("Connecting…".into(), true)
        );
        assert_eq!(row_action(&state.devices[2], None), RowAction::Pair);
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
