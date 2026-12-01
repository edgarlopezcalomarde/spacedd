//! Aspecto de la interfaz: paleta de grafito, Segoe UI y controles dibujados.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Response, Sense, Stroke, StrokeKind,
};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(0x1b, 0x1d, 0x21);
pub const SURFACE: Color32 = Color32::from_rgb(0x2a, 0x2d, 0x33);
pub const RAISED: Color32 = Color32::from_rgb(0x35, 0x39, 0x41);
pub const LINE: Color32 = Color32::from_rgb(0x3b, 0x3f, 0x47);
pub const TEXT: Color32 = Color32::from_rgb(0xe6, 0xe6, 0xe6);
pub const MUTED: Color32 = Color32::from_rgb(0xa9, 0xad, 0xb6);
/// El azul del logo (assets/logo.py).
pub const ACCENT: Color32 = Color32::from_rgb(0x5a, 0xa2, 0xff);
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x08, 0x17, 0x2e);
pub const WARN: Color32 = Color32::from_rgb(0xe3, 0xb3, 0x5c);
pub const DANGER: Color32 = Color32::from_rgb(0xf2, 0x82, 0x86);

const SEMIBOLD: &str = "semibold";

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// Fuentes de Windows, en el orden en que se buscan los caracteres que falten en la anterior.
const FONT_FILES: [(&str, &str); 5] = [
    ("segoe", "segoeui.ttf"),
    ("segoe-semibold", "seguisb.ttf"),
    ("mono", "consola.ttf"),
    ("symbols", "seguisym.ttf"),
    ("arial", "arial.ttf"),
];

fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let windows = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    for (name, file) in FONT_FILES {
        if let Ok(bytes) = std::fs::read(format!(r"{windows}\Fonts\{file}")) {
            let mut data = FontData::from_owned(bytes);
            // Segoe cae baja en su caja: sin subirla, el texto de los botones no queda centrado.
            if name.starts_with("segoe") {
                data.tweak.y_offset_factor = -0.08;
            }
            fonts.font_data.insert(name.into(), Arc::new(data));
        }
    }
    for (family, first) in [
        (FontFamily::Proportional, "segoe"),
        (FontFamily::Name(SEMIBOLD.into()), "segoe-semibold"),
        (FontFamily::Monospace, "mono"),
    ] {
        let chain = [first, "segoe", "symbols", "arial"]
            .into_iter()
            .filter(|name| fonts.font_data.contains_key(*name))
            .map(str::to_owned);
        let mut names: Vec<String> = chain.collect();
        names.dedup();
        fonts.families.insert(family, names);
    }
    fonts
}

pub fn install(ctx: &egui::Context) {
    let fonts = fonts();
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        use egui::TextStyle::{Body, Button, Heading, Small};
        for (text_style, font) in [
            (Body, regular(14.0)),
            (Button, regular(14.0)),
            (Small, regular(12.0)),
            (Heading, semibold(20.0)),
        ] {
            style.text_styles.insert(text_style, font);
        }
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(12.0, 5.0);
        style.spacing.interact_size.y = 28.0;
        // Lo que sigue fuera de una lista se desvanece en su borde, en vez de cortarse.
        style.spacing.scroll.fade.strength = 1.0;
        style.spacing.scroll.fade.size = 28.0;
        let v = &mut style.visuals;
        v.override_text_color = None;
        v.panel_fill = BG;
        v.window_fill = SURFACE;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.extreme_bg_color = BG;
        v.faint_bg_color = SURFACE;
        v.selection.bg_fill = Color32::from_rgb(0x22, 0x44, 0x70);
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        v.text_cursor.stroke = Stroke::new(2.0, ACCENT);
        v.hyperlink_color = ACCENT;
        let radius = CornerRadius::same(6);
        for (widget, fill, border) in [
            (&mut v.widgets.noninteractive, SURFACE, LINE),
            (&mut v.widgets.inactive, RAISED, LINE),
            (&mut v.widgets.hovered, Color32::from_rgb(0x40, 0x45, 0x4e), MUTED),
            (&mut v.widgets.active, Color32::from_rgb(0x48, 0x4e, 0x58), ACCENT),
            (&mut v.widgets.open, RAISED, LINE),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::new(1.0, border);
            widget.fg_stroke = Stroke::new(1.0, TEXT);
            widget.corner_radius = radius;
        }
    });
}

/// Declara sobre qué color se dibuja, para que el fundido de las listas lo use.
pub fn on(color: Color32) -> egui::UiStackInfo {
    egui::UiStackInfo::default().with_frame(egui::Frame::new().fill(color))
}

