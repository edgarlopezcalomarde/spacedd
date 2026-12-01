//! Piezas del diseño oscuro y redondeado que comparten el dock, el menú de sesión y los
//! ajustes. Todas tienen nombre accesible y anillo al recibir el foco.

use super::ease_in_out;
use crate::theme;
use eframe::egui::{
    self, Color32, CornerRadius, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Vec2, WidgetInfo, pos2, vec2,
};

pub const BG: Color32 = Color32::from_rgb(0x14, 0x16, 0x1b);
pub const LINE: Color32 = Color32::from_rgb(0x2a, 0x2e, 0x36);
pub const SURFACE: Color32 = Color32::from_rgb(0x1e, 0x21, 0x28);
pub const CARD: Color32 = Color32::from_rgb(0x1b, 0x1e, 0x24);
/// Elemento elegido o encendido sobre una tarjeta.
pub const RAISED: Color32 = Color32::from_rgb(0x2a, 0x2e, 0x37);
pub const BRIGHT: Color32 = Color32::from_rgb(0xf2, 0xf4, 0xf8);
pub const SOFT: Color32 = Color32::from_rgb(0xe4, 0xe8, 0xef);
pub const QUIET: Color32 = Color32::from_rgb(0xb9, 0xbf, 0xcc);
pub const MUTED: Color32 = Color32::from_rgb(0x9a, 0xa1, 0xaf);
pub const DASH: Color32 = Color32::from_rgb(0x5a, 0x60, 0x6c);
pub const INK: Color32 = Color32::from_rgb(0x0e, 0x10, 0x13);
pub const DANGER: Color32 = Color32::from_rgb(0xf2, 0x8b, 0x82);
const DANGER_BG: Color32 = Color32::from_rgb(0x2a, 0x1f, 0x22);

/// Más claro, como al pasar por encima; `amount` va de 0 a 1.
pub fn lift(color: Color32, amount: f32) -> Color32 {
    let channel = |c: u8| (f32::from(c) * (1.0 + 0.18 * amount) + 4.0 * amount).min(255.0) as u8;
    Color32::from_rgb(channel(color.r()), channel(color.g()), channel(color.b()))
}

fn hover(ui: &egui::Ui, response: &Response) -> f32 {
    ui.ctx()
        .animate_bool(response.id.with("hover"), response.hovered() || response.has_focus())
}

pub fn focus_ring(ui: &egui::Ui, response: &Response, rect: Rect, radius: f32) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(3.0),
            CornerRadius::same((radius + 3.0).min(255.0) as u8),
            Stroke::new(2.0, BRIGHT),
            StrokeKind::Inside,
        );
    }
}

fn text(ui: &egui::Ui, label: &str, size: f32, color: Color32) -> std::sync::Arc<egui::Galley> {
    ui.painter().layout_no_wrap(label.to_owned(), theme::semibold(size), color)
}

/// Rótulo de sección en mayúsculas espaciadas.
pub fn heading(ui: &mut egui::Ui, label: &str) {
    let mut job = egui::text::LayoutJob::default();
    let format = egui::TextFormat {
        font_id: theme::semibold(11.5),
        color: MUTED,
        extra_letter_spacing: 0.8,
        ..Default::default()
    };
    job.append(&label.to_uppercase(), 0.0, format);
    ui.add(egui::Label::new(job));
}

#[derive(Clone, Copy, PartialEq)]
pub enum Pill {
    /// Blanca: la acción principal.
    Primary,
    Quiet,
    Danger,
}

/// Botón en forma de cápsula. `trash` añade una papelera delante.
pub fn pill(ui: &mut egui::Ui, label: &str, kind: Pill, height: f32, trash: bool) -> Response {
    let (fill, ink) = match kind {
        Pill::Primary => (BRIGHT, BG),
        Pill::Quiet => (SURFACE, SOFT),
        Pill::Danger => (DANGER_BG, DANGER),
    };
    let size = if height < 40.0 { 12.5 } else { 14.0 };
    let galley = text(ui, label, size, ink);
    let icon = if trash { 24.0 } else { 0.0 };
    let width = galley.size().x + icon + height.min(38.0);
    let sense = if ui.is_enabled() { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), sense);
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let fill = lift(fill, hover(ui, &response));
    let radius = height / 2.0;
    ui.painter()
        .rect_filled(rect, CornerRadius::same(radius.min(255.0) as u8), fill);
    let mut at = pos2(
        rect.center().x - (galley.size().x + icon) / 2.0,
        rect.center().y - galley.size().y / 2.0,
    );
    if trash {
        let center = pos2(at.x + 8.0, rect.center().y);
        let lines: &[&[[f32; 2]]] = &[
            &[[4., 7.], [20., 7.]],
            &[[10., 11.], [10., 17.]],
            &[[14., 11.], [14., 17.]],
            &[[6., 7.], [7., 20.], [17., 20.], [18., 7.]],
            &[[9., 7.], [9., 4.], [15., 4.], [15., 7.]],
        ];
        glyph(ui.painter(), center, 16.0, 1.8, ink, lines);
        at.x += icon;
    }
    ui.painter().galley(at, galley, ink);
    focus_ring(ui, &response, rect, radius);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Dibujo de trazos sobre una rejilla de 24, de `size` de lado.
