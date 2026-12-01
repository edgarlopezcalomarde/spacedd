//! Columna izquierda: el detalle de la sesión elegida o del escritorio.

use super::{Overlay, Pick, Request, mark, new_name_id, session_name_id};
use crate::capture;
use crate::config::{App, Mode, SavedWindow, Scene};
use crate::theme;
use eframe::egui::{self, Align, Layout, RichText};

/// Campo de texto ligado a la configuración: mientras tiene el foco no se guarda.
pub(super) fn field(
    ui: &mut egui::Ui,
    editing: &mut bool,
    value: &mut String,
    hint: &str,
    name: &str,
    width: f32,
) -> egui::Response {
    let response = ui.add(egui::TextEdit::singleline(value).hint_text(hint).desired_width(width));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, name));
    *editing |= response.has_focus();
    response
}

fn muted(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.add(egui::Label::new(RichText::new(text).color(theme::MUTED)).wrap());
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(14.0);
    ui.label(RichText::new(title).font(theme::semibold(14.0)));
}

/// Nombre legible del programa.
pub(super) fn program(window: &SavedWindow) -> String {
    if let Some(id) = window.path.strip_prefix(r"shell:AppsFolder\") {
        return id
            .split(['_', '!'])
            .next()
            .unwrap_or(id)
            .rsplit('.')
            .next()
            .unwrap_or(id)
            .to_owned();
    }
    let name = window.exe.trim_end_matches(".exe");
    let mut chars = name.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Lista editable de direcciones.
pub(super) fn urls(ui: &mut egui::Ui, editing: &mut bool, list: &mut Vec<String>) {
    let mut gone = None;
    for (i, url) in list.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                // Deja justo la cruz, alineada con la de la ventana.
                let width = ui.available_width() - 34.0;
                field(ui, editing, url, "https://…", "Dirección web", width);
                if theme::remove_button(ui, "Quitar dirección").clicked() {
                    gone = Some(i);
                }
            });
        });
    }
    if let Some(i) = gone {
        list.remove(i);
    }
    if ui.small_button("Añadir dirección").clicked() {
        list.push(String::new());
    }
}

fn saved_windows(ui: &mut egui::Ui, editing: &mut bool, scene: &mut Scene) {
    let mut gone = None;
    for (i, w) in scene.windows.iter_mut().enumerate() {
        ui.push_id(("window", i), |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(program(w)).font(theme::semibold(14.0)));
                let state = if w.maximized { " · maximizada" } else { "" };
                muted(ui, format!("Pantalla {}{state}", w.monitor));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::remove_button(ui, "Quitar ventana de la sesión").clicked() {
                        gone = Some(i);
                    }
                });
            });
            if capture::is_browser(&w.exe) {
                urls(ui, editing, &mut w.urls);
            } else if !w.path.starts_with("shell:") {
                let width = ui.available_width() - 34.0;
                field(ui, editing, &mut w.args, "Argumentos: carpeta, archivo…", "Argumentos", width);
            }
        });
    }
    if let Some(i) = gone {
        scene.windows.remove(i);
    }
}

pub(super) fn manual_content(ui: &mut egui::Ui, editing: &mut bool, scene: &mut Scene) {
    section(ui, "Direcciones");
    ui.push_id("scene-urls", |ui| urls(ui, editing, &mut scene.urls));
    section(ui, "Aplicaciones");
    let mut gone = None;
    for (i, app) in scene.apps.iter_mut().enumerate() {
        ui.push_id(("app", i), |ui| {
            ui.horizontal(|ui| {
                let width = ui.available_width() - 42.0;
                field(
                    ui,
                    editing,
                    &mut app.path,
                    "Ruta o ejecutable",
                    "Ruta de la aplicación",
                    width * 0.6,
                );
                field(ui, editing, &mut app.args, "Argumentos", "Argumentos", width * 0.4);
                if theme::remove_button(ui, "Quitar aplicación").clicked() {
                    gone = Some(i);
                }
            });
        });
    }
    if let Some(i) = gone {
        scene.apps.remove(i);
    }
    // Una fila vacía aún no se guarda, así que no se pierde al añadirla.
    if ui.small_button("Añadir aplicación").clicked() {
        scene.apps.push(App::default());
    }
}

