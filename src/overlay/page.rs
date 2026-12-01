//! Página de una sesión dentro de los ajustes: nombre, aspecto, comportamiento y lo que abre.

use super::session::{field, manual_content, program, urls};
use super::widgets::{self, BRIGHT, MUTED, Pill, SOFT};
use super::{Overlay, Request, Slot, dock, mark, session_name_id, settings};
use crate::capture;
use crate::config::{Mode, Scene};
use crate::theme;
use eframe::egui::{self, Align, Layout, RichText, Sense, vec2};

/// Ancho a partir del cual la página se reparte en dos columnas.
const TWO_COLUMNS: f32 = 660.0;

/// Ventanas guardadas, cada una plegada hasta que se quiera editar.
fn saved_windows(ui: &mut egui::Ui, editing: &mut bool, scene: &mut Scene, images: &mut mark::Images) {
    let mut gone = None;
    for (i, w) in scene.windows.iter_mut().enumerate() {
        if i > 0 {
            widgets::divider(ui);
        }
        ui.push_id(("saved", i), |ui| {
            // Las apps de la Store no admiten argumentos: no hay nada que desplegar.
            let editable = capture::is_browser(&w.exe) || !w.path.starts_with("shell:");
            let id = ui.make_persistent_id("open");
            let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
            ui.horizontal(|ui| {
                ui.set_height(32.0);
                let (at, toggle) = ui.allocate_exact_size(vec2(20.0, 28.0), Sense::click());
                if editable {
                    let name = format!("Opciones de {}", program(w));
                    toggle.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, &name));
                    widgets::chevron(ui.painter(), at.center(), open);
                    widgets::focus_ring(ui, &toggle, at, 6.0);
                    if toggle.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        open = !open;
                    }
                }
                let (icon, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                super::processes::program_icon(ui, icon, &w.path, &program(w), images);
                ui.label(RichText::new(program(w)).font(theme::semibold(13.5)).color(BRIGHT));
                let mut detail = format!("Pantalla {}", w.monitor);
                if w.maximized {
                    detail.push_str(" · maximizada");
                }
                if !w.urls.is_empty() {
                    let word = if w.urls.len() == 1 { "pestaña" } else { "pestañas" };
                    detail.push_str(&format!(" · {} {word}", w.urls.len()));
                }
                ui.label(RichText::new(detail).size(12.0).color(MUTED));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::remove_button(ui, "Quitar ventana de la sesión").clicked() {
                        gone = Some(i);
                    }
                });
            });
            if open && editable {
                if capture::is_browser(&w.exe) {
                    urls(ui, editing, &mut w.urls);
                } else {
                    let width = ui.available_width() - 8.0;
                    field(ui, editing, &mut w.args, "Argumentos: carpeta, archivo…", "Argumentos", width);
                }
                ui.add_space(4.0);
            }
            ui.data_mut(|d| d.insert_temp(id, open));
        });
    }
    if let Some(i) = gone {
        scene.windows.remove(i);
    }
}

