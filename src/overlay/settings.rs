//! Ajustes, con su propio panel: reparto de las ventanas abiertas y opciones generales.

use super::widgets::{self, BG, BRIGHT, CARD, LINE, MUTED, Pill, SOFT, SURFACE};
use super::{Overlay, Request, Settings, mark};
use crate::config::{self, DockSize, Mode};
use crate::daemon;
use crate::model::Space;
use crate::theme;
use crate::win;
use eframe::egui::{
    self, Align, Color32, CornerRadius, Id, Key, Layout, Rect, RichText, Sense, Stroke, StrokeKind, UiBuilder, pos2, vec2,
};
use std::time::{Duration, Instant};

const WIDTH: f32 = 880.0;
const HEIGHT: f32 = 740.0;
const PADDING: f32 = 28.0;

pub(super) fn monitor_combo(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    value: &mut u8,
    choices: std::ops::RangeInclusive<u8>,
) {
    let name = |m: u8| match m {
        0 => "Donde esté el ratón",
        1 => "1 (izquierda)",
        _ => "2 (derecha)",
    };
    egui::ComboBox::from_id_salt(id)
        .selected_text(name(*value))
        .show_ui(ui, |ui| {
            for m in choices {
                ui.selectable_value(value, m, name(m));
            }
        });
}

/// Qué hacer con una tecla mientras se graba un atajo.
#[derive(Debug, PartialEq)]
pub(super) enum Recorded {
    Cancel,
    Clear,
    Combo(String),
    /// Falta un modificador o la tecla no sirve: se sigue esperando.
    Ignore,
}

pub(super) fn record(key: Key, modifiers: egui::Modifiers) -> Recorded {
    let held = [(modifiers.ctrl, "Ctrl"), (modifiers.alt, "Alt"), (modifiers.shift, "Shift")];
    let mut parts: Vec<&str> = held.iter().filter(|m| m.0).map(|m| m.1).collect();
    if parts.is_empty() {
        return match key {
            Key::Escape => Recorded::Cancel,
            Key::Delete | Key::Backspace => Recorded::Clear,
            _ => Recorded::Ignore,
        };
    }
    parts.push(key.name());
    let combo = parts.join("+");
    match config::parse_hotkey(&combo) {
        Ok(_) => Recorded::Combo(combo),
        Err(_) => Recorded::Ignore,
    }
}

/// Fila redondeada de los ajustes: texto a la izquierda y un control a la derecha.
fn row(ui: &mut egui::Ui, width: f32, label: &str, control: impl FnOnce(&mut egui::Ui)) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 48.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(24), CARD);
    let inner = rect.shrink2(vec2(16.0, 8.0)).with_max_x(rect.right() - 8.0);
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::right_to_left(Align::Center)));
    control(&mut child);
    child.with_layout(Layout::left_to_right(Align::Center), |ui| {
        let text = RichText::new(label).size(14.0).color(SOFT);
        ui.add(egui::Label::new(text).truncate());
    });
}

