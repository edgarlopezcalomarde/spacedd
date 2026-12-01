//! La marca que distingue cada sesión: color con icono o inicial, color liso o imagen.

use crate::config::{Scene, parse_color};
use crate::overlay::widgets::{self, INK};
use crate::theme;
use eframe::egui::color_picker::{Alpha, color_picker_color32};
use eframe::egui::{self, Color32, CornerRadius, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};
use windows::Win32::Foundation::{GENERIC_READ, HWND};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
use windows::core::{HSTRING, w};

/// (color, el equivalente de versiones anteriores, nombre).
const PALETTE: [(&str, &str, &str); 8] = [
    ("#4cc9a0", "#4cc2a0", "Verde"),
    ("#5b9df5", "#5b9cf0", "Azul"),
    ("#b48cf2", "#a98bf0", "Violeta"),
    ("#ec7fa8", "#e8789a", "Rosa"),
    ("#f28b82", "#f28286", "Coral"),
    ("#f0a055", "#e89a5c", "Naranja"),
    ("#e8c65a", "#e3c35c", "Amarillo"),
    ("#8a93a6", "#8a93a3", "Gris"),
];
/// Marca de las sesiones sin color.
const NONE: Color32 = Color32::from_rgb(0x4a, 0x50, 0x5c);
pub const PLAIN: &str = "liso";
/// Ancho para el que están pensadas las rejillas y los interruptores.
pub const WIDTH: f32 = 320.0;
/// Lado en píxeles de las imágenes ya recortadas.
const SIDE: u32 = 96;
/// Lado en píxeles de los iconos de programas: se ven a 22 o 24.
const ICON: i32 = 48;

