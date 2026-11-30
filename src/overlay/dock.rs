//! Vista simplificada: una píldora de sesiones pegada a la derecha, con el nombre al pasar
//! por encima y un panel a su lado para editar, crear o ver avisos. «Ocultar» la pliega en
//! una pestaña.

use super::widgets::{self, BG, BRIGHT, INK, LINE, MUTED, Pill, QUIET, SURFACE};
use super::{MORPH, Overlay, Panel, RING, Request, SaveTarget, Settings, ease, ease_in_out, mark, new_name_id, session_name_id};
use crate::config::{Scene, parse_color};
use crate::theme;
use eframe::egui::{
    self, Color32, CornerRadius, Id, Layout, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, UiBuilder, Vec2,
    pos2, vec2,
};

// Medidas (a tamaño «Grande») y colores del diseño «mix».
const BUTTON: Color32 = SURFACE;
const DESKTOP_ON: Color32 = Color32::from_rgb(0x34, 0x39, 0x44);
const GLYPH: Color32 = widgets::SOFT;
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
const PANEL: f32 = 360.0;
const PANEL_PADDING: f32 = 20.0;
/// «Nueva», «Ajustes» y «Ocultar».
const ACTIONS: f32 = ITEM * 3.0 + SPACE * 2.0;
/// Alto sin sesiones ni la separación que sigue a cada una, aparte de las dos líneas.
const FIXED: f32 = PAD * 2.0 + ITEM + SPACE * 3.0 + ACTIONS;
/// Ancho de la ventana, quepa o no el panel: así no cambia de tamaño.
pub(super) const WIDTH: f32 = EDGE + PILL + SPACE + PANEL + MARGIN;

/// Nombre que se muestra junto a la casilla señalada: texto y altura.
pub(super) type Tip = (String, f32);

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

/// Radio del anillo de la sesión actual: crece desde dentro hasta el suyo, que no llega
/// al de la casilla vecina.
fn ring_radius(k: f32, selected: f32) -> f32 {
    (ITEM / 2.0 + 3.0 - (1.0 - selected) * 1.5) * k
}

/// Cómo se dibuja una casilla en este fotograma.
#[derive(Clone, Copy)]
struct Look {
    center: Pos2,
    radius: f32,
    /// De 0 a 1: cuánto está señalada y cuánto es ya la actual.
    hover: f32,
    selected: f32,
}

/// Lo que comparten las casillas: nombre accesible, brillo y encogido, anillo de la actual
/// y aviso de cuál está señalada. `k` es la proporción del dock.
#[allow(clippy::too_many_arguments)]
fn tile(
    ui: &egui::Ui,
    response: &Response,
    name: &str,
    current: bool,
    ring: Color32,
    k: f32,
    morph: f32,
    tip: &mut Option<Tip>,
) -> Look {
    response.widget_info(|| {
        let state = if current { ", sesión actual" } else { "" };
        egui::WidgetInfo::selected(egui::Role::Button, true, current, format!("{name}{state}"))
    });
    let center = response.rect.center();
    let ctx = ui.ctx();
    let pressed = ctx.animate_bool(response.id.with("pressed"), response.is_pointer_button_down_on());
    let radius = ITEM * k / 2.0 * (1.0 - 0.05 * pressed);
    let pointed = response.hovered() || response.has_focus();
    if pointed {
        *tip = Some((name.to_owned(), center.y));
    }
    let hover = ctx.animate_bool(response.id.with("hover"), pointed);
    // El resalte pasa de la sesión anterior a la nueva.
    let time = if current { morph } else { morph / 2.0 };
    let selected = ease_in_out(ctx.animate_bool_with_time(response.id.with("current"), current, time));
    if selected > 0.0 {
        let stroke = Stroke::new(2.0, ring.gamma_multiply(selected));
        ui.painter().circle_stroke(center, ring_radius(k, selected), stroke);
    } else if response.has_focus() {
        ui.painter()
            .circle_stroke(center, ring_radius(k, 1.0), Stroke::new(2.0, BRIGHT));
    }
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    Look {
        center,
        radius,
        hover,
        selected,
    }
}

fn paint_desktop(painter: &egui::Painter, center: Pos2, k: f32) {
    let unit = 22.0 * k / 24.0;
    let screen = Rect::from_min_max(center + vec2(-9.0, -8.0) * unit, center + vec2(9.0, 4.0) * unit);
    painter.rect_stroke(
        screen,
        CornerRadius::same(3),
        Stroke::new(1.8 * unit, BRIGHT),
        StrokeKind::Middle,
    );
    let stand: &[&[[f32; 2]]] = &[&[[8., 20.], [16., 20.]], &[[12., 16.], [12., 20.]]];
    widgets::glyph(painter, center, 22.0 * k, 1.8, BRIGHT, stand);
}