/// Columna de ancho fijo de la lista de lo abierto; vacía, conserva su sitio.
fn column(ui: &mut egui::Ui, width: f32, text: RichText) {
    ui.allocate_ui_with_layout(egui::vec2(width, 20.0), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_width(width);
        ui.add(egui::Label::new(text).truncate());
    });
}

impl Overlay {
    pub(super) fn detail(&mut self, ui: &mut egui::Ui) -> Option<Request> {
        // Sin coincidencias se enseña lo que se guardaría, no la sesión que estaba elegida.
        if let Some(name) = self.new_search() {
            ui.heading(format!("Sesión nueva «{name}»"));
            muted(ui, "Intro la guarda con lo que tienes abierto.");
            egui::ScrollArea::vertical()
                .id_salt("new-search")
                .auto_shrink(false)
                .show(ui, |ui| self.live_windows(ui));
            return None;
        }
        egui::ScrollArea::vertical()
            .id_salt(match self.pick {
                Pick::Desktop => 0,
                Pick::Session(key) => key,
            })
            .auto_shrink(false)
            .show(ui, |ui| match self.pick {
                Pick::Desktop => self.open_windows(ui),
                Pick::Session(key) => self.session(ui, key),
            })
            .inner
    }

    /// Lo que hay abierto ahora, para guardarlo con un nombre.
    fn open_windows(&mut self, ui: &mut egui::Ui) -> Option<Request> {
        let mut request = None;
        match self.current().map(|s| s.name.clone()) {
            Some(name) => {
                ui.heading("Guardar como otra sesión");
                muted(
                    ui,
                    format!("Estás en «{name}». Las ventanas visibles pasarán a la sesión nueva."),
                );
                ui.add_space(4.0);
                if ui.button("Volver al escritorio").clicked() {
                    request = Some(Request::Leave);
                }
            }
            None => {
                ui.heading("Escritorio");
                muted(ui, "Ponle nombre a lo que tienes abierto para volver a ello cuando quieras.");
            }
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let label = ui.label("Nombre");
            let edit = egui::TextEdit::singleline(&mut self.new_name)
                .id(new_name_id())
                .desired_width(260.0);
            let response = ui.add(edit).labelled_by(label.id);
            let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if theme::primary(ui, self.saving.is_none() && self.running, "Guardar sesión nueva").clicked() || enter {
                request = Some(Request::SaveAs(self.new_name.clone()));
            }
        });
        self.live_windows(ui);
        request
    }

    fn live_windows(&self, ui: &mut egui::Ui) {
        section(ui, "Abierto ahora");
        match &self.live {
            None => muted(ui, "Mirando las ventanas…"),
            Some(live) if live.windows.is_empty() => muted(ui, "No hay ventanas abiertas."),
            Some(live) => {
                for item in &live.windows {
                    ui.horizontal(|ui| {
                        let name = RichText::new(program(&item.window)).font(theme::semibold(13.0));
                        column(ui, 110.0, name);
                        let tabs = match item.window.tabs {
                            0 => String::new(),
                            n => format!("{n} pest."),
                        };
                        column(ui, 56.0, RichText::new(tabs).color(theme::MUTED));
                        ui.add(egui::Label::new(RichText::new(&item.title).color(theme::MUTED)).truncate());
                    });
                }
                for warning in &live.warnings {
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(RichText::new(warning).color(theme::WARN)).wrap());
                }
            }
        }
    }

    fn session(&mut self, ui: &mut egui::Ui, key: u64) -> Option<Request> {
        let active = self.current().is_some_and(|s| s.key == key);
        let confirming = self
            .confirm_delete
            .is_some_and(|(k, at)| k == key && at.elapsed().as_secs() < 4);
        let dock_mode = self.config.mode == Mode::Dock;
        let index = self.config.scenes.iter().position(|s| s.key == key)?;
        let editing = &mut self.editing;
        let scene = &mut self.config.scenes[index];
        let mut request = None;

        // De derecha a izquierda: la acción acaba en el borde y el nombre ocupa el resto. Con el
        // alto del campo desde el principio, todo queda centrado con él.
        let row = egui::vec2(ui.available_width(), 36.0);
        ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
            if active {
                theme::status(ui, theme::ACCENT, true, "Sesión actual");
            } else {
                theme::keycap(ui, "Intro");
                if theme::primary(ui, self.running, "Abrir").clicked() {
                    request = Some(Request::Open(scene.name.clone()));
                }
            }
            let edit = egui::TextEdit::singleline(&mut scene.name)
                .id(session_name_id())
                .font(theme::semibold(20.0))
                .desired_width(ui.available_width());
            let response = ui.add(edit);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Nombre de la sesión"));
            *editing |= response.has_focus();
        });
        ui.horizontal(|ui| {
            muted(ui, "Atajo");
            field(ui, editing, &mut scene.hotkey, "Sin atajo", "Atajo de la sesión", 150.0);
            ui.add_space(8.0);
            theme::keycap(ui, "F2");
            muted(ui, "renombra");
        });

        if scene.windows.is_empty() {
            ui.add_space(8.0);
            muted(
                ui,
                "Se abre con estas direcciones y aplicaciones. «Guardar sesión» las sustituye por lo que tengas abierto.",
            );
            manual_content(ui, editing, scene);
        } else {
            section(ui, "Ventanas guardadas");
            saved_windows(ui, editing, scene);
            if !scene.apps.is_empty() || !scene.urls.is_empty() {
                manual_content(ui, editing, scene);
            }
        }

        ui.add_space(12.0);
        egui::CollapsingHeader::new("Aspecto")
            .id_salt(("appearance", key))
            .show(ui, |ui| {
                ui.set_max_width(mark::WIDTH);
                if mark::appearance(ui, scene, &mut self.images) {
                    request = Some(Request::PickImage(key, mark::Use::Mark));
                }
            });
        egui::CollapsingHeader::new("Escritorio")
            .id_salt(("desktop", key))
            .show(ui, |ui| {
                ui.set_max_width(mark::WIDTH);
                if mark::desktop_options(ui, scene) {
                    request = Some(Request::PickImage(key, mark::Use::Wallpaper));
                }
            });
        egui::CollapsingHeader::new("Opciones")
            .id_salt(("options", key))
            .show(ui, |ui| {
                ui.scope(|ui| {
                    ui.set_max_width(mark::WIDTH);
                    mark::switches(ui, scene, dock_mode);
                });
                ui.add_space(8.0);
                egui::Grid::new(("options-grid", key)).num_columns(2).show(ui, |ui| {
                    muted(ui, "Navegador");
                    field(ui, editing, &mut scene.browser, "chrome.exe", "Navegador", 300.0);
                    ui.end_row();
                    muted(ui, "Opciones del navegador");
                    field(
                        ui,
                        editing,
                        &mut scene.browser_args,
                        r#"--profile-directory="Profile 2""#,
                        "Opciones del navegador",
                        300.0,
                    );
                    ui.end_row();
                    if scene.windows.is_empty() {
                        muted(ui, "Pantalla");
                        super::settings::monitor_combo(ui, ("scene-monitor", key), &mut scene.monitor, 0..=2);
                        ui.end_row();
                    }
                });
                ui.checkbox(&mut scene.close_on_exit, "Cerrar sus ventanas al salir");
            });

        ui.add_space(12.0);
        let label = if confirming {
            "Confirmar: eliminar sesión"
        } else {
            "Eliminar sesión"
        };
        ui.horizontal(|ui| {
            if ui.button(RichText::new(label).color(theme::DANGER)).clicked() {
                request = Some(Request::Delete(key));
            }
            if confirming {
                muted(ui, "Sus ventanas abiertas vuelven al escritorio.");
            }
        });
        request
    }
}