enum Part {
    Line(&'static [[f32; 2]]),
    Ring([f32; 2], f32),
}
use Part::{Line, Ring};

/// (clave en `config.toml`, nombre, trazos sobre una rejilla de 24).
const ICONS: [(&str, &str, &[Part]); 11] = [
    (
        "maletin",
        "Maletín",
        &[
            Line(&[[3., 7.], [21., 7.], [21., 20.], [3., 20.], [3., 7.]]),
            Line(&[[9., 7.], [9., 4.5], [15., 4.5], [15., 7.]]),
            Line(&[[3., 13.], [21., 13.]]),
        ],
    ),
    (
        "codigo",
        "Código",
        &[
            Line(&[[8., 8.], [4., 12.], [8., 16.]]),
            Line(&[[16., 8.], [20., 12.], [16., 16.]]),
            Line(&[[13.5, 5.], [10.5, 19.]]),
        ],
    ),
    (
        "video",
        "Vídeo",
        &[
            Line(&[[3., 6.], [16., 6.], [16., 18.], [3., 18.], [3., 6.]]),
            Line(&[[16., 10.], [21., 7.], [21., 17.], [16., 14.]]),
        ],
    ),
    (
        "chat",
        "Chat",
        &[Line(&[[4., 5.], [20., 5.], [20., 16.], [9., 16.], [4., 20.], [4., 5.]])],
    ),
    (
        "correo",
        "Correo",
        &[
            Line(&[[3., 5.], [21., 5.], [21., 19.], [3., 19.], [3., 5.]]),
            Line(&[[3., 7.], [12., 13.], [21., 7.]]),
        ],
    ),
    (
        "libro",
        "Lectura",
        &[
            Line(&[[5., 18.], [5., 4.], [19., 4.], [19., 20.], [7., 20.], [5.6, 19.4], [5., 18.]]),
            Line(&[[5., 18.], [5.6, 16.6], [7., 16.], [19., 16.]]),
        ],
    ),
    (
        "musica",
        "Música",
        &[
            Ring([6.5, 18.], 2.5),
            Ring([16.5, 16.], 2.5),
            Line(&[[9., 18.], [9., 6.], [19., 4.], [19., 16.]]),
        ],
    ),
    (
        "casa",
        "Casa",
        &[
            Line(&[[4., 11.], [12., 4.], [20., 11.]]),
            Line(&[[6., 10.], [6., 20.], [18., 20.], [18., 10.]]),
        ],
    ),
    (
        "estrella",
        "Favorito",
        &[Line(&[
            [12., 3.],
            [14.7, 8.6],
            [20.8, 9.5],
            [16.4, 13.8],
            [17.4, 19.9],
            [12., 17.],
            [6.6, 19.9],
            [7.6, 13.8],
            [3.2, 9.5],
            [9.3, 8.6],
            [12., 3.],
        ])],
    ),
    (
        "grafica",
        "Gráficos",
        &[
            Line(&[[5., 20.], [5., 14.]]),
            Line(&[[10., 20.], [10., 6.]]),
            Line(&[[15., 20.], [15., 11.]]),
            Line(&[[20., 20.], [20., 9.]]),
        ],
    ),
    (
        "globo",
        "Web",
        &[
            Ring([12., 12.], 9.),
            Line(&[[3., 12.], [21., 12.]]),
            Line(&[[12., 3.], [13.7, 6.], [14.3, 12.], [13.7, 18.], [12., 21.]]),
            Line(&[[12., 3.], [10.3, 6.], [9.7, 12.], [10.3, 18.], [12., 21.]]),
        ],
    ),
];

const MONITOR: &[Part] = &[
    Line(&[[3., 5.], [21., 5.], [21., 16.], [3., 16.], [3., 5.]]),
    Line(&[[8., 20.], [16., 20.]]),
    Line(&[[12., 16.], [12., 20.]]),
];

/// Primer color sin usar, para que las sesiones nuevas ya se distingan.
pub fn next_color(scenes: &[Scene]) -> String {
    PALETTE
        .iter()
        .find(|c| !scenes.iter().any(|s| s.color == c.0 || s.color == c.1))
        .unwrap_or(&PALETTE[scenes.len() % PALETTE.len()])
        .0
        .into()
}

fn corner(rect: Rect) -> CornerRadius {
    CornerRadius::same((rect.width() * 0.28) as u8)
}

/// Dibuja el icono `key` ocupando `area`. `false` si no es el nombre de ninguno.
pub fn symbol(painter: &egui::Painter, area: Rect, key: &str, color: Color32) -> bool {
    let icon = ICONS.iter().find(|i| i.0 == key);
    if let Some(icon) = icon {
        draw(painter, area, icon.2, color);
    }
    icon.is_some()
}

fn strokes(painter: &egui::Painter, rect: Rect, parts: &[Part], color: Color32) {
    draw(painter, rect.shrink(rect.width() * 0.2), parts, color);
}

fn draw(painter: &egui::Painter, area: Rect, parts: &[Part], color: Color32) {
    let unit = area.width() / 24.0;
    let at = |p: [f32; 2]| area.min + vec2(p[0], p[1]) * unit;
    let stroke = Stroke::new((unit * 1.8).max(1.2), color);
    for part in parts {
        match part {
            Line(points) => {
                painter.add(Shape::line(points.iter().map(|&p| at(p)).collect(), stroke));
            }
            Ring(center, radius) => {
                painter.circle_stroke(at(*center), radius * unit, stroke);
            }
        }
    }
}

/// Imágenes ya cargadas, por ruta. `None`: no se pudo leer.
#[derive(Default)]
pub struct Images(HashMap<String, Option<egui::TextureHandle>>);

impl Images {
    pub fn get(&mut self, ctx: &egui::Context, path: &str) -> Option<egui::TextureId> {
        if path.is_empty() {
            return None;
        }
        self.0
            .entry(path.into())
            .or_insert_with(|| {
                let pixels = decode(path).ok()?;
                let size = [SIDE as usize; 2];
                let image = egui::ColorImage::from_rgba_unmultiplied(size, &pixels);
                Some(ctx.load_texture(path, image, egui::TextureOptions::LINEAR))
            })
            .as_ref()
            .map(|texture| texture.id())
    }

    /// Icono de un programa; `None` si no tiene.
    // shortcut: se lee en el hilo de la interfaz la primera vez; si abrir «Procesos» con
    // cientos de programas se nota, pasarlo al hilo que los mide.
    pub fn icon(&mut self, ctx: &egui::Context, path: &str) -> Option<egui::TextureId> {
        self.0
            .entry(format!("icon:{path}"))
            .or_insert_with(|| {
                let pixels = crate::procs::icon(path, ICON)?;
                let size = [ICON as usize; 2];
                let image = egui::ColorImage::from_rgba_premultiplied(size, &pixels);
                Some(ctx.load_texture(path, image, egui::TextureOptions::LINEAR))
            })
            .as_ref()
            .map(|texture| texture.id())
    }