/// Marca redonda de una sesión: su color apagado, o vivo si es la actual.
fn session_mark(painter: &egui::Painter, look: Look, k: f32, scene: &Scene, images: &mut mark::Images) {
    let Look {
        center,
        radius,
        hover,
        selected,
    } = look;
    let area = Rect::from_center_size(center, Vec2::splat(radius * 2.0));
    if let Some(texture) = images.get(painter.ctx(), &scene.image) {
        let light = 170.0 + 85.0 * hover.max(selected);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let corner = CornerRadius::same(radius as u8);
        let shade = Color32::from_gray(light as u8);
        painter.add(egui::epaint::RectShape::filled(area, corner, shade).with_texture(texture, uv));
        return;
    }
    let color = parse_color(&scene.color).map_or(SLATE, |[r, g, b]| Color32::from_rgb(r, g, b));
    let fill = mix(mix(BG, color, 0.22), color, selected);
    let ink = mix(color, INK, selected);
    painter.circle_filled(center, radius, widgets::lift(fill, hover));
    if scene.icon == mark::PLAIN {
        painter.circle_filled(center, 7.0 * k, color.gamma_multiply(1.0 - selected));
    } else if !mark::symbol(
        painter,
        Rect::from_center_size(center, Vec2::splat(22.0 * k)),
        &scene.icon,
        ink,
    ) && let Some(initial) = scene.name.trim().chars().next()
    {
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            initial.to_uppercase(),
            theme::semibold(17.0 * k),
            ink,
        );
    }
}

/// Arco que gira en la esquina de una casilla mientras se leen las ventanas.
fn saving_badge(painter: &egui::Painter, tile: Pos2, k: f32, time: f64) {
    let center = tile + vec2(15.0, 15.0) * k;
    painter.circle_filled(center, 9.0, BG);
    let start = (time * 7.0) as f32;
    let arc = (0..=14).map(|i| center + Vec2::angled(start + i as f32 * 0.33) * 5.0);
    painter.add(Shape::line(arc.collect(), Stroke::new(2.0, theme::ACCENT)));
}

impl Overlay {
    /// Alto de la píldora según cuántas sesiones hay.
    fn dock_height(&self) -> f32 {
        let sessions = (ITEM + SPACE) * self.config.scenes.len() as f32;
        (FIXED + sessions) * self.config.dock_size.scale() + 2.0
    }

    /// Alto del panel lateral, si toca mostrarlo.
    fn panel_height(&self) -> Option<f32> {
        let open = self.panel.is_some() || self.message.is_some() || !self.running;
        // Lo que ocupó su contenido al dibujarlo, más el relleno.
        open.then_some(self.panel_content + 2.0 * PANEL_PADDING)
    }