impl Overlay {
    pub(super) fn session_page(&mut self, ui: &mut egui::Ui, key: u64) -> Option<Request> {
        let index = self.config.scenes.iter().position(|s| s.key == key)?;
        let active = self.current().is_some_and(|s| s.key == key);
        let idle = self.saving.is_none() && self.running;
        let confirming = self
            .confirm_delete
            .is_some_and(|(k, at)| k == key && at.elapsed().as_secs() < 4);
        let mut request = None;

        // A la derecha queda el sitio de «Esc» y la cruz.
        let row = vec2(ui.available_width() - 80.0, 44.0);
        ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
            let scene = &mut self.config.scenes[index];
            ui.add_enabled_ui(idle, |ui| {
                if active {
                    if widgets::pill(ui, "Guardar ahora", Pill::Primary, 36.0, false).clicked() {
                        request = Some(Request::SaveCurrent);
                    }
                } else if widgets::pill(ui, "Abrir", Pill::Primary, 36.0, false).clicked() {
                    request = Some(Request::Open(scene.name.clone()));
                }
            });
            if active {
                theme::status(ui, theme::ACCENT, true, "Sesión actual");
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let (at, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
                mark::paint_round(ui.painter(), at.center(), 22.0, scene, &mut self.images);
                let width = ui.available_width();
                self.editing |= dock::name_field(ui, &mut scene.name, session_name_id(), width, "Nombre de la sesión").0;
            });
        });
        ui.add_space(6.0);

        egui::ScrollArea::vertical()
            .id_salt(("settings-session", key))
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                let dock_mode = self.config.mode == Mode::Dock;
                // En estrecho, una columna debajo de otra: en dos no caben los colores.
                if ui.available_width() < TWO_COLUMNS {
                    self.session_look(ui, key, index, &mut request);
                    self.session_behaviour(ui, key, index, dock_mode);
                } else {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    ui.columns(2, |columns| {
                        let [left, right] = columns else { return };
                        for ui in [&mut *left, &mut *right] {
                            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                        }
                        self.session_look(left, key, index, &mut request);
                        self.session_behaviour(right, key, index, dock_mode);
                    });
                    ui.spacing_mut().item_spacing.x = 8.0;
                }

                ui.add_space(8.0);
                let scene = &mut self.config.scenes[index];
                let editing = &mut self.editing;
                if scene.windows.is_empty() {
                    let help = "Se abre con estas direcciones y aplicaciones. «Guardar ahora» las sustituye por lo \
                                que tengas abierto.";
                    ui.add(egui::Label::new(RichText::new(help).color(SOFT)).wrap());
                    widgets::group(ui, |ui| {
                        manual_content(ui, editing, scene);
                        ui.add_space(6.0);
                    });
                } else {
                    widgets::heading(ui, "Ventanas guardadas");
                    widgets::group(ui, |ui| saved_windows(ui, editing, scene, &mut self.images));
                    if !scene.apps.is_empty() || !scene.urls.is_empty() {
                        widgets::group(ui, |ui| manual_content(ui, editing, scene));
                    }
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let label = if confirming {
                        "Confirmar: eliminar sesión"
                    } else {
                        "Eliminar sesión"
                    };
                    if widgets::pill(ui, label, Pill::Danger, 36.0, true).clicked() {
                        request = Some(Request::Delete(key));
                    }
                    if confirming {
                        let help = "Sus ventanas abiertas vuelven al escritorio.";
                        ui.label(RichText::new(help).color(MUTED));
                    }
                });
            });
        request
    }

    /// Color, icono y fondo.
    fn session_look(&mut self, ui: &mut egui::Ui, key: u64, index: usize, request: &mut Option<Request>) {
        let scene = &mut self.config.scenes[index];
        widgets::heading(ui, "Aspecto");
        widgets::group(ui, |ui| {
            ui.add_space(4.0);
            if mark::appearance(ui, scene, &mut self.images) {
                *request = Some(Request::PickImage(key, mark::Use::Mark));
            }
            ui.add_space(4.0);
        });
        widgets::group(ui, |ui| {
            ui.add_space(4.0);
            if mark::desktop_options(ui, scene) {
                *request = Some(Request::PickImage(key, mark::Use::Wallpaper));
            }
            ui.add_space(4.0);
        });
    }

    /// Atajo, interruptores y navegador.
    fn session_behaviour(&mut self, ui: &mut egui::Ui, key: u64, index: usize, dock_mode: bool) {
        widgets::heading(ui, "Comportamiento");
        widgets::group(ui, |ui| {
            widgets::setting(ui, "Atajo", "", |ui| {
                self.hotkey_button(ui, Slot::Session(key), "Atajo de la sesión");
            });
            widgets::divider(ui);
            ui.add_space(6.0);
            let scene = &mut self.config.scenes[index];
            mark::switches(ui, scene, dock_mode);
            ui.add_space(8.0);
            let colors = mark::accent(scene);
            widgets::switch_row(ui, &mut scene.close_on_exit, colors, "Cerrar sus ventanas al salir", "");
            ui.add_space(6.0);
        });
        let scene = &mut self.config.scenes[index];
        let editing = &mut self.editing;
        widgets::heading(ui, "Navegador");
        widgets::group(ui, |ui| {
            widgets::setting(ui, "Programa", "", |ui| {
                field(ui, editing, &mut scene.browser, "chrome.exe", "Navegador", 200.0);
            });
            widgets::divider(ui);
            widgets::setting(ui, "Opciones", "", |ui| {
                let hint = r#"--profile-directory="Profile 2""#;
                let name = "Opciones del navegador";
                field(ui, editing, &mut scene.browser_args, hint, name, 200.0);
            });
            if scene.windows.is_empty() {
                widgets::divider(ui);
                widgets::setting(ui, "Pantalla", "", |ui| {
                    settings::monitor_combo(ui, ("page-monitor", key), &mut scene.monitor, 0..=2);
                });
            }
        });
    }
}