    /// Vuelve a leer una imagen (p. ej. al elegirla otra vez). `false` si no se puede.
    pub fn reload(&mut self, ctx: &egui::Context, path: &str) -> bool {
        self.0.remove(path);
        self.get(ctx, path).is_some()
    }
}

/// Recorte cuadrado central en RGBA de `SIDE` píxeles.
fn decode(path: &str) -> windows::core::Result<Vec<u8>> {
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder =
            factory.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        let frame = decoder.GetFrame(0)?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height)?;
        let side = width.min(height);
        let square = WICRect {
            X: ((width - side) / 2) as i32,
            Y: ((height - side) / 2) as i32,
            Width: side as i32,
            Height: side as i32,
        };
        let clipper = factory.CreateBitmapClipper()?;
        clipper.Initialize(&frame, &square)?;
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&clipper, SIDE, SIDE, WICBitmapInterpolationModeFant)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let mut pixels = vec![0; (SIDE * SIDE * 4) as usize];
        converter.CopyPixels(std::ptr::null(), SIDE * 4, &mut pixels)?;
        Ok(pixels)
    }
}

/// Para qué se elige una imagen.
#[derive(Clone, Copy, PartialEq)]
pub enum Use {
    Mark,
    Wallpaper,
}

/// Diálogo de Windows en su propio hilo, para no detener la interfaz.
pub fn pick_image(owner: isize, purpose: Use, repaint: egui::Context) -> Receiver<Option<String>> {
    let (reply, chosen) = channel();
    std::thread::spawn(move || {
        let ask = || -> windows::core::Result<String> {
            unsafe {
                CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
                let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
                dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
                    pszName: w!("Imágenes"),
                    pszSpec: match purpose {
                        Use::Mark => w!("*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.ico;*.webp"),
                        Use::Wallpaper => w!("*.png;*.jpg;*.jpeg;*.bmp"),
                    },
                }])?;
                dialog.Show(Some(HWND(owner as _)))?;
                let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
                let path = name.to_string();
                CoTaskMemFree(Some(name.0 as _));
                Ok(path?)
            }
        };
        // Cancelar el diálogo llega como error.
        let _ = reply.send(ask().ok());
        repaint.request_repaint();
    });
    chosen
}

/// Dibuja la marca de una sesión.
pub fn paint(painter: &egui::Painter, rect: Rect, scene: &Scene, images: &mut Images) {
    if let Some(texture) = images.get(painter.ctx(), &scene.image) {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.add(egui::epaint::RectShape::filled(rect, corner(rect), Color32::WHITE).with_texture(texture, uv));
        return;
    }
    let color = parse_color(&scene.color).map(|[r, g, b]| Color32::from_rgb(r, g, b));
    let ink = if color.is_some() { INK } else { theme::TEXT };
    painter.rect_filled(rect, corner(rect), color.unwrap_or(theme::RAISED));
    if scene.icon == PLAIN {
    } else if let Some(icon) = ICONS.iter().find(|i| i.0 == scene.icon) {
        strokes(painter, rect, icon.2, ink);
    } else if let Some(initial) = scene.name.trim().chars().next() {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            initial.to_uppercase(),
            theme::semibold(rect.width() * 0.45),
            ink,
        );
    }
}

/// Marca del escritorio (fuera de las sesiones).
pub fn paint_desktop(painter: &egui::Painter, rect: Rect) {
    painter.rect(
        rect,
        corner(rect),
        theme::SURFACE,
        Stroke::new(1.0, theme::LINE),
        StrokeKind::Inside,
    );
    strokes(painter, rect, MONITOR, theme::TEXT);
}

/// (color de la marca, tinta encima) según el color de la sesión.
pub fn accent(scene: &Scene) -> (Color32, Color32) {
    match parse_color(&scene.color) {
        Some([r, g, b]) => (Color32::from_rgb(r, g, b), INK),
        None => (NONE, widgets::BRIGHT),
    }
}

