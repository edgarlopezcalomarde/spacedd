//! Vista simplificada: una píldora de sesiones pegada a la derecha, con el nombre al pasar
//! por encima y un panel a su lado para editar, crear o ver avisos. «Ocultar» la pliega en
//! una pestaña.

use super::{Overlay, Panel, Request, SaveTarget, Settings, ease, mark, new_name_id, session_name_id};
use crate::config::{Scene, parse_color};
use crate::theme;
use eframe::egui::{
    self, Color32, CornerRadius, Id, Layout, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, UiBuilder, Vec2,
    pos2, vec2,
};

// Medidas y colores del diseño «mix».
const BG: Color32 = Color32::from_rgb(0x14, 0x16, 0x1b);
const LINE: Color32 = Color32::from_rgb(0x2a, 0x2e, 0x36);
const BUTTON: Color32 = Color32::from_rgb(0x1e, 0x21, 0x28);
const DESKTOP_ON: Color32 = Color32::from_rgb(0x34, 0x39, 0x44);
const GLYPH: Color32 = Color32::from_rgb(0xe4, 0xe8, 0xef);
const BRIGHT: Color32 = Color32::from_rgb(0xf2, 0xf4, 0xf8);
const INK: Color32 = Color32::from_rgb(0x0e, 0x10, 0x13);
/// Sesiones sin color.
const SLATE: Color32 = Color32::from_rgb(0x8a, 0x93, 0xa3);

const PILL: f32 = 66.0;
const ITEM: f32 = 44.0;
const SPACE: f32 = 10.0;
/// Relleno de la píldora, con su borde.
const PAD: f32 = 11.0;
/// Separación del borde de la pantalla.
const EDGE: f32 = 20.0;
/// Sitio alrededor de lo visible para las sombras.
const MARGIN: f32 = 20.0;
const PANEL: f32 = 312.0;
/// «Nueva», «Ajustes» y «Ocultar».
const ACTIONS: f32 = ITEM * 3.0 + SPACE * 2.0;
/// Alto sin sesiones ni la separación que sigue a cada una.
const FIXED: f32 = PAD * 2.0 + ITEM + SPACE * 3.0 + 2.0 + ACTIONS;
/// Ancho de la ventana, quepa o no el panel: así no cambia de tamaño.
pub(super) const WIDTH: f32 = EDGE + PILL + SPACE + PANEL + MARGIN;

/// Nombre que se muestra junto a la casilla señalada: texto y altura.
pub(super) type Tip = (String, f32);

/// Fondo de una tarjeta flotante, con su sombra.
fn card(ui: &egui::Ui, rect: Rect, radius: u8) {
    let radius = CornerRadius::same(radius);
    let shadow = egui::Shadow {
        offset: [0, 8],
        blur: 22,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(0x10, 0x14, 0x1c, 90),
    };
    ui.painter().add(shadow.as_shape(rect, radius));
    ui.painter()
        .rect(rect, radius, BG, Stroke::new(1.0, LINE), StrokeKind::Inside);
}

