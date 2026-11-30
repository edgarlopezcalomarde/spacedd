//! Vista simplificada: una columna de sesiones pegada a la derecha, con un panel a su
//! lado para editar, crear o ver avisos.

use super::{Overlay, Panel, Request, SAVED, SaveTarget, Settings, ease, mark, new_name_id, session_name_id};
use crate::theme;
use eframe::egui::{
    self, Align, Color32, CornerRadius, Layout, Rect, RichText, Sense, Stroke, StrokeKind, UiBuilder, Vec2, pos2, vec2,
};

const MARGIN: f32 = 16.0;
const DOCK: f32 = 96.0;
const PANEL: f32 = 312.0;
const GAP: f32 = 10.0;
const ITEM: f32 = 68.0;
/// Casillas bajo las sesiones: «Nueva», «Ajustes» y «Ocultar».
const BELOW: f32 = ITEM * 3.0 + 10.0;
/// Alto de lo que no son sesiones: lo anterior, «Escritorio» y separaciones.
const FIXED: f32 = BELOW + ITEM + 30.0;
/// Ancho de la ventana, quepa o no el panel: así no cambia de tamaño.
pub(super) const WIDTH: f32 = DOCK + PANEL + GAP + MARGIN * 2.0;

fn card(ui: &egui::Ui, rect: Rect) {
    let radius = CornerRadius::same(14);
    let shadow = egui::Shadow {
        offset: [0, 4],
        blur: 12,
        spread: 0,
        color: Color32::from_black_alpha(110),
    };
    ui.painter().add(shadow.as_shape(rect, radius));
    ui.painter()
        .rect(rect, radius, theme::BG, Stroke::new(1.0, theme::LINE), StrokeKind::Outside);
}

/// Marca de una acción del dock, con el dibujo que ponga `symbol`.
fn action(painter: &egui::Painter, rect: Rect, pressed: bool, symbol: impl FnOnce(egui::Pos2, Stroke)) {
    let fill = if pressed { theme::RAISED } else { theme::BG };
    painter.rect(
        rect,
        CornerRadius::same(11),
        fill,
        Stroke::new(1.5, theme::MUTED),
        StrokeKind::Inside,
    );
    symbol(rect.center(), Stroke::new(2.0, theme::TEXT));
}

/// Cuadrado de la marca dentro de una casilla.
fn mark_square(item: Rect) -> Rect {
    Rect::from_center_size(pos2(item.center().x, item.top() + 27.0), vec2(40.0, 40.0))
}

/// Esquina de la marca donde se indica el guardado.
fn badge(square: Rect) -> egui::Pos2 {
    square.right_bottom() - vec2(4.0, 4.0)
}

/// Arco que gira mientras se leen las ventanas.
fn saving_badge(painter: &egui::Painter, square: Rect, time: f64) {
    let center = badge(square);
    painter.circle_filled(center, 9.0, theme::BG);
    let start = (time * 7.0) as f32;
    let arc = (0..=14).map(|i| center + Vec2::angled(start + i as f32 * 0.33) * 5.0);
    painter.add(egui::Shape::line(arc.collect(), Stroke::new(2.0, theme::ACCENT)));
}

/// Marca de «guardada»: un anillo que se expande y una señal que luego se desvanece.
/// `done` va de 0 a 1.
fn saved_badge(painter: &egui::Painter, square: Rect, done: f32, animate: bool) {
    let pulse = done / 0.5;
    if animate && pulse < 1.0 {
        painter.rect_stroke(
            square.expand(3.0 + 9.0 * ease(pulse)),
            CornerRadius::same(16),
            Stroke::new(2.0, theme::ACCENT.gamma_multiply(1.0 - pulse)),
            StrokeKind::Outside,
        );
    }
    let appear = if animate { ease(done / 0.15) } else { 1.0 };
    let alpha = ((1.0 - done) / 0.2).clamp(0.0, 1.0);
    let center = badge(square);
    painter.circle_filled(center, 9.0 * (0.5 + 0.5 * appear), theme::ACCENT.gamma_multiply(alpha));
    let tick = [vec2(-4.0, 0.0), vec2(-1.0, 3.0), vec2(4.0, -3.0)];
    let points = tick.iter().map(|&p| center + p * appear).collect();
    painter.add(egui::Shape::line(
        points,
        Stroke::new(2.0, theme::ON_ACCENT.gamma_multiply(alpha)),
    ));
}