/// Marca redonda en el color pleno de la sesión.
pub fn paint_round(painter: &egui::Painter, center: egui::Pos2, radius: f32, scene: &Scene, images: &mut Images) {
    let area = Rect::from_center_size(center, egui::Vec2::splat(radius * 2.0));
    if let Some(texture) = images.get(painter.ctx(), &scene.image) {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let corner = CornerRadius::same(radius as u8);
        painter.add(egui::epaint::RectShape::filled(area, corner, Color32::WHITE).with_texture(texture, uv));
        return;
    }
    let (fill, ink) = accent(scene);
    painter.circle_filled(center, radius, fill);
    if scene.icon == PLAIN {
        painter.circle_filled(center, radius * 0.32, ink);
    } else if !symbol(
        painter,
        Rect::from_center_size(center, egui::Vec2::splat(radius * 0.92)),
        &scene.icon,
        ink,
    ) && let Some(initial) = scene.name.trim().chars().next()
    {
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            initial.to_uppercase(),
            theme::semibold(radius * 0.82),
            ink,
        );
    }
}

/// Rejilla de `columns` celdas iguales a lo ancho.
fn grid(ui: &mut egui::Ui, columns: usize, height: f32, count: usize, mut each: impl FnMut(&mut egui::Ui, usize, egui::Vec2)) {
    let size = vec2((ui.available_width() / columns as f32).floor(), height);
    // Las filas van seguidas, como una sola rejilla.
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        for row in 0..count.div_ceil(columns) {
            ui.horizontal(|ui| {
                for i in row * columns..((row + 1) * columns).min(count) {
                    each(ui, i, size);
                }
            });
        }
    });
}

/// Color e icono (o imagen) de la sesión. `true` si se ha pedido elegir una imagen.
pub fn appearance(ui: &mut egui::Ui, scene: &mut Scene, images: &mut Images) -> bool {
    widgets::heading(ui, "Color");
    let colors: Vec<(&str, &str, &str)> = std::iter::once(("", "", "Sin color")).chain(PALETTE).collect();
    grid(ui, 9, 36.0, colors.len(), |ui, i, size| {
        let (value, old, name) = colors[i];
        let selected = scene.color == value || (!old.is_empty() && scene.color == old);
        let clicked = widgets::cell(ui, size, 13.0, selected, name, |painter, center, radius, hover| {
            let fill = parse_color(value).map_or(NONE, |[r, g, b]| Color32::from_rgb(r, g, b));
            painter.circle_filled(center, radius, widgets::lift(fill, hover));
            painter.circle_stroke(center, radius - 0.5, Stroke::new(1.0, Color32::from_white_alpha(46)));
        });
        if clicked.clicked() {
            scene.color = value.into();
        }
    });
    ui.add_space(8.0);

    widgets::heading(ui, "Icono");
    let mut pick = false;
    let choices: Vec<(&str, &str)> = [("", "Letra"), (PLAIN, "Solo color")]
        .into_iter()
        .chain(ICONS.iter().map(|i| (i.0, i.1)))
        .collect();
    let (fill, ink) = accent(scene);
    // Las dos filas del diseño, con la casilla de la imagen al final.
    grid(ui, 7, 46.0, choices.len() + 1, |ui, i, size| {
        let Some(&(value, name)) = choices.get(i) else {
            let selected = !scene.image.is_empty();
            let response = widgets::cell(ui, size, 19.0, selected, "Elegir imagen", |painter, center, radius, hover| {
                if selected {
                    paint_round(painter, center, radius, scene, images);
                } else {
                    painter.circle_filled(center, radius, widgets::lift(widgets::SURFACE, hover));
                    widgets::dashed_circle(painter, center, radius);
                    let picture: &[&[[f32; 2]]] = &[
                        &[[3., 4.], [21., 4.], [21., 20.], [3., 20.], [3., 4.]],
                        &[[21., 16.], [16., 11.], [8., 19.]],
                    ];
                    widgets::glyph(painter, center, 18.0, 1.8, widgets::SOFT, picture);
                    painter.circle_stroke(center + vec2(-2.2, -1.5), 1.2, Stroke::new(1.3, widgets::SOFT));
                }
            });
            pick = response.clicked();
            return;
        };
        let selected = scene.image.is_empty() && scene.icon == value;
        let initial = scene
            .name
            .trim()
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_default();
        let response = widgets::cell(ui, size, 19.0, selected, name, |painter, center, radius, hover| {
            let (back, front) = if selected {
                (fill, ink)
            } else {
                (widgets::SURFACE, widgets::SOFT)
            };
            painter.circle_filled(center, radius, widgets::lift(back, hover));
            if value == PLAIN {
                painter.circle_filled(center, 7.0, front);
            } else if !symbol(painter, Rect::from_center_size(center, egui::Vec2::splat(18.0)), value, front) {
                painter.text(center, egui::Align2::CENTER_CENTER, &initial, theme::semibold(16.0), front);
            }
        });
        if response.clicked() {
            scene.icon = value.into();
            scene.image.clear();
        }
    });
    pick
}