pub fn glyph(painter: &egui::Painter, center: Pos2, size: f32, width: f32, color: Color32, lines: &[&[[f32; 2]]]) {
    let unit = size / 24.0;
    let at = |p: [f32; 2]| center + vec2(p[0] - 12.0, p[1] - 12.0) * unit;
    for line in lines {
        painter.add(Shape::line(
            line.iter().map(|&p| at(p)).collect(),
            Stroke::new(width * unit, color),
        ));
    }
}

/// Fila de opciones excluyentes dentro de una cápsula.
pub fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)], name: &str) -> bool {
    let galleys: Vec<_> = options.iter().map(|o| text(ui, o.1, 12.5, QUIET)).collect();
    let width: f32 = galleys.iter().map(|g| g.size().x + 24.0).sum::<f32>() + 3.0 * (options.len() as f32 + 1.0);
    let (frame, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
    ui.painter().rect_filled(frame, CornerRadius::same(17), SURFACE);
    let mut x = frame.left() + 3.0;
    let mut changed = false;
    for (option, galley) in options.iter().zip(galleys) {
        let rect = Rect::from_min_size(pos2(x, frame.top() + 3.0), vec2(galley.size().x + 24.0, 28.0));
        x = rect.right() + 3.0;
        let response = ui.interact(rect, ui.make_persistent_id((name, option.1)), Sense::click());
        let selected = *value == option.0;
        response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, selected, option.1));
        if response.clicked() && !selected {
            *value = option.0;
            changed = true;
        }
        let on = ease_in_out(ui.ctx().animate_bool(response.id.with("on"), selected));
        let fill = BRIGHT.gamma_multiply(on);
        ui.painter().rect_filled(rect, CornerRadius::same(14), fill);
        if on < 1.0 && hover(ui, &response) > 0.0 {
            let glow = LINE.gamma_multiply(hover(ui, &response) * (1.0 - on));
            ui.painter().rect_filled(rect, CornerRadius::same(14), glow);
        }
        let color = if on > 0.5 { BG } else { QUIET };
        let galley = text(ui, option.1, 12.5, color);
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
        focus_ring(ui, &response, rect, 14.0);
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    changed
}

/// Filtro que se enciende y se apaga.
pub fn chip(ui: &mut egui::Ui, on: &mut bool, label: &str) {
    let ink = if *on { BRIGHT } else { MUTED };
    let galley = text(ui, label, 12.0, ink);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 24.0, 26.0), Sense::click());
    if response.clicked() {
        *on = !*on;
    }
    response.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, *on, label));
    let hover = hover(ui, &response);
    let fill = if *on {
        lift(RAISED, hover)
    } else {
        LINE.gamma_multiply(hover)
    };
    let border = Stroke::new(1.0, if *on { DASH } else { LINE });
    ui.painter()
        .rect(rect, CornerRadius::same(13), fill, border, StrokeKind::Inside);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, ink);
    focus_ring(ui, &response, rect, 13.0);
    response.on_hover_cursor(egui::CursorIcon::PointingHand);
}

/// Casilla de selección de 16 px centrada en `rect`.
pub fn check(ui: &mut egui::Ui, rect: Rect, id: egui::Id, on: bool, label: &str) -> Response {
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, on, label));
    let square = Rect::from_center_size(rect.center(), Vec2::splat(16.0));
    let (fill, border) = if on {
        (BRIGHT, BRIGHT)
    } else {
        (Color32::TRANSPARENT, if response.hovered() { MUTED } else { DASH })
    };
    ui.painter().rect(
        square,
        CornerRadius::same(5),
        fill,
        Stroke::new(1.5, border),
        StrokeKind::Inside,
    );
    if on {
        let tick: &[&[[f32; 2]]] = &[&[[5., 12.5], [10., 17.], [19., 7.5]]];
        glyph(ui.painter(), square.center(), 14.0, 3.2, BG, tick);
    }
    focus_ring(ui, &response, square, 5.0);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Flecha que señala si algo está desplegado.
pub fn chevron(painter: &egui::Painter, center: Pos2, open: bool) {
    let lines: &[&[[f32; 2]]] = if open {
        &[&[[6., 9.], [12., 15.], [18., 9.]]]
    } else {
        &[&[[9., 6.], [15., 12.], [9., 18.]]]
    };
    glyph(painter, center, 14.0, 2.2, MUTED, lines);
}

