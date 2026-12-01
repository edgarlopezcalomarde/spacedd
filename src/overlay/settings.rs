//! Ajustes: barra lateral con las secciones y las sesiones, y la página elegida a su lado.

use super::processes::Moving;
use super::widgets::{self, BG, BRIGHT, CARD, LINE, MUTED, QUIET, RAISED, SOFT, SURFACE};
use super::{Overlay, Request, Settings, Slot, mark};
use crate::config::{self, DockSize, Mode};
use crate::model::Space;
use crate::theme;
use crate::win;
use eframe::egui::{
    self, Align, Color32, CornerRadius, Id, Key, Layout, Modifiers, Rect, Response, RichText, Sense, Stroke, StrokeKind,
    UiBuilder, pos2, vec2,
};
use std::collections::HashSet;

const WIDTH: f32 = 1080.0;
const HEIGHT: f32 = 720.0;
const SIDEBAR: f32 = 232.0;
const RADIUS: u8 = 20;

/// Una sesión que se arrastra para cambiarla de sitio.
struct Reorder(u64);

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

pub(super) fn record(key: Key, modifiers: Modifiers) -> Recorded {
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

/// Lo que se dibuja a la izquierda de una entrada de la barra.
enum Leading<'a> {
    Glyph(&'a [&'a [[f32; 2]]]),
    Desktop,
    Session(u64),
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
        widgets::card(ui.painter(), panel, RADIUS);
        let side = Rect::from_min_size(panel.min, vec2(SIDEBAR, panel.height()));
        let corners = CornerRadius {
            nw: RADIUS,
            sw: RADIUS,
            ne: 0,
            se: 0,
        };
        ui.painter().rect_filled(side.shrink(1.0), corners, CARD);
        ui.painter().vline(side.right(), panel.y_range(), Stroke::new(1.0, LINE));

        let mut request = self.keyboard(ui.ctx());
        ui.multiply_opacity(super::ease(self.progress(self.view_age, super::FADE_IN)));
        let page = self.settings.unwrap_or(Settings::Processes);

        let builder = UiBuilder::new()
            .max_rect(side.shrink2(vec2(12.0, 20.0)))
            .layout(Layout::top_down(Align::Min));
        let mut bar = ui.new_child(builder.ui_stack_info(theme::on(CARD)));
        bar.set_clip_rect(side);
        request = self.sidebar(&mut bar, page).or(request);

        let main = Rect::from_min_max(pos2(side.right(), panel.top()), panel.max).shrink2(vec2(24.0, 20.0));
        // El pie solo existe si hay algo que contar.
        let status = !self.running || self.saving.is_some() || self.message.is_some();
        let body = main.with_max_y(main.bottom() - if status { 34.0 } else { 0.0 });
        let builder = UiBuilder::new().max_rect(body).layout(Layout::top_down(Align::Min));
        let mut content = ui.new_child(builder.ui_stack_info(theme::on(BG)));
        content.set_clip_rect(body.expand(4.0));
        content.spacing_mut().item_spacing = vec2(8.0, 8.0);
        content.visuals_mut().extreme_bg_color = BG;
        let from_page = match page {
            Settings::Processes => {
                self.processes_page(&mut content);
                None
            }
            Settings::General => {
                self.general(&mut content);
                None
            }
            Settings::Session(key) => self.session_page(&mut content, key),
        };
        request = request.or(from_page);

        let close = Rect::from_min_size(pos2(main.right() - 70.0, main.top() + 6.0), vec2(70.0, 28.0));
        let mut corner = ui.new_child(UiBuilder::new().max_rect(close).layout(Layout::right_to_left(Align::Center)));
        if close_button(&mut corner).clicked() {
            self.show_settings(None);
        }
        theme::keycap(&mut corner, "Esc");

        if status {
            let footer = main.with_min_y(main.bottom() - 28.0);
            let mut line = ui.new_child(UiBuilder::new().max_rect(footer).layout(Layout::left_to_right(Align::Center)));
            self.status_line(&mut line);
        }
        drag_preview(ui.ctx());
        (request, outside.clicked())
    }

    fn go(&mut self, page: Settings) {
        if self.leaving.is_none() {
            self.settings = Some(page);
            self.recording = None;
            self.confirm_delete = None;
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, page: Settings) -> Option<Request> {
        let mut request = None;
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.label(RichText::new("Ajustes").font(theme::semibold(20.0)).color(BRIGHT));
        });
        ui.add_space(12.0);
        let activity: &[&[[f32; 2]]] = &[&[[3., 12.], [7., 12.], [10., 5.], [14., 19.], [17., 12.], [21., 12.]]];
        let rails: &[&[[f32; 2]]] = &[
            &[[4., 7.], [20., 7.]],
            &[[4., 12.], [20., 12.]],
            &[[4., 17.], [20., 17.]],
            &[[15., 5.], [15., 9.]],
            &[[8., 10.], [8., 14.]],
            &[[13., 15.], [13., 19.]],
        ];
        for (target, label, icon) in [
            (Settings::Processes, "Procesos", activity),
            (Settings::General, "General", rails),
        ] {
            if self
                .entry(ui, Leading::Glyph(icon), label, "", page == target, false)
                .clicked()
            {
                self.go(target);
            }
        }
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            widgets::heading(ui, "Sesiones");
        });
        ui.add_space(4.0);
        let current = self.current().map(|s| s.key);
        // (identidad, nombre guardado, nombre en edición)
        let scenes: Vec<(u64, String, String)> = self
            .config
            .scenes
            .iter()
            .map(|s| {
                let saved = self.persisted.scenes.iter().find(|p| p.key == s.key);
                (
                    s.key,
                    saved.map_or_else(|| s.name.clone(), |p| p.name.clone()),
                    s.name.clone(),
                )
            })
            .collect();
        let mut moved = None;
        egui::ScrollArea::vertical()
            .id_salt("settings-sessions")
            .max_height((ui.available_height() - 48.0).max(80.0))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let count = self.programs_in(&Space::Desktop);
                let desktop = self.entry(ui, Leading::Desktop, "Sin sesión", &count, false, false);
                if let Some(drop) = dropped::<Moving>(&desktop) {
                    self.move_windows(&drop.windows, None);
                } else if desktop.clicked() {
                    self.go(Settings::Processes);
                }
                for (index, (key, saved, name)) in scenes.iter().enumerate() {
                    let count = self.programs_in(&Space::Scene(saved.clone()));
                    let on = page == Settings::Session(*key);
                    let response = self.entry(ui, Leading::Session(*key), name, &count, on, current == Some(*key));
                    response.dnd_set_drag_payload(Reorder(*key));
                    if let Some(drop) = dropped::<Moving>(&response) {
                        self.move_windows(&drop.windows, Some(saved));
                    } else if let Some(drop) = dropped::<Reorder>(&response) {
                        moved = Some((drop.0, index));
                    } else if response.clicked() {
                        self.go(Settings::Session(*key));
                    }
                    // Con el teclado: Alt y las flechas.
                    if response.has_focus() {
                        let step = ui.input_mut(|i| {
                            i32::from(i.consume_key(Modifiers::ALT, Key::ArrowDown))
                                - i32::from(i.consume_key(Modifiers::ALT, Key::ArrowUp))
                        });
                        if step != 0 {
                            let to = (index as i32 + step).clamp(0, scenes.len() as i32 - 1);
                            moved = Some((*key, to as usize));
                            self.focus = Some(response.id);
                        }
                    }
                }
            });
        if let Some((key, to)) = moved {
            reorder(&mut self.config.scenes, |s| s.key == key, to);
        }
        let plus: &[&[[f32; 2]]] = &[&[[12., 5.], [12., 19.]], &[[5., 12.], [19., 12.]]];
        ui.add_space(4.0);
        if self
            .entry(ui, Leading::Glyph(plus), "Nueva sesión", "", false, false)
            .clicked()
        {
            request = Some(Request::NewEmpty(None));
        }
        request
    }

    /// Programas con ventanas en un espacio, para la barra.
    fn programs_in(&self, space: &Space) -> String {
        let pids: HashSet<u32> = self
            .state
            .windows
            .iter()
            .filter(|w| &w.space == space && win::exists(w.hwnd, w.pid))
            .map(|w| w.pid)
            .collect();
        pids.len().to_string()
    }

    /// Entrada de la barra lateral.
    fn entry(
        &mut self,
        ui: &mut egui::Ui,
        leading: Leading,
        label: &str,
        count: &str,
        selected: bool,
        current: bool,
    ) -> Response {
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click_and_drag());
        let state = if current { ", sesión actual" } else { "" };
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, format!("{label}{state}")));
        let dropping = response.dnd_hover_payload::<Moving>().is_some()
            && matches!(leading, Leading::Desktop | Leading::Session(_))
            || response.dnd_hover_payload::<Reorder>().is_some() && matches!(leading, Leading::Session(_));
        let fill = if selected {
            RAISED
        } else if response.hovered() || dropping {
            SURFACE
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, CornerRadius::same(10), fill);
        if dropping {
            let stroke = Stroke::new(1.5, BRIGHT);
            ui.painter()
                .rect_stroke(rect, CornerRadius::same(10), stroke, StrokeKind::Inside);
        } else if response.has_focus() {
            let stroke = Stroke::new(2.0, BRIGHT);
            ui.painter()
                .rect_stroke(rect, CornerRadius::same(10), stroke, StrokeKind::Inside);
        }
        let at = pos2(rect.left() + 20.0, rect.center().y);
        match leading {
            Leading::Glyph(lines) => widgets::glyph(ui.painter(), at, 16.0, 1.8, SOFT, lines),
            Leading::Desktop => {
                ui.painter().circle_filled(at, 11.0, RAISED);
                mark::paint_desktop_glyph(ui.painter(), at, 14.0, BRIGHT);
            }
            Leading::Session(key) => {
                if let Some(scene) = self.config.scenes.iter().find(|s| s.key == key) {
                    mark::paint_round(ui.painter(), at, 11.0, scene, &mut self.images);
                }
            }
        }
        let right = ui.painter().text(
            pos2(rect.right() - 10.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            count,
            theme::regular(12.0),
            MUTED,
        );
        let ink = if selected { BRIGHT } else { QUIET };
        let font = if selected {
            theme::semibold(13.5)
        } else {
            theme::regular(13.5)
        };
        let mut job = egui::text::LayoutJob::simple_singleline(label.to_owned(), font, ink);
        let room = right.left() - rect.left() - 40.0 - if current { 22.0 } else { 8.0 };
        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
        let galley = ui.painter().layout_job(job);
        let start = pos2(rect.left() + 40.0, rect.center().y - galley.size().y / 2.0);
        let end = start.x + galley.size().x;
        ui.painter().galley(start, galley, ink);
        if current {
            ui.painter()
                .circle_filled(pos2(end + 10.0, rect.center().y), 3.0, theme::ACCENT);
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    /// Botón con un atajo, que al pulsarlo espera las teclas nuevas.
    pub(super) fn hotkey_button(&mut self, ui: &mut egui::Ui, slot: Slot, label: &str) {
        let value = self.hotkey(slot).map(|h| h.clone()).unwrap_or_default();
        let recording = self.recording == Some(slot);
        let shown = match (recording, value.is_empty()) {
            (true, _) => "Pulsa las teclas…".to_owned(),
            (false, true) => "Sin atajo".to_owned(),
            (false, false) => value.replace("Space", "Espacio"),
        };
        let ink = if recording { BG } else { QUIET };
        let fill = if recording { BRIGHT } else { BG };
        let button = egui::Button::new(RichText::new(shown).size(12.0).color(ink))
            .fill(fill)
            .stroke(Stroke::new(1.0, LINE))
            .corner_radius(CornerRadius::same(8));
        let response = ui.add(button);
        let name = format!("Cambiar atajo: {label}");
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        if response.clicked() {
            self.recording = (!recording).then_some(slot);
        }
    }

    fn general(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "General", "Los cambios se guardan al momento.");
        egui::ScrollArea::vertical()
            .id_salt("settings-general")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.set_max_width(640.0);
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                widgets::heading(ui, "Interfaz");
                widgets::group(ui, |ui| {
                    let help = match self.config.mode {
                        Mode::Completo => "Panel central con búsqueda y edición. Guardas tú.",
                        Mode::Dock => "Iconos a la derecha. Cada sesión se guarda al salir de ella.",
                    };
                    widgets::setting(ui, "Modo de uso", help, |ui| {
                        let modes = [(Mode::Completo, "Completo"), (Mode::Dock, "Dock lateral")];
                        widgets::segmented(ui, &mut self.config.mode, &modes, "Modo de uso");
                    });
                    if self.config.mode == Mode::Dock {
                        widgets::divider(ui);
                        widgets::setting(ui, "Tamaño del dock", "", |ui| {
                            let sizes = [
                                (DockSize::Mini, "Mini"),
                                (DockSize::Pequeno, "Pequeño"),
                                (DockSize::Mediano, "Mediano"),
                                (DockSize::Grande, "Grande"),
                            ];
                            widgets::segmented(ui, &mut self.config.dock_size, &sizes, "Tamaño del dock");
                        });
                    }
                    widgets::divider(ui);
                    let mut animations = self.config.animations;
                    widgets::setting(ui, "Animaciones", "", |ui| {
                        widgets::switch(ui, &mut animations, BRIGHT, BG, "Animaciones");
                    });
                    if animations != self.config.animations {
                        self.config.animations = animations;
                        self.apply_animations(ui.ctx());
                    }
                });
                ui.add_space(8.0);
                widgets::heading(ui, "Atajos");
                widgets::group(ui, |ui| {
                    let labels = [
                        "Mostrar u ocultar las sesiones",
                        "Abrir para guardar, o cerrar",
                        "Mostrar todas las ventanas",
                    ];
                    for (i, label) in labels.into_iter().enumerate() {
                        if i > 0 {
                            widgets::divider(ui);
                        }
                        widgets::setting(ui, label, "", |ui| self.hotkey_button(ui, Slot::Global(i), label));
                    }
                });
                let help = "Pulsa un atajo para cambiarlo: Esc cancela y Suprimir lo quita. Evita Ctrl+Alt: en \
                            teclado español es AltGr.";
                ui.add(egui::Label::new(RichText::new(help).size(12.0).color(MUTED)).wrap());
                ui.add_space(8.0);
                widgets::heading(ui, "Windows");
                widgets::group(ui, |ui| {
                    let mut autostart = self.autostart;
                    widgets::setting(ui, "Iniciar spacedd con Windows", "", |ui| {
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
            });
    }

    /// El atajo de `slot`, si su sesión sigue existiendo.
    pub(super) fn hotkey(&mut self, slot: Slot) -> Option<&mut String> {
        let h = &mut self.config.hotkeys;
        match slot {
            Slot::Global(0) => Some(&mut h.overlay),
            Slot::Global(1) => Some(&mut h.save),
            Slot::Global(_) => Some(&mut h.restore),
            Slot::Session(key) => self.config.scenes.iter_mut().find(|s| s.key == key).map(|s| &mut s.hotkey),
        }
    }
}

/// Lo soltado sobre `response`, si es de ese tipo. Hay que mirarlo antes: egui descarta lo
/// arrastrado aunque se pida otro tipo.
fn dropped<T: std::any::Any + Send + Sync>(response: &Response) -> Option<std::sync::Arc<T>> {
    egui::DragAndDrop::has_payload_of_type::<T>(&response.ctx)
        .then(|| response.dnd_release_payload::<T>())
        .flatten()
}

/// Título de una página, con una línea que la resume.
pub(super) fn page_title(ui: &mut egui::Ui, title: &str, summary: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.label(RichText::new(title).font(theme::semibold(18.0)).color(BRIGHT));
        ui.label(RichText::new(summary).size(12.0).color(MUTED));
    });
    ui.add_space(6.0);
}