/// Fondos lisos a un clic; cualquier otro, con el selector. (color, anterior, nombre)
const BACKGROUNDS: [(&str, &str, &str); 8] = [
    ("", "", "El de siempre"),
    ("#000000", "#000000", "Negro"),
    ("#2d3446", "#2f3b4a", "Pizarra"),
    ("#1e3a5f", "#1f3a5f", "Azul noche"),
    ("#1f4d3f", "#1f4d3f", "Verde bosque"),
    ("#3d2a5c", "#3b2a5a", "Ciruela"),
    ("#5c2434", "#5a2330", "Burdeos"),
    ("#e0e2e6", "#d9dbe0", "Gris claro"),
];

/// Fondo de pantalla de la sesión. `true` si se ha pedido elegir una imagen.
pub fn desktop_options(ui: &mut egui::Ui, scene: &mut Scene) -> bool {
    let mut pick = false;
    ui.horizontal(|ui| {
        widgets::heading(ui, "Fondo de pantalla");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            pick = widgets::pill(ui, "Elegir imagen…", widgets::Pill::Quiet, 34.0, false).clicked();
        });
    });
    let custom = ui.make_persistent_id("custom-wallpaper");
    let mut open = ui.data(|d| d.get_temp::<bool>(custom)).unwrap_or(false);
    let known = |value: &str, old: &str| scene.wallpaper == value || (!old.is_empty() && scene.wallpaper == old);
    let listed = BACKGROUNDS.iter().any(|b| known(b.0, b.1));
    let mut chosen = None;
    grid(ui, 9, 36.0, BACKGROUNDS.len() + 1, |ui, i, size| {
        let Some(&(value, old, name)) = BACKGROUNDS.get(i) else {
            let selected = !listed && parse_color(&scene.wallpaper).is_some();
            let response = widgets::cell(
                ui,
                size,
                13.0,
                selected,
                "Color a medida",
                |painter, center, radius, hover| {
                    painter.circle_filled(center, radius, widgets::lift(widgets::SURFACE, hover));
                    widgets::dashed_circle(painter, center, radius);
                    let cross: &[&[[f32; 2]]] = &[&[[12., 5.], [12., 19.]], &[[5., 12.], [19., 12.]]];
                    widgets::glyph(painter, center, 12.0, 2.4, widgets::SOFT, cross);
                },
            );
            if response.clicked() {
                open = !open;
            }
            return;
        };
        let selected = known(value, old);
        let response = widgets::cell(ui, size, 13.0, selected, name, |painter, center, radius, hover| {
            let fill = parse_color(value).map_or(widgets::SURFACE, |[r, g, b]| Color32::from_rgb(r, g, b));
            painter.circle_filled(center, radius, widgets::lift(fill, hover));
            painter.circle_stroke(center, radius - 0.5, Stroke::new(1.0, Color32::from_white_alpha(46)));
            if value.is_empty() {
                paint_desktop_glyph(painter, center, 14.0, widgets::SOFT);
            }
        });
        if response.clicked() {
            chosen = Some(value);
        }
    });
    if let Some(value) = chosen {
        scene.wallpaper = value.into();
        open = false;
    }
    ui.data_mut(|d| d.insert_temp(custom, open));
    if open {
        let [r, g, b] = parse_color(&scene.wallpaper).unwrap_or([0x1e, 0x1f, 0x22]);
        let mut picked = Color32::from_rgb(r, g, b);
        if color_picker_color32(ui, &mut picked, Alpha::Opaque) {
            scene.wallpaper = format!("#{:02x}{:02x}{:02x}", picked.r(), picked.g(), picked.b());
        }
    }
    let name = BACKGROUNDS
        .iter()
        .find(|b| scene.wallpaper == b.0 || (!b.1.is_empty() && scene.wallpaper == b.1))
        .map(|b| b.2.to_owned())
        .or_else(|| parse_color(&scene.wallpaper).map(|_| format!("Color {}", scene.wallpaper)))
        .unwrap_or_else(|| {
            let file = std::path::Path::new(&scene.wallpaper).file_name();
            file.map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()
        });
    let label = egui::RichText::new(format!("Fondo: {name}")).size(12.0).color(widgets::MUTED);
    ui.add(egui::Label::new(label).truncate());
    pick
}

