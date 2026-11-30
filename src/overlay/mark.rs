//! La marca que distingue cada sesión: color con icono o inicial, color liso o imagen.

use crate::config::{Scene, parse_color};
use crate::theme;
use eframe::egui::color_picker::{Alpha, color_picker_color32};
use eframe::egui::{self, Color32, CornerRadius, Rect, Sense, Shape, Stroke, StrokeKind, pos2, vec2};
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

const PALETTE: [(&str, &str); 8] = [
    ("#4cc2a0", "Verde azulado"),
    ("#5b9cf0", "Azul"),
    ("#a98bf0", "Violeta"),
    ("#e8789a", "Rosa"),
    ("#f28286", "Rojo"),
    ("#e89a5c", "Naranja"),
    ("#e3c35c", "Amarillo"),
    ("#8a93a3", "Pizarra"),
];
/// Todos los colores de la paleta son claros: encima va tinta oscura.
const INK: Color32 = Color32::from_rgb(0x10, 0x12, 0x14);
pub const PLAIN: &str = "liso";
/// Lado en píxeles de las imágenes ya recortadas.
const SIDE: u32 = 96;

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
            Line(&[[3., 8.], [21., 8.], [21., 20.], [3., 20.], [3., 8.]]),
            Line(&[[9., 8.], [9., 4.], [15., 4.], [15., 8.]]),
            Line(&[[3., 13.], [21., 13.]]),
        ],
    ),
    (
        "codigo",
        "Código",
        &[
            Line(&[[8., 7.], [3., 12.], [8., 17.]]),
            Line(&[[16., 7.], [21., 12.], [16., 17.]]),
            Line(&[[14., 5.], [10., 19.]]),
        ],
    ),
    (
        "video",
        "Vídeo",
        &[
            Line(&[[3., 7.], [15., 7.], [15., 17.], [3., 17.], [3., 7.]]),
            Line(&[[15., 11.], [21., 7.], [21., 17.], [15., 13.]]),
        ],
    ),
    (
        "chat",
        "Chat",
        &[Line(&[
            [4., 5.],
            [20., 5.],
            [20., 16.],
            [11., 16.],
            [6., 20.],
            [6., 16.],
            [4., 16.],
            [4., 5.],
        ])],
    ),
    (
        "correo",
        "Correo",
        &[
            Line(&[[3., 6.], [21., 6.], [21., 18.], [3., 18.], [3., 6.]]),
            Line(&[[3., 7.], [12., 13.], [21., 7.]]),
        ],
    ),
    (
        "libro",
        "Libro",
        &[
            Line(&[
                [12., 7.],
                [8., 5.],
                [3., 5.],
                [3., 18.],
                [8., 18.],
                [12., 20.],
                [16., 18.],
                [21., 18.],
                [21., 5.],
                [16., 5.],
                [12., 7.],
            ]),
            Line(&[[12., 7.], [12., 20.]]),
        ],
    ),
    (
        "musica",
        "Música",
        &[
            Ring([7., 18.], 3.),
            Ring([17., 16.], 3.),
            Line(&[[10., 18.], [10., 6.], [20., 4.], [20., 16.]]),
        ],
    ),
    (
        "casa",
        "Casa",
        &[
            Line(&[[3., 11.], [12., 4.], [21., 11.]]),
            Line(&[[6., 9.], [6., 20.], [18., 20.], [18., 9.]]),
            Line(&[[10., 20.], [10., 14.], [14., 14.], [14., 20.]]),
        ],
    ),
    (
        "estrella",
        "Estrella",
        &[Line(&[
            [12., 4.],
            [14.4, 9.8],
            [20.6, 10.2],
            [15.8, 14.2],
            [17.3, 20.3],
            [12., 17.],
            [6.7, 20.3],
            [8.2, 14.2],
            [3.4, 10.2],
            [9.6, 9.8],
            [12., 4.],
        ])],
    ),
    (
        "grafica",
        "Gráfica",
        &[
            Line(&[[4., 4.], [4., 20.], [20., 20.]]),
            Line(&[[9., 20.], [9., 13.]]),
            Line(&[[13., 20.], [13., 8.]]),
            Line(&[[17., 20.], [17., 15.]]),
        ],
    ),
    (
        "globo",
        "Globo",
        &[
            Ring([12., 12.], 9.),
            Line(&[[3., 12.], [21., 12.]]),
            Line(&[
                [12., 3.],
                [8.8, 7.],
                [8., 12.],
                [8.8, 17.],
                [12., 21.],
                [15.2, 17.],
                [16., 12.],
                [15.2, 7.],
                [12., 3.],
            ]),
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
        .find(|c| !scenes.iter().any(|s| s.color == c.0))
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

/// Opción pulsable con anillo si está elegida; nueve caben en el panel del dock.
fn choice(ui: &mut egui::Ui, name: &str, selected: bool, draw: impl FnOnce(&egui::Painter, Rect)) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(31.0, 31.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, name));
    let mark = rect.shrink(4.0);
    draw(ui.painter(), mark);
    if selected || response.hovered() || response.has_focus() {
        let color = if selected || response.has_focus() {
            theme::ACCENT
        } else {
            theme::MUTED
        };
        ui.painter().rect_stroke(
            mark.expand(2.5),
            corner(mark.expand(2.5)),
            Stroke::new(1.5, color),
            StrokeKind::Outside,
        );
    }
    response.on_hover_text(name).clicked()
}

