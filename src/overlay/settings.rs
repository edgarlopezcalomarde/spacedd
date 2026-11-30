//! Ajustes: espacios numerados, ventanas abiertas y atajos.

use super::{Overlay, Settings};
use crate::config::{DockSize, Mode, Workspace};
use crate::daemon;
use crate::model::Space;
use crate::theme;
use crate::win;
use eframe::egui::{self, RichText};
use std::time::{Duration, Instant};

fn monitor_name(m: u8) -> &'static str {
    match m {
        0 => "Donde esté el ratón",
        1 => "1 (izquierda)",
        _ => "2 (derecha)",
    }
}

pub(super) fn monitor_combo(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    value: &mut u8,
    choices: std::ops::RangeInclusive<u8>,
) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(monitor_name(*value))
        .show_ui(ui, |ui| {
            for m in choices {
                ui.selectable_value(value, m, monitor_name(m));
            }
        });
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).font(theme::semibold(13.0)).color(theme::MUTED));
}

impl Overlay {
    pub(super) fn settings_view(&mut self, ui: &mut egui::Ui) {
        let Some(mut tab) = self.settings else { return };
        ui.horizontal(|ui| {
            for (value, label) in [
                (Settings::Spaces, "Espacios"),
                (Settings::Windows, "Ventanas"),
                (Settings::Hotkeys, "General"),
            ] {
                ui.selectable_value(&mut tab, value, label);
            }
        });
        self.settings = Some(tab);
        ui.add_space(8.0);
        egui::ScrollArea::vertical()
            .id_salt("settings")
            .auto_shrink(false)
            .show(ui, |ui| match tab {
                Settings::Spaces => self.spaces(ui),
                Settings::Windows => self.windows(ui),
                Settings::Hotkeys => self.hotkeys(ui),
            });
    }

    fn spaces(&mut self, ui: &mut egui::Ui) {
        let mut remove = None;
        egui::Grid::new("spaces").spacing([16.0, 6.0]).show(ui, |ui| {
            heading(ui, "Nº");
            heading(ui, "Nombre");
            heading(ui, "Pantalla");
            ui.end_row();
            for (i, w) in self.config.workspaces.iter_mut().enumerate() {
                ui.label(w.id.to_string());
                let response = ui.add(egui::TextEdit::singleline(&mut w.name).desired_width(220.0));
                self.editing |= response.has_focus();
                monitor_combo(ui, ("space", w.id), &mut w.monitor, 1..=2);
                if theme::remove_button(ui, "Eliminar espacio").clicked() {
                    remove = Some(i);
                }
                ui.end_row();
            }
        });
        if let Some(i) = remove {
            self.config.workspaces.remove(i);
        }
        if ui.button("Añadir espacio").clicked() {
            let list = &mut self.config.workspaces;
            if let Some(id) = (1..).find(|id| !list.iter().any(|w| w.id == *id)) {
                list.push(Workspace {
                    id,
                    name: id.to_string(),
                    monitor: 1,
                });
                list.sort_by_key(|w| w.id);
            }
        }
        ui.label(RichText::new("Los atajos con número llegan hasta el espacio 9.").color(theme::MUTED));
    }

    fn windows(&mut self, ui: &mut egui::Ui) {
        let name = |id: u32| {
            self.config
                .workspaces
                .iter()
                .find(|w| w.id == id)
                .map_or_else(|| id.to_string(), |w| w.name.clone())
        };
        let enabled = self.state.scene.is_none();
        if !enabled {
            ui.label("Hay una sesión activa: no se pueden reasignar ventanas.");
        }
        egui::Grid::new("windows").spacing([16.0, 6.0]).show(ui, |ui| {
            heading(ui, "Espacio");
            heading(ui, "Programa");
            heading(ui, "Ventana");
            ui.end_row();
            for w in self.state.windows.iter().filter(|w| win::exists(w.hwnd, w.pid)) {
                let current = match &w.space {
                    Space::Ws(id) => name(*id),
                    Space::Scene(s) => format!("sesión {s}"),
                };
                ui.add_enabled_ui(enabled, |ui| {
                    egui::ComboBox::from_id_salt(w.hwnd).selected_text(current).show_ui(ui, |ui| {
                        for space in &self.config.workspaces {
                            if ui.selectable_label(w.space == Space::Ws(space.id), &space.name).clicked() {
                                daemon::send(&format!("assign {} {}", w.hwnd, space.id));
                                // Releer pronto para reflejar el cambio.
                                self.state_read = Instant::now() - Duration::from_millis(300);
                            }
                        }
                    });
                });
                ui.label(win::exe_name(w.pid));
                ui.add(egui::Label::new(win::title(w.hwnd)).truncate());
                ui.end_row();
            }
        });
    }

    fn hotkeys(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Modo de uso");
        for (mode, label, help) in [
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
            ui.radio_value(&mut self.config.mode, mode, label);
            ui.label(RichText::new(help).color(theme::MUTED));
        }
        if self.config.mode == Mode::Dock {
            ui.add_space(4.0);
            heading(ui, "Tamaño del dock");
            ui.horizontal(|ui| {
                for (size, label) in [
                    (DockSize::Mini, "Mini"),
                    (DockSize::Pequeno, "Pequeño"),
                    (DockSize::Mediano, "Mediano"),
                    (DockSize::Grande, "Grande"),
                ] {
                    ui.selectable_value(&mut self.config.dock_size, size, label);
                }
            });
        }
        ui.separator();
        heading(ui, "Atajos");
        let h = &mut self.config.hotkeys;
        egui::Grid::new("hotkeys").spacing([16.0, 6.0]).show(ui, |ui| {
            for (label, value) in [
                ("Mostrar u ocultar las sesiones", &mut h.overlay),
                ("Abrir para guardar, o cerrar", &mut h.save),
                ("Ir al espacio (+ número)", &mut h.switch),
                ("Enviar ventana (+ número)", &mut h.send),
                ("Mover espacio a la izquierda", &mut h.move_left),
                ("Mover espacio a la derecha", &mut h.move_right),
                ("Mostrar todas las ventanas", &mut h.restore),
            ] {
                let label = ui.label(label);
                let response = ui
                    .add(egui::TextEdit::singleline(value).desired_width(200.0))
                    .labelled_by(label.id);
                self.editing |= response.has_focus();
                ui.end_row();
            }
        });
        let help = "Formato: Alt+Shift+S. Vacío desactiva el atajo. Evita Ctrl+Alt: en teclado español es AltGr.";
        ui.label(RichText::new(help).color(theme::MUTED));
        ui.separator();
        if ui.checkbox(&mut self.config.animations, "Animaciones").changed() {
            self.apply_animations(ui.ctx());
        }
        if ui.checkbox(&mut self.autostart, "Iniciar spacedd con Windows").changed()
            && let Err(e) = win::set_autostart(self.autostart)
        {
            self.message = Some((e, true));
            self.autostart = win::autostart();
        }
    }
}