/// Interruptores de la sesión. «Guardar al salir» solo existe en el modo dock.
pub fn switches(ui: &mut egui::Ui, scene: &mut Scene, dock: bool) {
    let colors = accent(scene);
    ui.spacing_mut().item_spacing.y = 4.0;
    widgets::switch_row(ui, &mut scene.hide_icons, colors, "Ocultar iconos del escritorio", "");
    if dock {
        ui.add_space(8.0);
        let mut save = !scene.keep;
        let help = "Si lo apagas, la sesión es una plantilla: siempre empieza igual.";
        widgets::switch_row(ui, &mut save, colors, "Guardar cambios al salir", help);
        scene.keep = !save;
    }
    ui.add_space(8.0);
    let mut freeze = !scene.keep_running;
    let help = "No gastan procesador hasta que vuelves. Navegadores y apps de llamadas, mensajes o música \
                nunca se congelan.";
    widgets::switch_row(ui, &mut freeze, colors, "Congelar programas al salir", help);
    scene.keep_running = !freeze;
}

/// El monitor del escritorio, sin fondo.
pub fn paint_desktop_glyph(painter: &egui::Painter, center: egui::Pos2, size: f32, color: Color32) {
    draw(
        painter,
        Rect::from_center_size(center, egui::Vec2::splat(size)),
        MONITOR,
        color,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_do_not_repeat_while_there_are_free_ones() {
        let mut scenes: Vec<Scene> = Vec::new();
        for _ in 0..PALETTE.len() {
            let color = next_color(&scenes);
            assert!(!scenes.iter().any(|s| s.color == color));
            scenes.push(Scene {
                color,
                ..Scene::default()
            });
        }
        assert!(parse_color(&next_color(&scenes)).is_some());
    }

    #[test]
    fn solid_wallpaper_is_a_readable_image() {
        let folder = std::env::temp_dir().join(format!("spacedd-fondo-{}", std::process::id()));
        let path = crate::desktop::solid(&folder, [0x1f, 0x3a, 0x5f], (70, 40)).unwrap();
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
        let pixels = decode(path.to_str().unwrap());
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(pixels.unwrap().chunks(4).all(|p| p == [0x1f, 0x3a, 0x5f, 255]));
    }

    #[test]
    fn decodes_the_central_square() {
        // BMP de 24 bits y 4×2: columnas rojas a los lados y azules en el centro.
        let (width, height) = (4u32, 2u32);
        let mut file = b"BM".to_vec();
        for v in [54 + 24, 0, 54, 40, width, height] {
            file.extend(v.to_le_bytes());
        }
        file.extend(1u16.to_le_bytes());
        file.extend(24u16.to_le_bytes());
        file.extend([0; 24]);
        for _ in 0..height {
            for x in 0..width {
                file.extend(if x == 1 || x == 2 { [255, 0, 0] } else { [0, 0, 255] });
            }
        }
        let path = std::env::temp_dir().join(format!("spacedd-mark-{}.bmp", std::process::id()));
        std::fs::write(&path, file).unwrap();
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
        let pixels = decode(path.to_str().unwrap());
        std::fs::remove_file(&path).unwrap();
        let pixels = pixels.unwrap();
        assert_eq!(pixels.len(), (SIDE * SIDE * 4) as usize);
        let middle = ((SIDE / 2) * SIDE + SIDE / 2) as usize * 4;
        assert_eq!(pixels[middle..middle + 4], [0, 0, 255, 255]);
        assert!(decode("no-existe.png").is_err());
    }
}