/// Selector de color, icono e imagen. `true` si se ha pedido elegir una imagen.
pub fn appearance(ui: &mut egui::Ui, scene: &mut Scene, images: &mut Images) -> bool {
    ui.label(egui::RichText::new("Color").color(theme::MUTED));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        for (value, name) in std::iter::once(("", "Sin color")).chain(PALETTE) {
            let selected = scene.color == value;
            let clicked = choice(ui, name, selected, |painter, rect| match parse_color(value) {
                Some([r, g, b]) => {
                    painter.rect_filled(rect, corner(rect), Color32::from_rgb(r, g, b));
                }
                None => {
                    painter.rect(
                        rect,
                        corner(rect),
                        theme::RAISED,
                        Stroke::new(1.0, theme::MUTED),
                        StrokeKind::Inside,
                    );
                }
            });
            if clicked {
                scene.color = value.into();
            }
        }
    });
    ui.label(egui::RichText::new("Dibujo").color(theme::MUTED));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let plain = [("", "Inicial del nombre"), (PLAIN, "Solo color")];
        for (value, name) in plain.into_iter().chain(ICONS.iter().map(|i| (i.0, i.1))) {
            let selected = scene.image.is_empty() && scene.icon == value;
            let preview = Scene {
                icon: value.into(),
                image: String::new(),
                ..scene.clone()
            };
            if choice(ui, name, selected, |painter, rect| paint(painter, rect, &preview, images)) {
                scene.icon = value.into();
                scene.image.clear();
            }
        }
    });
    let mut pick = false;
    ui.horizontal(|ui| {
        pick = ui.button("Elegir imagen…").clicked();
        if !scene.image.is_empty() && ui.button("Quitar imagen").clicked() {
            scene.image.clear();
        }
    });
    if !scene.image.is_empty() && images.get(ui.ctx(), &scene.image).is_none() {
        ui.label(egui::RichText::new("No se puede leer la imagen elegida.").color(theme::WARN));
    }
    pick
}

/// Casilla «Congelar sus programas al salir», marcada salvo que la sesión diga lo contrario.
pub fn freeze_option(ui: &mut egui::Ui, scene: &mut Scene) {
    let mut freeze = !scene.keep_running;
    if ui.checkbox(&mut freeze, "Congelar sus programas al salir").changed() {
        scene.keep_running = !freeze;
    }
    let help = "No gastan procesador hasta que vuelves. Los navegadores y las apps de llamadas, \
                mensajes o música nunca se congelan.";
    ui.add(egui::Label::new(egui::RichText::new(help).small().color(theme::MUTED)).wrap());
}

/// Fondos lisos a un clic; cualquier otro, con el selector.
const BACKGROUNDS: [(&str, &str); 8] = [
    ("#000000", "Fondo negro"),
    ("#1e1f22", "Fondo grafito"),
    ("#2f3b4a", "Fondo pizarra"),
    ("#1f3a5f", "Fondo azul"),
    ("#1f4d3f", "Fondo verde"),
    ("#3b2a5a", "Fondo morado"),
    ("#5a2330", "Fondo granate"),
    ("#d9dbe0", "Fondo claro"),
];

/// Fondo e iconos de la sesión. `true` si se ha pedido elegir una imagen de fondo.
pub fn desktop_options(ui: &mut egui::Ui, scene: &mut Scene) -> bool {
    ui.label(egui::RichText::new("Fondo de pantalla").color(theme::MUTED));
    let color = parse_color(&scene.wallpaper);
    let name = match color {
        Some(_) => Some(format!("Color liso {}", scene.wallpaper)),
        None => std::path::Path::new(&scene.wallpaper)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned()),
    };
    ui.add(egui::Label::new(name.as_deref().unwrap_or("El de siempre")).truncate());
    let mut pick = false;
    ui.horizontal(|ui| {
        pick = ui.button("Elegir imagen…").clicked();
        if name.is_some() && ui.button("Quitar fondo").clicked() {
            scene.wallpaper.clear();
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        for (value, label) in BACKGROUNDS {
            let clicked = choice(ui, label, scene.wallpaper == value, |painter, rect| {
                let [r, g, b] = parse_color(value).unwrap_or_default();
                let fill = Color32::from_rgb(r, g, b);
                // Con borde: los oscuros se confunden con el panel.
                painter.rect(rect, corner(rect), fill, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
            });
            if clicked {
                scene.wallpaper = value.into();
            }
        }
    });
    ui.collapsing("Color a medida", |ui| {
        let [r, g, b] = color.unwrap_or([0x1e, 0x1f, 0x22]);
        let mut chosen = Color32::from_rgb(r, g, b);
        if color_picker_color32(ui, &mut chosen, Alpha::Opaque) {
            scene.wallpaper = format!("#{:02x}{:02x}{:02x}", chosen.r(), chosen.g(), chosen.b());
        }
    });
    ui.checkbox(&mut scene.hide_icons, "Ocultar los iconos del escritorio");
    pick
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