/// Casilla del dock: marca arriba y nombre debajo.
fn item(ui: &mut egui::Ui, name: &str, current: bool, draw: impl FnOnce(&egui::Painter, Rect)) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ITEM), Sense::click());
    response.widget_info(|| {
        let state = if current { ", sesión actual" } else { "" };
        egui::WidgetInfo::selected(egui::Role::Button, true, current, format!("{name}{state}"))
    });
    if ui.rect_contains_pointer(rect) || response.has_focus() {
        ui.painter().rect_filled(rect, CornerRadius::same(10), theme::SURFACE);
    }
    let square = mark_square(rect);
    draw(ui.painter(), square);
    // Al cambiar de sesión, el anillo se cierra sobre la nueva y se abre en la anterior.
    let ring = ease(ui.ctx().animate_bool(response.id.with("current"), current));
    if ring > 0.0 || response.has_focus() {
        let (color, gap) = if ring > 0.0 {
            (theme::ACCENT.gamma_multiply(ring), 3.0 + (1.0 - ring) * 4.0)
        } else {
            (theme::MUTED, 3.0)
        };
        ui.painter().rect_stroke(
            square.expand(gap),
            CornerRadius::same(14),
            Stroke::new(2.0, color),
            StrokeKind::Outside,
        );
    }
    let color = if current { theme::TEXT } else { theme::MUTED };
    let font = if current {
        theme::semibold(11.5)
    } else {
        theme::regular(11.5)
    };
    let mut job = egui::text::LayoutJob::simple_singleline(name.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 6.0);
    let galley = ui.painter().layout_job(job);
    let at = pos2(rect.center().x - galley.size().x / 2.0, square.bottom() + 5.0);
    ui.painter().galley(at, galley, color);
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

impl Overlay {
    /// Alto de la columna según cuántas sesiones hay.
    fn dock_height(&self) -> f32 {
        FIXED + ITEM * self.config.scenes.len() as f32
    }

    /// Alto del panel lateral, si toca mostrarlo.
    fn panel_height(&self) -> Option<f32> {
        match self.panel {
            Some(Panel::Edit(_)) => Some(680.0),
            Some(Panel::Add) => Some(220.0),
            None => (self.message.is_some() || !self.running).then_some(150.0),
        }
    }

    /// Devuelve lo pedido y las zonas de la ventana que se ven (con sitio para la sombra).
    pub(super) fn dock(&mut self, ui: &mut egui::Ui, t: f32) -> (Option<Request>, Vec<Rect>) {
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
        let mut request = self.keyboard(ui.ctx());

        let rest = column(screen.right() - MARGIN, DOCK, self.dock_height());
        let dock = rest.translate(slide);
        card(ui, dock);
        let visible = |card: Rect| card.expand(MARGIN).intersect(screen);
        let mut areas = vec![visible(rest)];
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(dock.shrink2(vec2(6.0, 8.0)))
                .layout(Layout::top_down(Align::Center)),
        );
        child.set_clip_rect(dock);
        request = self.dock_column(&mut child).or(request);

        let wanted = self.panel_height().map(|height| (self.panel, height));
        if wanted.is_some() {
            self.side = wanted;
        }
        let open = ui.ctx().animate_bool(egui::Id::unique("dock-side"), wanted.is_some());
        if open > 0.0
            && let Some((content, height)) = self.side
        {
            let enter = ease(open);
            let at = column(rest.left() - GAP, PANEL, height);
            areas.push(visible(at));
            // Entra desde el dock.
            let panel = at.translate(slide + vec2((1.0 - enter) * 18.0, 0.0));
            let inner = panel.shrink(14.0);
            let mut child = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
            child.multiply_opacity(enter);
            child.set_clip_rect(panel.expand(MARGIN));
            card(&child, panel);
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
        (request, areas)
    }