/// `base` con una parte `amount` de `color`.
fn mix(base: Color32, color: Color32, amount: f32) -> Color32 {
    let channel = |a: u8, b: u8| {
        (f32::from(a) + (f32::from(b) - f32::from(a)) * amount)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(
        channel(base.r(), color.r()),
        channel(base.g(), color.g()),
        channel(base.b(), color.b()),
    )
}

/// Más claro, como al pasar por encima.
fn lift(color: Color32) -> Color32 {
    let channel = |c: u8| (f32::from(c) * 1.18).min(255.0) as u8;
    Color32::from_rgb(channel(color.r()), channel(color.g()), channel(color.b()))
}

/// Lo que comparten las casillas: nombre accesible, brillo y encogido, anillo de la actual
/// y aviso de cuál está señalada. Devuelve el centro, el radio y el relleno ya ajustados.
fn tile(
    ui: &egui::Ui,
    response: &Response,
    name: &str,
    current: bool,
    ring: Color32,
    fill: Color32,
    tip: &mut Option<Tip>,
) -> (Pos2, f32, Color32) {
    response.widget_info(|| {
        let state = if current { ", sesión actual" } else { "" };
        egui::WidgetInfo::selected(egui::Role::Button, true, current, format!("{name}{state}"))
    });
    let center = response.rect.center();
    let scale = if response.is_pointer_button_down_on() { 0.95 } else { 1.0 };
    let radius = ITEM / 2.0 * scale;
    let pointed = response.hovered() || response.has_focus();
    if pointed {
        *tip = Some((name.to_owned(), center.y));
    }
    // El anillo se cierra sobre la nueva sesión y se abre en la anterior.
    let selected = ease(ui.ctx().animate_bool(response.id.with("current"), current));
    if selected > 0.0 {
        let out = ITEM / 2.0 + 3.0 + (1.0 - selected) * 4.0;
        ui.painter()
            .circle_stroke(center, out, Stroke::new(2.0, ring.gamma_multiply(selected)));
    } else if response.has_focus() {
        ui.painter().circle_stroke(center, ITEM / 2.0 + 4.0, Stroke::new(2.0, BRIGHT));
    }
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    (center, radius, if pointed { lift(fill) } else { fill })
}

/// Dibujo de trazos sobre una rejilla de 24, de `size` de lado.
fn glyph(painter: &egui::Painter, center: Pos2, size: f32, width: f32, color: Color32, lines: &[&[[f32; 2]]]) {
    let unit = size / 24.0;
    let at = |p: [f32; 2]| center + vec2(p[0] - 12.0, p[1] - 12.0) * unit;
    for line in lines {
        painter.add(Shape::line(
            line.iter().map(|&p| at(p)).collect(),
            Stroke::new(width * unit, color),
        ));
    }
}

fn paint_desktop(painter: &egui::Painter, center: Pos2) {
    let unit = 22.0 / 24.0;
    let screen = Rect::from_min_max(center + vec2(-9.0, -8.0) * unit, center + vec2(9.0, 4.0) * unit);
    painter.rect_stroke(
        screen,
        CornerRadius::same(3),
        Stroke::new(1.8 * unit, BRIGHT),
        StrokeKind::Middle,
    );
    let stand: &[&[[f32; 2]]] = &[&[[8., 20.], [16., 20.]], &[[12., 16.], [12., 20.]]];
    glyph(painter, center, 22.0, 1.8, BRIGHT, stand);
}

/// Marca redonda de una sesión: su color apagado, o vivo si es la actual.
fn session_mark(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    hovered: bool,
    current: bool,
    scene: &Scene,
    images: &mut mark::Images,
) {
    let area = Rect::from_center_size(center, Vec2::splat(radius * 2.0));
    if let Some(texture) = images.get(painter.ctx(), &scene.image) {
        let shade = Color32::from_gray(if current || hovered { 255 } else { 170 });
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let corner = CornerRadius::same(radius as u8);
        painter.add(egui::epaint::RectShape::filled(area, corner, shade).with_texture(texture, uv));
        return;
    }
    let color = parse_color(&scene.color).map_or(SLATE, |[r, g, b]| Color32::from_rgb(r, g, b));
    let fill = if current { color } else { mix(BG, color, 0.22) };
    let ink = if current { INK } else { color };
    painter.circle_filled(center, radius, if hovered { lift(fill) } else { fill });
    if scene.icon == mark::PLAIN {
        if !current {
            painter.circle_filled(center, 7.0, color);
        }
    } else if !mark::symbol(painter, Rect::from_center_size(center, Vec2::splat(22.0)), &scene.icon, ink)
        && let Some(initial) = scene.name.trim().chars().next()
    {
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            initial.to_uppercase(),
            theme::semibold(17.0),
            ink,
        );
    }
}

/// Arco que gira en la esquina de una casilla mientras se leen las ventanas.
fn saving_badge(painter: &egui::Painter, tile: Pos2, time: f64) {
    let center = tile + vec2(15.0, 15.0);
    painter.circle_filled(center, 9.0, BG);
    let start = (time * 7.0) as f32;
    let arc = (0..=14).map(|i| center + Vec2::angled(start + i as f32 * 0.33) * 5.0);
    painter.add(Shape::line(arc.collect(), Stroke::new(2.0, theme::ACCENT)));
}