impl Overlay {
    /// Devuelve lo pedido y si se ha hecho clic fuera del panel.
    pub(super) fn settings_panel(&mut self, ui: &mut egui::Ui, t: f32) -> (Option<Request>, bool) {
        let screen = ui.max_rect();
        let size = vec2((screen.width() - 48.0).min(WIDTH), (screen.height() - 48.0).min(HEIGHT));
        let panel = Rect::from_center_size(screen.center() + vec2(0.0, (1.0 - t) * 18.0), size);
        let outside = ui.interact(screen, Id::unique("backdrop"), Sense::click());
        ui.interact(panel, Id::unique("panel"), Sense::click());
        ui.painter()
            .rect_filled(screen, 0.0, Color32::from_black_alpha((165.0 * t) as u8));
        ui.set_opacity(t);
        widgets::card(ui.painter(), panel, 32);
        let mut request = self.keyboard(ui.ctx());
        ui.multiply_opacity(super::ease(self.progress(self.view_age, super::FADE_IN)));

        let inner = panel.shrink(PADDING);
        let footer = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 40.0), inner.max);
        let line = footer.top() - 20.0;
        ui.painter().hline(inner.x_range(), line, Stroke::new(1.0, LINE));

        let top = Rect::from_min_max(inner.min, pos2(inner.right(), line - 8.0));
        let mut body = ui.new_child(UiBuilder::new().max_rect(top).layout(Layout::top_down(Align::Min)));
        body.spacing_mut().item_spacing = vec2(8.0, 8.0);
        body.horizontal(|ui| {
            ui.label(RichText::new("Ajustes").font(theme::semibold(22.0)).color(BRIGHT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::pill(ui, "Volver a sesiones", Pill::Quiet, 40.0, false).clicked() {
                    self.show_settings(None);
                }
            });
        });
        body.add_space(12.0);
        let mut tab = self.settings.unwrap_or(Settings::General);
        let tabs = [(Settings::Windows, "Ventanas"), (Settings::General, "General")];
        if widgets::segmented(&mut body, &mut tab, &tabs, "Secciones de ajustes") && self.leaving.is_none() {
            self.settings = Some(tab);
            self.recording = None;
        }
        body.add_space(12.0);
        egui::ScrollArea::vertical()
            .id_salt(("settings", tab == Settings::Windows))
            .auto_shrink(false)
            .show(&mut body, |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                match tab {
                    Settings::Windows => self.windows(ui),
                    Settings::General => self.general(ui),
                }
            });

        let mut bar = ui.new_child(UiBuilder::new().max_rect(footer).layout(Layout::right_to_left(Align::Center)));
        let label = if self.current().is_some() {
            "Guardar sesión"
        } else {
            "Guardar como sesión"
        };
        let idle = self.saving.is_none() && self.running;
        bar.add_enabled_ui(idle, |ui| {
            if widgets::pill(ui, label, Pill::Primary, 40.0, false).clicked() {
                request = Some(Request::SaveCurrent);
            }
        });
        // Solo se escribe algo si hay un aviso o se está guardando.
        if !self.running || self.saving.is_some() || self.message.is_some() {
            bar.with_layout(Layout::left_to_right(Align::Center), |ui| self.status_line(ui));
        }
        (request, outside.clicked())
    }

    fn windows(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width() - 12.0;
        let sessions: Vec<(String, Color32)> = self
            .config
            .scenes
            .iter()
            .map(|s| (s.name.clone(), mark::accent(s).0))
            .collect();
        let open: Vec<(isize, u32, Space)> = self
            .state
            .windows
            .iter()
            .filter(|w| win::exists(w.hwnd, w.pid))
            .map(|w| (w.hwnd, w.pid, w.space.clone()))
            .collect();
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.allocate_ui_with_layout(vec2(width - 242.0, 18.0), Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_width(width - 242.0);
                widgets::heading(ui, "Ventana");
            });
            widgets::heading(ui, "Sesión");
        });
        if open.is_empty() {
            ui.label(RichText::new("No hay ventanas abiertas.").color(MUTED));
        }
        for (hwnd, pid, space) in open {
            let title = win::title(hwnd);
            if title.is_empty() {
                continue;
            }
            let program = win::exe_name(pid);
            let (rect, _) = ui.allocate_exact_size(vec2(width, 56.0), Sense::hover());
            if ui.rect_contains_pointer(rect) {
                ui.painter().rect_filled(rect, CornerRadius::same(20), CARD);
            }
            let center = pos2(rect.left() + 32.0, rect.center().y);
            ui.painter().circle_filled(center, 20.0, SURFACE);
            let initial = program
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_default();
            ui.painter()
                .text(center, egui::Align2::CENTER_CENTER, initial, theme::semibold(15.0), SOFT);
            let text = Rect::from_min_max(
                pos2(rect.left() + 64.0, rect.top() + 9.0),
                pos2(rect.right() - 238.0, rect.bottom() - 4.0),
            );
            let mut names = ui.new_child(UiBuilder::new().max_rect(text).layout(Layout::top_down(Align::Min)));
            names.spacing_mut().item_spacing.y = 0.0;
            let main = RichText::new(&title).font(theme::semibold(14.5)).color(BRIGHT);
            names.add(egui::Label::new(main).truncate());
            names.add(egui::Label::new(RichText::new(&program).size(12.5).color(MUTED)).truncate());

            let (current, dot) = match &space {
                Space::Desktop => ("Sin sesión".to_owned(), None),
                Space::Scene(name) => (name.clone(), sessions.iter().find(|s| &s.0 == name).map(|s| s.1)),
            };
            let at = Rect::from_min_size(pos2(rect.right() - 222.0, rect.center().y - 20.0), vec2(210.0, 40.0));
            let mut pick = ui.new_child(UiBuilder::new().max_rect(at).layout(Layout::left_to_right(Align::Center)));
            let style = pick.style_mut();
            style.spacing.interact_size.y = 40.0;
            style.spacing.button_padding = vec2(14.0, 8.0);
            let looks = &mut style.visuals.widgets;
            for widget in [&mut looks.inactive, &mut looks.hovered, &mut looks.active, &mut looks.open] {
                widget.corner_radius = CornerRadius::same(20);
                widget.weak_bg_fill = SURFACE;
                widget.bg_fill = SURFACE;
            }
            let mut chosen: Option<Option<String>> = None;
            let combo = egui::ComboBox::from_id_salt(("window", hwnd))
                .width(210.0)
                .selected_text(format!("      {current}"))
                .show_ui(&mut pick, |ui| {
                    if ui.selectable_label(space == Space::Desktop, "Sin sesión").clicked() {
                        chosen = Some(None);
                    }
                    for (name, _) in &sessions {
                        let on = space == Space::Scene(name.clone());
                        if ui.selectable_label(on, name).clicked() {
                            chosen = Some(Some(name.clone()));
                        }
                    }
                });
            let label = format!("Sesión de {title}");
            // Como botón: egui no atiende «desplegar», que es lo único que ofrece un combo a un lector de pantalla.
            combo
                .response
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
            let mark_at = pos2(combo.response.rect.left() + 19.0, combo.response.rect.center().y);
            match dot {
                Some(color) => ui.painter().circle_filled(mark_at, 5.0, color),
                None => ui.painter().circle_stroke(mark_at, 4.5, Stroke::new(1.5, MUTED)),
            };
            if let Some(target) = chosen {
                let command = match target {
                    Some(name) => format!("assign {hwnd} {name}"),
                    None => format!("assign {hwnd}"),
                };
                daemon::send(&command);
                // Releer pronto para reflejar el cambio.
                self.state_read = Instant::now() - Duration::from_millis(300);
            }
        }
    }

    fn general(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width() - 12.0;
        let half = (width - 12.0) / 2.0;
        widgets::heading(ui, "Modo de uso");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            for (mode, title, help) in [
                (
                    Mode::Completo,
                    "Completo",
                    "Panel central con búsqueda y edición del contenido. Guardas tú.",
                ),
                (
                    Mode::Dock,
                    "Dock lateral",
                    "Iconos a la derecha. Cada sesión se guarda al salir de ella.",
                ),
            ] {
                let (rect, response) = ui.allocate_exact_size(vec2(half, 82.0), Sense::click());
                let on = self.config.mode == mode;
                response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, title));
                let fill = if response.hovered() { SURFACE } else { CARD };
                let border = if on {
                    BRIGHT
                } else if response.has_focus() {
                    MUTED
                } else {
                    Color32::TRANSPARENT
                };
                ui.painter().rect(
                    rect,
                    CornerRadius::same(24),
                    fill,
                    Stroke::new(1.5, border),
                    StrokeKind::Inside,
                );
                let dot = rect.left_top() + vec2(26.0, 26.0);
                let ring = if on { BRIGHT } else { widgets::DASH };
                ui.painter().circle_stroke(dot, 9.25, Stroke::new(1.5, ring));
                if on {
                    ui.painter().circle_filled(dot, 5.0, BRIGHT);
                }
                let text = Rect::from_min_max(rect.min + vec2(50.0, 14.0), rect.max - vec2(14.0, 8.0));
                let mut inside = ui.new_child(UiBuilder::new().max_rect(text).layout(Layout::top_down(Align::Min)));
                inside.spacing_mut().item_spacing.y = 3.0;
                let title = RichText::new(title).font(theme::semibold(14.5)).color(BRIGHT);
                inside.add(egui::Label::new(title).selectable(false));
                let help = RichText::new(help).size(12.5).color(MUTED);
                inside.add(egui::Label::new(help).wrap().selectable(false));
                if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.config.mode = mode;
                }
            }
        });
        if self.config.mode == Mode::Dock {
            ui.add_space(14.0);
            widgets::heading(ui, "Tamaño del dock");
            let sizes = [
                (DockSize::Mini, "Mini"),
                (DockSize::Pequeno, "Pequeño"),
                (DockSize::Mediano, "Mediano"),
                (DockSize::Grande, "Grande"),
            ];
            widgets::segmented(ui, &mut self.config.dock_size, &sizes, "Tamaño del dock");
        }
        ui.add_space(14.0);
        widgets::heading(ui, "Atajos");
        let keys = [
            "Mostrar u ocultar las sesiones",
            "Abrir para guardar, o cerrar",
            "Mostrar todas las ventanas",
        ];
        egui::Grid::new("hotkeys").spacing([12.0, 8.0]).show(ui, |ui| {
            for (i, label) in keys.into_iter().enumerate() {
                let value = self.hotkey(i).clone();
                let recording = self.recording == Some(i);
                let shown = match (recording, value.is_empty()) {
                    (true, _) => "Pulsa las teclas…".to_owned(),
                    (false, true) => "Sin atajo".to_owned(),
                    (false, false) => value.replace("Space", "Espacio"),
                };
                row(ui, half, label, |ui| {
                    let ink = if recording { BG } else { widgets::QUIET };
                    let fill = if recording { BRIGHT } else { SURFACE };
                    let button = egui::Button::new(RichText::new(shown).size(12.5).color(ink))
                        .fill(fill)
                        .stroke(Stroke::new(1.0, LINE))
                        .corner_radius(CornerRadius::same(16))
                        .min_size(vec2(32.0, 32.0));
                    let response = ui.add(button);
                    let name = format!("Cambiar atajo: {label}");
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                    if response.clicked() {
                        self.recording = (!recording).then_some(i);
                    }
                });
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        let help = "Pulsa un atajo para cambiarlo: Esc cancela y Suprimir lo quita. Evita Ctrl+Alt: en teclado \
                    español es AltGr.";
        ui.label(RichText::new(help).size(12.0).color(MUTED));
        ui.add_space(14.0);
        widgets::heading(ui, "Aplicación");
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let mut animations = self.config.animations;
            row(ui, half, "Animaciones", |ui| {
                widgets::switch(ui, &mut animations, BRIGHT, BG, "Animaciones");
            });
            if animations != self.config.animations {
                self.config.animations = animations;
                self.apply_animations(ui.ctx());
            }
            let mut autostart = self.autostart;
            row(ui, half, "Iniciar spacedd con Windows", |ui| {
                widgets::switch(ui, &mut autostart, BRIGHT, BG, "Iniciar spacedd con Windows");
            });
            if autostart != self.autostart {
                self.autostart = autostart;
                if let Err(e) = win::set_autostart(autostart) {
                    self.message = Some((e, true));
                    self.autostart = win::autostart();
                }
            }
        });
    }

    /// El atajo número `i` de la lista de ajustes.
    pub(super) fn hotkey(&mut self, i: usize) -> &mut String {
        let h = &mut self.config.hotkeys;
        match i {
            0 => &mut h.overlay,
            1 => &mut h.save,
            _ => &mut h.restore,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Modifiers;

    #[test]
    fn records_only_usable_shortcuts() {
        let alt_shift = Modifiers {
            alt: true,
            shift: true,
            ..Modifiers::NONE
        };
        assert_eq!(record(Key::Space, alt_shift), Recorded::Combo("Alt+Shift+Space".into()));
        assert_eq!(record(Key::F4, alt_shift), Recorded::Combo("Alt+Shift+F4".into()));
        assert_eq!(record(Key::Num3, Modifiers::ALT), Recorded::Combo("Alt+3".into()));
        assert_eq!(record(Key::ArrowLeft, Modifiers::ALT), Recorded::Combo("Alt+Left".into()));
        assert_eq!(record(Key::A, Modifiers::NONE), Recorded::Ignore);
        assert_eq!(record(Key::Comma, Modifiers::ALT), Recorded::Ignore);
        assert_eq!(record(Key::Escape, Modifiers::NONE), Recorded::Cancel);
        assert_eq!(record(Key::Delete, Modifiers::NONE), Recorded::Clear);
    }
}