    fn dock_column(&mut self, ui: &mut egui::Ui) -> Option<Request> {
        let mut request = None;
        let current = self.current().map(|s| s.key);
        ui.spacing_mut().item_spacing.y = 0.0;
        if item(ui, "Escritorio", self.state.scene.is_none(), mark::paint_desktop).clicked() {
            request = Some(Request::Leave);
        }
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(4.0);

        let mut toggle = None;
        let list_height = (ui.available_height() - BELOW).max(ITEM);
        egui::ScrollArea::vertical()
            .id_salt("dock-sessions")
            .max_height(list_height)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for scene in &self.config.scenes {
                    let key = scene.key;
                    let images = &mut self.images;
                    let row = item(ui, &scene.name, current == Some(key), |painter, rect| {
                        mark::paint(painter, rect, scene, images);
                    });
                    let saving = matches!(self.saving, Some(SaveTarget::Existing(k)) if k == key);
                    let saved = self.saved.iter().find(|s| s.0 == key).map(|s| s.1 / SAVED);
                    if saving {
                        saving_badge(ui.painter(), mark_square(row.rect), ui.input(|i| i.time));
                    } else if let Some(done) = saved {
                        saved_badge(ui.painter(), mark_square(row.rect), done, self.config.animations);
                    }
                    if saving || saved.is_some() {
                        // También para quien usa un lector de pantalla.
                        let state = if saving { "guardando" } else { "guardada" };
                        let now = if current == Some(key) { ", sesión actual" } else { "" };
                        let label = format!("{}{now}, {state}", scene.name);
                        row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                    }
                    // Clic derecho (o F2 con el teclado) para editar o eliminar.
                    let keyboard = row.has_focus() && ui.input(|i| i.key_pressed(egui::Key::F2));
                    if row.secondary_clicked() || keyboard {
                        toggle = Some(key);
                    } else if row.clicked() {
                        request = Some(Request::Open(scene.name.clone()));
                    }
                }
            });
        if let Some(key) = toggle {
            let open = self.panel == Some(Panel::Edit(key));
            self.panel = (!open).then_some(Panel::Edit(key));
            self.confirm_delete = None;
        }

        ui.add_space(4.0);
        ui.separator();
        let adding = self.panel == Some(Panel::Add);
        let plus = item(ui, "Nueva", false, |painter, rect| {
            action(painter, rect, adding, |center, stroke| {
                for d in [vec2(8.0, 0.0), vec2(0.0, 8.0)] {
                    painter.line_segment([center - d, center + d], stroke);
                }
            });
        });
        // Una sesión que aún se está creando no tiene casilla: gira en «Nueva».
        if matches!(self.saving, Some(SaveTarget::New(_))) {
            saving_badge(ui.painter(), mark_square(plus.rect), ui.input(|i| i.time));
        }
        if plus.clicked() {
            self.panel = (!adding).then_some(Panel::Add);
            if !adding {
                self.new_name = self.suggested_name();
                self.focus = Some(new_name_id());
            }
        }
        let settings = item(ui, "Ajustes", false, |painter, rect| {
            action(painter, rect, false, |center, stroke| {
                // Tres controles deslizantes.
                for (dy, knob) in [(-7.0, 4.0), (0.0, -5.0), (7.0, 1.0)] {
                    let y = vec2(0.0, dy);
                    painter.line_segment([center + y - vec2(10.0, 0.0), center + y + vec2(10.0, 0.0)], stroke);
                    painter.circle_filled(center + y + vec2(knob, 0.0), 3.0, theme::TEXT);
                }
            });
        });
        if settings.clicked() {
            self.panel = None;
            self.show_settings(Some(Settings::Hotkeys));
        }
        let hide = item(ui, "Ocultar", false, |painter, rect| {
            action(painter, rect, false, |center, stroke| {
                // Doble flecha hacia el borde.
                for dx in [-5.0, 3.0] {
                    let tip = center + vec2(dx + 4.0, 0.0);
                    for dy in [-7.0, 7.0] {
                        painter.line_segment([center + vec2(dx - 2.0, dy), tip], stroke);
                    }
                }
            });
        });
        if hide.clicked() {
            self.close();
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