impl Overlay {
    /// Alto de la píldora según cuántas sesiones hay.
    fn dock_height(&self) -> f32 {
        FIXED + (ITEM + SPACE) * self.config.scenes.len() as f32
    }

    /// Alto del panel lateral, si toca mostrarlo.
    fn panel_height(&self) -> Option<f32> {
        match self.panel {
            Some(Panel::Edit(_)) => Some(690.0),
            Some(Panel::Add) => Some(220.0),
            None => (self.message.is_some() || !self.running).then_some(150.0),
        }
    }

    /// Devuelve lo pedido y las zonas de la ventana que se ven (con sitio para la sombra).
    pub(super) fn dock(&mut self, ui: &mut egui::Ui, t: f32) -> (Option<Request>, Vec<Rect>) {
        // Un error no puede quedarse escondido tras la pestaña.
        if self.collapsed && self.message.as_ref().is_some_and(|m| m.1) {
            self.collapsed = false;
        }
        let mut request = self.keyboard(ui.ctx());
        if self.collapsed {
            return (request, vec![self.tab(ui, t)]);
        }
        let screen = ui.max_rect();
        let room = screen.height() - MARGIN * 2.0;
        // Entra y sale deslizándose desde el borde.
        let slide = vec2((1.0 - t) * 48.0, 0.0);
        // Posición en reposo: el recorte se calcula con ella para no cambiar al animar.
        let column = |right: f32, width: f32, height: f32| {
            let size = vec2(width, height.min(room));
            Rect::from_min_size(pos2(right - width, screen.center().y - size.y / 2.0), size)
        };
        ui.set_opacity(t);

        let rest = column(screen.right() - EDGE, PILL, self.dock_height());
        let pill = rest.translate(slide);
        card(ui, pill, (PILL / 2.0) as u8);
        let visible = |card: Rect| card.expand(MARGIN).intersect(screen);
        let mut areas = vec![visible(rest)];
        let mut tip = None;
        request = self.dock_column(ui, pill, &mut tip).or(request);

        let wanted = self.panel_height().map(|height| (self.panel, height));
        if wanted.is_some() {
            self.side = wanted;
        }
        let open = ui.ctx().animate_bool(Id::unique("dock-side"), wanted.is_some());
        if open > 0.0
            && let Some((content, height)) = self.side
        {
            let enter = ease(open);
            let at = column(rest.left() - SPACE, PANEL, height);
            areas.push(visible(at));
            // Entra desde el dock.
            let panel = at.translate(slide + vec2((1.0 - enter) * 18.0, 0.0));
            let inner = panel.shrink(14.0);
            let mut child = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(egui::Align::Min)));
            child.multiply_opacity(enter);
            child.set_clip_rect(panel.expand(MARGIN));
            card(&child, panel, 18);
            child.set_clip_rect(panel);
            let from_panel = egui::ScrollArea::vertical()
                .id_salt("dock-panel")
                .show(&mut child, |ui| match content {
                    Some(Panel::Edit(key)) => self.edit_panel(ui, key),
                    Some(Panel::Add) => self.add_panel(ui),
                    None => {
                        self.notice(ui);
                        None
                    }
                })
                .inner;
            // Lo que se está yendo ya no manda.
            request = request.or(from_panel.filter(|_| wanted.is_some()));
        }
        // El panel ocupa el sitio del nombre.
        if wanted.is_some() {
            tip = None;
        }
        areas.extend(self.tooltip(ui, rest.left(), tip));
        (request, areas)
    }

    /// Nombre de la casilla señalada, a la izquierda del dock.
    fn tooltip(&mut self, ui: &egui::Ui, dock_left: f32, tip: Option<Tip>) -> Option<Rect> {
        let pointed = tip.is_some();
        if pointed {
            self.tip = tip;
        }
        let shown = ui.ctx().animate_bool(Id::unique("dock-tip"), pointed);
        let (name, y) = self.tip.as_ref().filter(|_| shown > 0.0)?;
        let mut job = egui::text::LayoutJob::simple_singleline(name.clone(), theme::semibold(13.0), BRIGHT);
        job.wrap = egui::text::TextWrapping::truncate_at_width(PANEL - 24.0);
        let galley = ui.painter().layout_job(job);
        let size = galley.size() + vec2(24.0, 14.0);
        let right = dock_left - SPACE;
        let at = Rect::from_min_size(pos2(right - size.x, y - size.y / 2.0), size);
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(ease(shown));
        let drawn = at.translate(vec2((1.0 - ease(shown)) * 8.0, 0.0));
        let radius = CornerRadius::same(10);
        painter.rect(drawn, radius, BG, Stroke::new(1.0, LINE), StrokeKind::Inside);
        painter.galley(drawn.center() - galley.size() / 2.0, galley, BRIGHT);
        Some(at.expand(10.0))
    }

    /// Dock plegado: una pestaña en el borde con el color de la sesión actual.
    fn tab(&mut self, ui: &mut egui::Ui, t: f32) -> Rect {
        let screen = ui.max_rect();
        let hit = Rect::from_min_max(
            pos2(screen.right() - 16.0, screen.center().y - 48.0),
            pos2(screen.right(), screen.center().y + 48.0),
        );
        let response = ui.interact(hit, Id::unique("dock-tab"), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Mostrar sesiones de trabajo"));
        let pointed = response.hovered() || response.has_focus();
        let width = 6.0 + 4.0 * ui.ctx().animate_bool(response.id.with("wide"), pointed);
        let bar = Rect::from_min_max(
            pos2(screen.right() - width, screen.center().y - 28.0),
            pos2(screen.right(), screen.center().y + 28.0),
        );
        let color = self
            .current()
            .and_then(|s| parse_color(&s.color))
            .map(|[r, g, b]| Color32::from_rgb(r, g, b));
        // Sin sesión, oscura con filo claro: se ve sobre cualquier fondo.
        let line = if color.is_some() {
            Stroke::NONE
        } else {
            Stroke::new(1.0, BRIGHT)
        };
        let radius = CornerRadius {
            nw: 3,
            sw: 3,
            ne: 0,
            se: 0,
        };
        ui.set_opacity(t);
        ui.painter().rect(
            bar.translate(vec2((1.0 - t) * width, 0.0)),
            radius,
            color.unwrap_or(BG),
            line,
            StrokeKind::Inside,
        );
        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.collapsed = false;
            self.entry = 0.0;
        }
        hit
    }

    fn dock_column(&mut self, ui: &mut egui::Ui, pill: Rect, tip: &mut Option<Tip>) -> Option<Request> {
        let mut request = None;
        let current = self.current().map(|s| s.key);
        let square = |top: f32| Rect::from_min_size(pos2(pill.center().x - ITEM / 2.0, top), Vec2::splat(ITEM));
        let divider = |ui: &egui::Ui, y: f32| {
            let half = vec2(12.0, 0.0);
            let middle = pos2(pill.center().x, y + 0.5);
            ui.painter()
                .line_segment([middle - half, middle + half], Stroke::new(1.0, LINE));
        };
        let button = |ui: &mut egui::Ui, top: f32, id: &str| {
            ui.interact(square(top), Id::unique(id), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
        };
        let mut y = pill.top() + PAD;

        let desktop = button(ui, y, "dock-desktop");
        let on = self.state.scene.is_none();
        let fill = if on { DESKTOP_ON } else { BUTTON };
        let (center, radius, fill) = tile(ui, &desktop, "Escritorio", on, BRIGHT, fill, tip);
        ui.painter().circle_filled(center, radius, fill);
        paint_desktop(ui.painter(), center);
        if desktop.clicked() {
            request = Some(Request::Leave);
        }
        y += ITEM + SPACE;
        divider(ui, y);
        y += 1.0 + SPACE;

        let mut toggle = None;
        let count = self.config.scenes.len() as f32;
        if count > 0.0 {
            let wanted = count * (ITEM + SPACE) - SPACE;
            let room = pill.bottom() - PAD - ACTIONS - SPACE * 2.0 - 1.0 - y;
            let height = wanted.min(room.max(ITEM));
            // Con margen arriba y abajo para que el anillo no se recorte.
            let list = Rect::from_min_max(pos2(pill.left() + 1.0, y - 5.0), pos2(pill.right() - 1.0, y + height + 5.0));
            let mut child = ui.new_child(UiBuilder::new().max_rect(list).layout(Layout::top_down(egui::Align::Center)));
            egui::ScrollArea::vertical()
                .id_salt("dock-sessions")
                .max_height(list.height())
                .auto_shrink(false)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(&mut child, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(5.0);
                    for (i, scene) in self.config.scenes.iter().enumerate() {
                        let key = scene.key;
                        if i > 0 {
                            ui.add_space(SPACE);
                        }
                        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), ITEM), Sense::hover());
                        let at = Rect::from_center_size(row.center(), Vec2::splat(ITEM));
                        let response = ui
                            .interact(at, Id::unique(("dock-session", key)), Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        let on = current == Some(key);
                        let ring = parse_color(&scene.color).map_or(SLATE, |[r, g, b]| Color32::from_rgb(r, g, b));
                        let (center, radius, _) = tile(ui, &response, &scene.name, on, ring, BUTTON, tip);
                        let hovered = response.hovered() || response.has_focus();
                        session_mark(ui.painter(), center, radius, hovered, on, scene, &mut self.images);
                        if matches!(self.saving, Some(SaveTarget::Existing(k)) if k == key) {
                            saving_badge(ui.painter(), center, ui.input(|i| i.time));
                            // También para quien usa un lector de pantalla.
                            let now = if on { ", sesión actual" } else { "" };
                            let label = format!("{}{now}, guardando", scene.name);
                            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                        }
                        // Clic derecho (o F2 con el teclado) para editar o eliminar.
                        let keyboard = response.has_focus() && ui.input(|i| i.key_pressed(egui::Key::F2));
                        if response.secondary_clicked() || keyboard {
                            toggle = Some(key);
                        } else if response.clicked() {
                            request = Some(Request::Open(scene.name.clone()));
                        }
                    }
                    ui.add_space(5.0);
                });
            y += height + SPACE;
        }
        if let Some(key) = toggle {
            let open = self.panel == Some(Panel::Edit(key));
            self.panel = (!open).then_some(Panel::Edit(key));
            self.confirm_delete = None;
        }
        divider(ui, y);
        y += 1.0 + SPACE;

        let adding = self.panel == Some(Panel::Add);
        let plus = button(ui, y, "dock-new");
        let fill = if adding { DESKTOP_ON } else { BUTTON };
        let (center, radius, fill) = tile(ui, &plus, "Nueva sesión", false, BRIGHT, fill, tip);
        ui.painter().circle_filled(center, radius, fill);
        let cross: &[&[[f32; 2]]] = &[&[[12., 5.], [12., 19.]], &[[5., 12.], [19., 12.]]];
        glyph(ui.painter(), center, 19.0, 2.0, GLYPH, cross);
        // Una sesión que aún se está creando no tiene casilla: gira en «Nueva».
        if matches!(self.saving, Some(SaveTarget::New(_))) {
            saving_badge(ui.painter(), center, ui.input(|i| i.time));
        }
        if plus.clicked() {
            self.panel = (!adding).then_some(Panel::Add);
            if !adding {
                self.new_name = self.suggested_name();
                self.focus = Some(new_name_id());
            }
        }
        y += ITEM + SPACE;

        let settings = button(ui, y, "dock-settings");
        let (center, radius, fill) = tile(ui, &settings, "Ajustes", false, BRIGHT, BUTTON, tip);
        ui.painter().circle_filled(center, radius, fill);
        let rails: &[&[[f32; 2]]] = &[
            &[[4., 8.], [13., 8.]],
            &[[17., 8.], [20., 8.]],
            &[[4., 16.], [7., 16.]],
            &[[11., 16.], [20., 16.]],
        ];
        glyph(ui.painter(), center, 19.0, 1.8, GLYPH, rails);
        let unit = 19.0 / 24.0;
        for knob in [vec2(3.0, -4.0), vec2(-3.0, 4.0)] {
            ui.painter()
                .circle_stroke(center + knob * unit, 2.0 * unit, Stroke::new(1.8 * unit, GLYPH));
        }
        if settings.clicked() {
            self.panel = None;
            self.show_settings(Some(Settings::Hotkeys));
        }
        y += ITEM + SPACE;

        let hide = button(ui, y, "dock-hide");
        let (center, radius, fill) = tile(ui, &hide, "Ocultar", false, BRIGHT, BUTTON, tip);
        ui.painter().circle_filled(center, radius, fill);
        let chevron: &[&[[f32; 2]]] = &[&[[9., 6.], [15., 12.], [9., 18.]]];
        glyph(ui.painter(), center, 19.0, 2.0, GLYPH, chevron);
        if hide.clicked() {
            self.panel = None;
            self.collapsed = true;
            self.entry = 0.0;
        }
        request
    }

    /// Errores y advertencias; los errores se quedan hasta cerrarlos.
    fn notice(&mut self, ui: &mut egui::Ui) {
        let wrapped = |ui: &mut egui::Ui, text: String, color: Color32| {
            ui.add(egui::Label::new(RichText::new(text).color(color)).wrap());
        };
        if !self.running {
            wrapped(ui, "spacedd no está en ejecución".into(), theme::DANGER);
            if ui.button("Iniciar spacedd").clicked() {
                self.start_daemon();
            }
        } else if let Some((text, error)) = self.message.clone() {
            wrapped(ui, text, if error { theme::DANGER } else { theme::TEXT });
            if error && ui.button("Entendido").clicked() {
                self.message = None;
            }
        }
    }

    fn edit_panel(&mut self, ui: &mut egui::Ui, key: u64) -> Option<Request> {
        let Some(index) = self.config.scenes.iter().position(|s| s.key == key) else {
            self.panel = None;
            return None;
        };
        let active = self.current().is_some_and(|s| s.key == key);
        let confirming = self
            .confirm_delete
            .is_some_and(|(k, at)| k == key && at.elapsed().as_secs() < 4);
        let mut request = None;
        let scene = &mut self.config.scenes[index];

        ui.horizontal(|ui| {
            let edit = egui::TextEdit::singleline(&mut scene.name)
                .id(session_name_id())
                .font(theme::semibold(16.0))
                .desired_width(ui.available_width() - 70.0);
            let response = ui.add(edit);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Nombre de la sesión"));
            self.editing |= response.has_focus();
            if ui.button("Listo").clicked() {
                self.panel = None;
            }
        });
        ui.add_space(6.0);
        if mark::appearance(ui, scene, &mut self.images) {
            request = Some(Request::PickImage(key, mark::Use::Mark));
        }
        ui.add_space(10.0);
        if mark::desktop_options(ui, scene) {
            request = Some(Request::PickImage(key, mark::Use::Wallpaper));
        }
        ui.add_space(10.0);
        ui.checkbox(&mut scene.keep, "No guardar al salir (plantilla)");
        mark::freeze_option(ui, scene);
        if active
            && ui
                .add_enabled(self.saving.is_none(), egui::Button::new("Guardar ahora"))
                .clicked()
        {
            request = Some(Request::SaveCurrent);
        }
        ui.add_space(10.0);
        let label = if confirming {
            "Confirmar: eliminar sesión"
        } else {
            "Eliminar sesión"
        };
        if ui.button(RichText::new(label).color(theme::DANGER)).clicked() {
            request = Some(Request::Delete(key));
        }
        if confirming {
            ui.label(RichText::new("Sus ventanas abiertas vuelven al escritorio.").color(theme::MUTED));
        }
        ui.add_space(8.0);
        self.notice(ui);
        request
    }

    fn add_panel(&mut self, ui: &mut egui::Ui) -> Option<Request> {
        let mut request = None;
        let label = ui.label(RichText::new("Nombre de la sesión nueva").font(theme::semibold(14.0)));
        let edit = egui::TextEdit::singleline(&mut self.new_name)
            .id(new_name_id())
            .desired_width(f32::INFINITY);
        let response = ui.add(edit).labelled_by(label.id);
        let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let idle = self.saving.is_none() && self.running;
        if theme::primary(ui, idle, "Guardar lo que tengo abierto").clicked() || enter {
            request = Some(Request::SaveAs(self.new_name.clone()));
        }
        if ui.add_enabled(idle, egui::Button::new("Empezar una vacía")).clicked() {
            request = Some(Request::NewEmpty(Some(self.new_name.clone())));
        }
        ui.add_space(6.0);
        self.notice(ui);
        request
    }
}