/// Tecla dibujada que acompaña a una acción.
pub fn keycap(ui: &mut egui::Ui, label: &str) {
    let galley = ui.painter().layout_no_wrap(label.to_owned(), regular(11.5), MUTED);
    let (rect, _) = ui.allocate_exact_size(galley.size() + egui::vec2(12.0, 6.0), Sense::hover());
    let painter = ui.painter();
    painter.rect(rect, CornerRadius::same(4), BG, Stroke::new(1.0, LINE), StrokeKind::Inside);
    // El borde inferior más marcado da volumen de tecla.
    painter.line_segment(
        [
            rect.left_bottom() + egui::vec2(3.0, -1.0),
            rect.right_bottom() + egui::vec2(-3.0, -1.0),
        ],
        Stroke::new(1.5, LINE),
    );
    painter.galley(rect.center() - galley.size() / 2.0, galley, MUTED);
}

/// Acción principal: la única con relleno de acento.
pub fn primary(ui: &mut egui::Ui, enabled: bool, label: &str) -> Response {
    let text = egui::RichText::new(label).font(semibold(14.0)).color(ON_ACCENT);
    ui.add_enabled(enabled, egui::Button::new(text).fill(ACCENT).stroke(Stroke::NONE))
}

/// Botón con una cruz dibujada; `label` es su nombre accesible.
pub fn remove_button(ui: &mut egui::Ui, label: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let active = response.hovered() || response.has_focus();
    if active {
        ui.painter().rect_filled(rect, CornerRadius::same(6), RAISED);
    }
    let stroke = Stroke::new(1.4, if active { DANGER } else { MUTED });
    let c = rect.center();
    for d in [egui::vec2(4.0, 4.0), egui::vec2(4.0, -4.0)] {
        ui.painter().line_segment([c - d, c + d], stroke);
    }
    response.on_hover_text(label)
}

/// Fila de lista seleccionable con nombre, resumen y marca de «actual». `inset` deja
/// sitio a la izquierda para el dibujo de la sesión.
pub fn list_row(ui: &mut egui::Ui, title: &str, subtitle: &str, selected: bool, current: bool, inset: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 46.0), Sense::click());
    response.widget_info(|| {
        let state = if current { ", sesión actual" } else { "" };
        egui::WidgetInfo::selected(egui::Role::Button, true, selected, format!("{title}, {subtitle}{state}"))
    });
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let fill = if selected {
        RAISED
    } else if response.hovered() {
        SURFACE
    } else {
        Color32::TRANSPARENT
    };
    painter.rect_filled(rect, CornerRadius::same(8), fill);
    if response.has_focus() {
        painter.rect_stroke(
            rect.shrink(1.0),
            CornerRadius::same(8),
            Stroke::new(1.5, ACCENT),
            StrokeKind::Inside,
        );
    }
    let text_right = rect.right() - if current { 70.0 } else { 10.0 };
    let clipped = painter
        .with_clip_rect(egui::Rect::from_min_max(rect.min, egui::pos2(text_right, rect.bottom())).intersect(painter.clip_rect()));
    clipped.text(
        rect.left_top() + egui::vec2(12.0 + inset, 6.0),
        egui::Align2::LEFT_TOP,
        title,
        semibold(14.0),
        TEXT,
    );
    clipped.text(
        rect.left_top() + egui::vec2(12.0 + inset, 25.0),
        egui::Align2::LEFT_TOP,
        subtitle,
        regular(12.0),
        MUTED,
    );
    if current {
        let at = rect.right_center() - egui::vec2(12.0, 0.0);
        let label = painter.text(at, egui::Align2::RIGHT_CENTER, "actual", semibold(12.0), ACCENT);
        painter.circle_filled(egui::pos2(label.left() - 8.0, at.y), 3.5, ACCENT);
    }
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    response
}

/// Indicador de estado: forma y texto, no solo color.
pub fn status(ui: &mut egui::Ui, color: Color32, filled: bool, text: &str) {
    let dot = |ui: &mut egui::Ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 20.0), Sense::hover());
        if filled {
            ui.painter().circle_filled(rect.center(), 4.5, color);
        } else {
            ui.painter().circle_stroke(rect.center(), 4.0, Stroke::new(1.8, color));
        }
    };
    // El punto va siempre delante del texto, también al alinear a la derecha.
    let reversed = ui.layout().prefer_right_to_left();
    if !reversed {
        dot(ui);
    }
    ui.add(egui::Label::new(egui::RichText::new(text).color(color)).truncate());
    if reversed {
        dot(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sin fuentes incluidas, una familia vacía cerraría la interfaz al dibujar.
    #[test]
    fn every_font_family_has_windows_fonts() {
        let fonts = fonts();
        assert_eq!(fonts.font_data.len(), FONT_FILES.len());
        for family in [
            FontFamily::Proportional,
            FontFamily::Monospace,
            FontFamily::Name(SEMIBOLD.into()),
        ] {
            let names = &fonts.families[&family];
            assert!(
                !names.is_empty() && names.iter().all(|n| fonts.font_data.contains_key(n)),
                "{family:?}"
            );
        }
    }
}