    /// Devuelve lo pedido y las zonas de la ventana que se ven (con sitio para la sombra).
    pub(super) fn dock(&mut self, ui: &mut egui::Ui, t: f32) -> (Option<Request>, Vec<Rect>) {
        // Un error no puede quedarse escondido tras la pestaña.
        if self.collapsed && self.message.as_ref().is_some_and(|m| m.1) {
            self.collapsed = false;
        }
        let mut request = self.keyboard(ui.ctx());
        // De 0 (desplegado) a 1 (plegado): la píldora sale mientras entra la pestaña.
        let morph = if self.config.animations { MORPH } else { 0.0 };
        let fold = ui
            .ctx()
            .animate_bool_with_time(Id::unique("dock-fold"), self.collapsed, morph);
        let fold = ease_in_out(fold);
        let mut areas = Vec::new();
        if fold > 0.0 {
            areas.push(self.tab(ui, t * fold));
        }
        if fold >= 1.0 {
            return (request, areas);
        }
        let k = self.config.dock_size.scale();
        let screen = ui.max_rect();
        let room = screen.height() - MARGIN * 2.0;
        // Entra y sale deslizándose desde el borde.
        let slide = vec2((1.0 - t) * 24.0 + fold * (PILL * k + EDGE), 0.0);
        // Posición en reposo: el recorte se calcula con ella para no cambiar al animar.
        let column = |right: f32, width: f32, height: f32| {
            let size = vec2(width, height.min(room));
            Rect::from_min_size(pos2(right - width, screen.center().y - size.y / 2.0), size)
        };
        ui.set_opacity(t * (1.0 - fold));

        let rest = column(screen.right() - EDGE, PILL * k, self.dock_height());
        let pill = rest.translate(slide);
        widgets::card(ui.painter(), pill, (PILL * k / 2.0) as u8);
        let visible = |card: Rect| card.expand(MARGIN).intersect(screen);
        areas.push(visible(rest));
        let mut tip = None;
        let from_column = self.dock_column(ui, pill, &mut tip);
        // Lo que se está plegando ya no manda.
        request = from_column.filter(|_| !self.collapsed).or(request);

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
            let strength = enter * (1.0 - fold);
            let inner = panel.shrink(PANEL_PADDING);
            let mut child = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(egui::Align::Min)));
            child.set_opacity(t * strength);
            child.set_clip_rect(panel.expand(MARGIN));
            widgets::card(child.painter(), panel, 32);
            child.set_clip_rect(panel);
            let drawn = egui::ScrollArea::vertical()
                .id_salt("dock-panel")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(&mut child, |ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    // Los anillos de foco sobresalen del contenido: sin este margen se cortan.
                    ui.set_clip_rect(ui.clip_rect().expand(4.0));
                    match content {
                        Some(Panel::Edit(key)) => self.edit_panel(ui, key),
                        Some(Panel::Add) => self.add_panel(ui),
                        Some(Panel::Removed) => self.removed_panel(ui),
                        None => {
                            self.notice(ui);
                            None
                        }
                    }
                });
            if wanted.is_some() && (drawn.content_size.y - self.panel_content).abs() > 0.5 {
                self.panel_content = drawn.content_size.y;
                ui.ctx().request_repaint();
            }
            let from_panel = drawn.inner;
            // Lo que se está yendo ya no manda.
            request = request.or(from_panel.filter(|_| wanted.is_some()));
        }
        // El panel ocupa el sitio del nombre.
        if wanted.is_some() || self.collapsed {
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
    fn tab(&mut self, ui: &mut egui::Ui, shown: f32) -> Rect {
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
        let mut painter = ui.painter().clone();
        painter.set_opacity(shown);
        painter.rect(
            bar.translate(vec2((1.0 - shown) * width, 0.0)),
            radius,
            color.unwrap_or(BG),
            line,
            StrokeKind::Inside,
        );
        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.collapsed = false;
        }
        hit
    }

    fn dock_column(&mut self, ui: &mut egui::Ui, pill: Rect, tip: &mut Option<Tip>) -> Option<Request> {
        let mut request = None;
        let current = self.current().map(|s| s.key);
        let k = self.config.dock_size.scale();
        let morph = if self.config.animations { RING } else { 0.0 };
        let (item, space, pad) = (ITEM * k, SPACE * k, PAD * k);
        let square = |top: f32| Rect::from_min_size(pos2(pill.center().x - item / 2.0, top), Vec2::splat(item));
        let divider = |ui: &egui::Ui, y: f32| {
            let half = vec2(12.0 * k, 0.0);
            let middle = pos2(pill.center().x, y + 0.5);
            ui.painter()
                .line_segment([middle - half, middle + half], Stroke::new(1.0, LINE));
        };
        let button = |ui: &mut egui::Ui, top: f32, id: &str| {
            ui.interact(square(top), Id::unique(id), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
        };
        // Casilla de botón: fondo que se aclara al señalarla.
        let face = |ui: &egui::Ui, look: Look, fill: Color32| {
            ui.painter()
                .circle_filled(look.center, look.radius, widgets::lift(fill, look.hover));
        };
        let mut y = pill.top() + pad;

        let desktop = button(ui, y, "dock-desktop");
        let on = self.state.scene.is_none();
        let look = tile(ui, &desktop, "Escritorio", on, BRIGHT, k, morph, tip);
        face(ui, look, mix(BUTTON, DESKTOP_ON, look.selected));
        paint_desktop(ui.painter(), look.center, k);
        if desktop.clicked() {
            request = Some(Request::Leave);
        }
        y += item + space;
        divider(ui, y);
        y += 1.0 + space;

        let mut toggle = None;
        let count = self.config.scenes.len() as f32;
        if count > 0.0 {
            let wanted = count * (item + space) - space;
            let room = pill.bottom() - pad - ACTIONS * k - space * 2.0 - 1.0 - y;
            let height = wanted.min(room.max(item));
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
                            ui.add_space(space);
                        }
                        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), item), Sense::hover());
                        let at = Rect::from_center_size(row.center(), Vec2::splat(item));
                        let response = ui
                            .interact(at, Id::unique(("dock-session", key)), Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        let on = current == Some(key);
                        let ring = parse_color(&scene.color).map_or(SLATE, |[r, g, b]| Color32::from_rgb(r, g, b));
                        let look = tile(ui, &response, &scene.name, on, ring, k, morph, tip);
                        session_mark(ui.painter(), look, k, scene, &mut self.images);
                        if matches!(self.saving, Some(SaveTarget::Existing(s)) if s == key) {
                            saving_badge(ui.painter(), look.center, k, ui.input(|i| i.time));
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
            y += height + space;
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
        let look = tile(ui, &plus, "Nueva sesión", false, BRIGHT, k, morph, tip);
        face(ui, look, if adding { DESKTOP_ON } else { BUTTON });
        let cross: &[&[[f32; 2]]] = &[&[[12., 5.], [12., 19.]], &[[5., 12.], [19., 12.]]];
        widgets::glyph(ui.painter(), look.center, 19.0 * k, 2.0, GLYPH, cross);
        // Una sesión que aún se está creando no tiene casilla: gira en «Nueva».
        if matches!(self.saving, Some(SaveTarget::New(_))) {
            saving_badge(ui.painter(), look.center, k, ui.input(|i| i.time));
        }
        if plus.clicked() {
            self.panel = (!adding).then_some(Panel::Add);
            if !adding {
                self.new_name = self.suggested_name();
                self.focus = Some(new_name_id());
            }
        }
        y += item + space;

        let settings = button(ui, y, "dock-settings");
        let look = tile(ui, &settings, "Ajustes", false, BRIGHT, k, morph, tip);
        face(ui, look, BUTTON);
        let rails: &[&[[f32; 2]]] = &[
            &[[4., 8.], [13., 8.]],
            &[[17., 8.], [20., 8.]],
            &[[4., 16.], [7., 16.]],
            &[[11., 16.], [20., 16.]],
        ];
        widgets::glyph(ui.painter(), look.center, 19.0 * k, 1.8, GLYPH, rails);
        let unit = 19.0 * k / 24.0;
        for knob in [vec2(3.0, -4.0), vec2(-3.0, 4.0)] {
            ui.painter()
                .circle_stroke(look.center + knob * unit, 2.0 * unit, Stroke::new(1.8 * unit, GLYPH));
        }
        if settings.clicked() {
            self.panel = None;
            self.show_settings(Some(Settings::General));
        }
        y += item + space;

        let hide = button(ui, y, "dock-hide");
        let look = tile(ui, &hide, "Ocultar", false, BRIGHT, k, morph, tip);
        face(ui, look, BUTTON);
        let chevron: &[&[[f32; 2]]] = &[&[[9., 6.], [15., 12.], [9., 18.]]];
        widgets::glyph(ui.painter(), look.center, 19.0 * k, 2.0, GLYPH, chevron);
        if hide.clicked() {
            self.panel = None;
            self.collapsed = true;
        }
        request
    }

    /// Errores y advertencias; los errores se quedan hasta cerrarlos.
    fn notice(&mut self, ui: &mut egui::Ui) {
        let wrapped = |ui: &mut egui::Ui, text: String, color: Color32| {
            ui.add(egui::Label::new(RichText::new(text).color(color)).wrap());
        };
        if !self.running {
            wrapped(ui, "spacedd no está en ejecución".into(), widgets::DANGER);
            if widgets::pill(ui, "Iniciar spacedd", Pill::Quiet, 40.0, false).clicked() {
                self.start_daemon();
            }
        } else if let Some((text, error)) = self.message.clone() {
            wrapped(ui, text, if error { widgets::DANGER } else { QUIET });
            if error && widgets::pill(ui, "Entendido", Pill::Quiet, 36.0, false).clicked() {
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
        let idle = self.saving.is_none();
        let mut request = None;
        let mut done = false;
        let scene = &mut self.config.scenes[index];

        ui.horizontal(|ui| {
            let (at, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
            mark::paint_round(ui.painter(), at.center(), 22.0, scene, &mut self.images);
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                done = widgets::pill(ui, "Listo", Pill::Primary, 44.0, false).clicked();
                let width = ui.available_width();
                self.editing |= name_field(ui, &mut scene.name, session_name_id(), width, "Nombre de la sesión").0;
            });
        });
        ui.add_space(8.0);
        if mark::appearance(ui, scene, &mut self.images) {
            request = Some(Request::PickImage(key, mark::Use::Mark));
        }
        ui.add_space(8.0);
        if mark::desktop_options(ui, scene) {
            request = Some(Request::PickImage(key, mark::Use::Wallpaper));
        }
        ui.add_space(6.0);
        let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(line, 0.0, LINE);
        ui.add_space(6.0);
        mark::switches(ui, scene, true);
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if widgets::pill(ui, "Eliminar sesión", Pill::Danger, 44.0, true).clicked() {
                request = Some(Request::Delete(key));
            }
            if active {
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(idle, |ui| {
                        if widgets::pill(ui, "Guardar ahora", Pill::Quiet, 44.0, false).clicked() {
                            request = Some(Request::SaveCurrent);
                        }
                    });
                });
            }
        });
        if done {
            self.panel = None;
        }
        self.notice(ui);
        request
    }

    /// Lo que queda al borrar una sesión: la ocasión de arrepentirse.
    fn removed_panel(&mut self, ui: &mut egui::Ui) -> Option<Request> {
        let mut request = None;
        let name = self.removed.as_ref().map(|r| r.1.name.clone()).unwrap_or_default();
        let title = RichText::new("Sesión eliminada").font(theme::semibold(15.0)).color(BRIGHT);
        ui.label(title);
        let help = format!("«{name}» ya no está. Sus ventanas abiertas vuelven al escritorio.");
        ui.add(egui::Label::new(RichText::new(help).size(13.0).color(MUTED)).wrap());
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if widgets::pill(ui, "Deshacer", Pill::Primary, 44.0, false).clicked() {
                request = Some(Request::Undo);
            }
            if widgets::pill(ui, "Listo", Pill::Quiet, 44.0, false).clicked() {
                self.panel = None;
            }
        });
        self.notice(ui);
        request
    }

    fn add_panel(&mut self, ui: &mut egui::Ui) -> Option<Request> {
        let mut request = None;
        widgets::heading(ui, "Sesión nueva");
        let width = ui.available_width();
        let (focused, entered) = name_field(ui, &mut self.new_name, new_name_id(), width, "Nombre de la sesión nueva");
        self.editing |= focused;
        let idle = self.saving.is_none() && self.running;
        ui.add_space(4.0);
        ui.add_enabled_ui(idle, |ui| {
            if widgets::pill(ui, "Guardar lo que tengo abierto", Pill::Primary, 44.0, false).clicked() || entered {
                request = Some(Request::SaveAs(self.new_name.clone()));
            }
            if widgets::pill(ui, "Empezar una vacía", Pill::Quiet, 44.0, false).clicked() {
                request = Some(Request::NewEmpty(Some(self.new_name.clone())));
            }
        });
        self.notice(ui);
        request
    }
}

