//! Ajustes: modo de uso, tamaño del dock, atajos e inicio.

use super::Overlay;
use crate::config::{DockSize, Mode};
use crate::theme;
use crate::win;
use eframe::egui::{self, RichText};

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
        egui::ScrollArea::vertical()
            .id_salt("settings")
            .auto_shrink(false)
            .show(ui, |ui| self.general(ui));
    }

    fn general(&mut self, ui: &mut egui::Ui) {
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