fn close_button(ui: &mut egui::Ui) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Cerrar ajustes"));
    if response.hovered() {
        ui.painter().circle_filled(rect.center(), 14.0, SURFACE);
    }
    let cross: &[&[[f32; 2]]] = &[&[[6., 6.], [18., 18.]], &[[18., 6.], [6., 18.]]];
    widgets::glyph(ui.painter(), rect.center(), 18.0, 1.8, SOFT, cross);
    widgets::focus_ring(ui, &response, rect, 14.0);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Lo que se está arrastrando, junto al puntero.
fn drag_preview(ctx: &egui::Context) {
    let Some(moving) = egui::DragAndDrop::payload::<Moving>(ctx) else {
        return;
    };
    let Some(pointer) = ctx.pointer_latest_pos() else { return };
    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    egui::Area::new(Id::unique("drag-preview"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pointer + vec2(14.0, 8.0))
        .interactable(false)
        .show(ctx, |ui| {
            let frame = egui::Frame::new()
                .fill(RAISED)
                .stroke(Stroke::new(1.0, widgets::DASH))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(egui::Margin::symmetric(14, 8));
            frame.show(ui, |ui| {
                let label = RichText::new(&moving.label).font(theme::semibold(13.0)).color(BRIGHT);
                ui.add(egui::Label::new(label).extend());
                let help = RichText::new("Suéltalo sobre una sesión").size(12.0).color(MUTED);
                ui.add(egui::Label::new(help).extend());
            });
        });
}

/// Lleva el elemento que cumple `wanted` a la posición `to`.
fn reorder<T>(list: &mut Vec<T>, wanted: impl Fn(&T) -> bool, to: usize) {
    if let Some(from) = list.iter().position(wanted) {
        let item = list.remove(from);
        list.insert(to.min(list.len()), item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_a_session_to_the_row_it_is_dropped_on() {
        let moved = |what: char, to| {
            let mut list = vec!['a', 'b', 'c'];
            reorder(&mut list, |&c| c == what, to);
            list
        };
        assert_eq!(moved('a', 2), ['b', 'c', 'a']);
        assert_eq!(moved('c', 0), ['c', 'a', 'b']);
        assert_eq!(moved('b', 9), ['a', 'c', 'b']);
        assert_eq!(moved('x', 0), ['a', 'b', 'c']);
    }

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