/// Grupo de ajustes sobre una tarjeta.
pub fn group<R>(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let frame = egui::Frame::new()
        .fill(CARD)
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::symmetric(14, 6));
    let shown = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 4.0;
        content(ui)
    });
    shown.inner
}

/// Fila «texto … control» de un grupo, con explicación opcional.
pub fn setting(ui: &mut egui::Ui, label: &str, help: &str, control: impl FnOnce(&mut egui::Ui)) {
    let height = if help.is_empty() { 36.0 } else { 46.0 };
    let size = vec2(ui.available_width(), height);
    ui.allocate_ui_with_layout(size, egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.set_min_size(size);
        control(ui);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let title = egui::RichText::new(label).font(theme::semibold(14.0)).color(BRIGHT);
            if help.is_empty() {
                ui.add(egui::Label::new(title).truncate());
                return;
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(5.0);
                ui.add(egui::Label::new(title).truncate());
                let help = egui::RichText::new(help).size(12.0).color(MUTED);
                ui.add(egui::Label::new(help).truncate());
            });
        });
    });
}

/// Línea entre dos filas de un grupo.
pub fn divider(ui: &mut egui::Ui) {
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(line, 0.0, LINE);
}

/// Interruptor. Encendido toma el color `accent`, con la bola en `knob`.
pub fn switch(ui: &mut egui::Ui, on: &mut bool, accent: Color32, knob: Color32, label: &str) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(46.0, 28.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, *on, label));
    let t = ease_in_out(ui.ctx().animate_bool(response.id.with("on"), *on));
    let blend = |a: Color32, b: Color32| {
        let channel = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t) as u8;
        Color32::from_rgb(channel(a.r(), b.r()), channel(a.g(), b.g()), channel(a.b(), b.b()))
    };
    ui.painter().rect_filled(rect, CornerRadius::same(14), blend(LINE, accent));
    let x = rect.left() + 14.0 + 18.0 * t;
    ui.painter().circle_filled(pos2(x, rect.center().y), 11.0, blend(MUTED, knob));
    focus_ring(ui, &response, rect, 14.0);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Fila «texto … interruptor», con explicación opcional.
pub fn switch_row(ui: &mut egui::Ui, on: &mut bool, accent: (Color32, Color32), label: &str, help: &str) {
    ui.horizontal_top(|ui| {
        let width = ui.available_width() - 62.0;
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.add_space(4.0);
            let title = egui::RichText::new(label).font(theme::semibold(14.0)).color(BRIGHT);
            ui.add(egui::Label::new(title).wrap().selectable(false));
            if !help.is_empty() {
                let help = egui::RichText::new(help).size(12.0).color(MUTED);
                ui.add(egui::Label::new(help).wrap().selectable(false));
            }
        });
        ui.add_space(8.0);
        switch(ui, on, accent.0, accent.1, label);
    });
}

/// Celda redonda de una rejilla (colores, iconos, fondos). `draw` pinta el círculo de
/// radio `radius`; si está elegida lleva un anillo claro separado.
pub fn cell(
    ui: &mut egui::Ui,
    size: Vec2,
    radius: f32,
    selected: bool,
    name: &str,
    draw: impl FnOnce(&egui::Painter, Pos2, f32, f32),
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, selected, name));
    let hover = hover(ui, &response);
    let pressed = ui
        .ctx()
        .animate_bool(response.id.with("pressed"), response.is_pointer_button_down_on());
    let radius = radius * (1.0 - 0.07 * pressed);
    draw(ui.painter(), rect.center(), radius, hover);
    let ring = ease_in_out(ui.ctx().animate_bool(response.id.with("on"), selected));
    if ring > 0.0 || response.has_focus() {
        let color = BRIGHT.gamma_multiply(if response.has_focus() { 1.0 } else { ring });
        ui.painter()
            .circle_stroke(rect.center(), radius + 3.0, Stroke::new(2.0, color));
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(name)
}

/// Contorno discontinuo de las casillas «elegir otro».
pub fn dashed_circle(painter: &egui::Painter, center: Pos2, radius: f32) {
    let points: Vec<Pos2> = (0..=40)
        .map(|i| center + Vec2::angled(i as f32 / 40.0 * std::f32::consts::TAU) * (radius - 0.75))
        .collect();
    painter.extend(Shape::dashed_line(&points, Stroke::new(1.5, DASH), 3.5, 3.0));
}

/// Tarjeta flotante con su sombra.
pub fn card(painter: &egui::Painter, rect: Rect, radius: u8) {
    let radius = CornerRadius::same(radius);
    let shadow = egui::Shadow {
        offset: [0, 8],
        blur: 22,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(0x10, 0x14, 0x1c, 90),
    };
    painter.add(shadow.as_shape(rect, radius));
    painter.rect(rect, radius, BG, Stroke::new(1.0, LINE), StrokeKind::Inside);
}