/// Campo de nombre en forma de cápsula. Devuelve (tiene el foco, se ha pulsado Intro).
fn name_field(ui: &mut egui::Ui, value: &mut String, id: Id, width: f32, name: &str) -> (bool, bool) {
    let frame = egui::Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(22))
        .inner_margin(egui::Margin::symmetric(16, 7));
    let shown = frame.show(ui, |ui| {
        let edit = egui::TextEdit::singleline(value)
            .id(id)
            .font(theme::semibold(15.0))
            .text_color(BRIGHT)
            .frame(egui::Frame::NONE)
            .align(egui::Align2::LEFT_CENTER)
            .min_size(vec2(0.0, 30.0))
            .desired_width(width - 34.0);
        ui.add(edit)
    });
    let response = shown.inner;
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, name));
    if response.has_focus() {
        ui.painter().rect_stroke(
            shown.response.rect.expand(1.0),
            CornerRadius::same(23),
            Stroke::new(2.0, BRIGHT),
            StrokeKind::Outside,
        );
    }
    let entered = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    (response.has_focus(), entered)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DockSize;

    #[test]
    fn neighbouring_rings_never_overlap() {
        for size in [DockSize::Mini, DockSize::Pequeno, DockSize::Mediano, DockSize::Grande] {
            let k = size.scale();
            // Con medio trazo por fuera de cada uno.
            let outer = ring_radius(k, 1.0) + 1.0;
            assert!(2.0 * outer <= (ITEM + SPACE) * k, "{size:?}");
            assert!(ring_radius(k, 0.0) < ring_radius(k, 1.0), "nunca más grande al animar");
        }
    }
}
