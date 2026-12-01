//! Interfaz de sesiones: paleta central o dock lateral. Es un proceso propio que solo
//! existe mientras se usa.

mod dock;
mod mark;
mod page;
mod processes;
mod session;
mod settings;
pub mod widgets;

use crate::capture::{self, Capturer, Snapshot};
use crate::config::{self, Config, Mode, Scene};
use crate::daemon;
use crate::model::{ActiveScene, Model};
use crate::theme;
use crate::win::{self, OVERLAY_TITLE, wide};
use eframe::egui::{self, Align, Color32, CornerRadius, Id, Key, Layout, Modifiers, Rect, Stroke, StrokeKind, UiBuilder, vec2};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{CombineRgn, CreateRectRgn, DeleteObject, GetWindowRgnBox, HRGN, RGN_OR, SetWindowRgn};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const NOTICE: Duration = Duration::from_secs(4);
const FADE_IN: f32 = 0.3;
const FADE_OUT: f32 = 0.24;
/// Plegar y desplegar el dock.
const MORPH: f32 = 0.34;
/// Marcar la sesión elegida; la anterior se suelta en la mitad, para que al cambiar
/// deprisa no se junten dos transiciones.
const RING: f32 = 0.18;
/// Cambios dentro de la interfaz: panel del dock y sesión señalada.
const SWAP: f32 = 0.2;
const HEADER: f32 = 60.0;
const FOOTER: f32 = 56.0;
const LIST: f32 = 300.0;

/// Panel que acompaña al dock.
#[derive(Clone, Copy, PartialEq)]
enum Panel {
    Edit(u64),
    Add,
    /// Acaba de borrarse una sesión y se puede deshacer.
    Removed,
}

enum Job {
    Scan,
    Capture,
}

enum Reply {
    Scanned(Snapshot),
    Captured(Snapshot),
}

/// Fila elegida en la lista de la derecha.
#[derive(Clone, Copy, PartialEq)]
enum Pick {
    Desktop,
    Session(u64),
}

enum SaveTarget {
    Existing(u64),
    New(String),
}

/// Lo que piden los controles; se ejecuta al terminar de dibujar.
enum Request {
    Open(String),
    Leave,
    SaveCurrent,
    SaveAs(String),
    /// Con el nombre pedido, o uno propuesto.
    NewEmpty(Option<String>),
    Delete(u64),
    PickImage(u64, mark::Use),
    /// Recupera la última sesión borrada desde el dock.
    Undo,
}

/// Página de los ajustes, cuando están abiertos.
#[derive(PartialEq, Clone, Copy)]
enum Settings {
    Processes,
    General,
    Session(u64),
}

/// Atajo que se está grabando.
#[derive(PartialEq, Clone, Copy)]
enum Slot {
    /// Uno de los generales, por su posición.
    Global(usize),
    Session(u64),
}

struct Overlay {
    config: Config,
    /// Última versión guardada en disco.
    persisted: Config,
    /// El archivo tal como lo dejó la interfaz, para notar lo que escriban otros.
    written: Config,
    /// Versión que no pasó la validación: no se reintenta hasta que cambie.
    rejected: Option<Config>,
    next_key: u64,
    state: Model,
    state_read: Instant,
    running: bool,
    live: Option<Snapshot>,
    scanned: Instant,
    busy: bool,
    jobs: Sender<Job>,
    replies: Receiver<Reply>,
    saving: Option<SaveTarget>,
    pick: Pick,
    settings: Option<Settings>,
    search: String,
    new_name: String,
    /// Resultado de la última acción: (texto, es error).
    message: Option<(String, bool)>,
    confirm_delete: Option<(u64, Instant)>,
    noticed: Option<(String, Instant)>,
    /// Hay un campo de texto con el foco: aún no se guarda.
    editing: bool,
    focus: Option<Id>,
    frames: u32,
    /// Segundos de la entrada en curso y, al cerrar, de la salida.
    entry: f32,
    closing: Option<f32>,
    /// Vista que se está desvaneciendo: sus segundos y los ajustes que se verán después.
    leaving: Option<(f32, Option<Settings>)>,
    done: bool,
    /// (dock, ajustes) a la vista y desde cuándo, para animar la entrada de cada una.
    view: (bool, bool),
    view_age: f32,
    /// Último panel del dock mostrado, que sigue dibujándose mientras se desvanece.
    side: Option<(Option<Panel>, f32)>,
    autostart: bool,
    /// Pantalla en la que se abrió.
    monitor: usize,
    panel: Option<Panel>,
    images: mark::Images,
    /// Imagen que se está eligiendo para una sesión.
    picking: Option<(u64, mark::Use, Receiver<Option<String>>)>,
    /// Dock plegado en una pestaña, y el último nombre mostrado junto a él.
    collapsed: bool,
    /// Última sesión borrada desde el dock: (posición, contenido).
    removed: Option<(usize, Scene)>,
    /// Alto que ocupó el contenido del panel del dock.
    panel_content: f32,
    /// Atajo que se está grabando en los ajustes.
    recording: Option<Slot>,
    procs: processes::View,
    tip: Option<dock::Tip>,
    /// Zonas a las que está recortada la ventana (modo dock), en píxeles.
    region: Vec<[i32; 4]>,
    context: egui::Context,
}

fn search_id() -> Id {
    Id::unique("search")
}

fn new_name_id() -> Id {
    Id::unique("new-name")
}

fn session_name_id() -> Id {
    Id::unique("session-name")
}

pub fn run(save: bool) -> Result<(), String> {
    let (mutex, title) = (wide(&win::instance(r"Local\spacedd-overlay")), wide(OVERLAY_TITLE));
    unsafe {
        CreateMutexW(null(), 0, mutex.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let open = FindWindowW(null(), title.as_ptr());
            // Cualquiera de los dos atajos la oculta si ya está abierta.
            if !open.is_null() {
                PostMessageW(open, WM_CLOSE, 0, 0);
            }
            return Ok(());
        }
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(OVERLAY_TITLE)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_inner_size([1000.0, 660.0])
            // Nace fuera de la pantalla: hasta colocarla y recortarla se vería un recuadro.
            .with_position([-32000.0, -32000.0]),
        ..Default::default()
    };
    eframe::run_native(
        OVERLAY_TITLE,
        options,
        Box::new(move |cc| Ok(Box::new(Overlay::new(&cc.egui_ctx, save)))),
    )
    .map_err(|e| e.to_string())
}

/// Hueco a la izquierda de cada fila para la marca de la sesión.
const MARK: f32 = 38.0;

fn mark_rect(row: Rect) -> Rect {
    Rect::from_center_size(egui::pos2(row.left() + 24.0, row.center().y), vec2(28.0, 28.0))
}

/// Incorpora el contenido que haya escrito otro proceso (el guardado automático) desde
/// `written`, sin tocar el resto de lo editado aquí.
fn absorb(config: &mut Config, persisted: &mut Config, written: &mut Config, disk: &Config) {
    for new in &disk.scenes {
        let Some(old) = written.scenes.iter_mut().find(|s| s.name == new.name) else {
            continue;
        };
        if old.same_content(new) {
            continue;
        }
        old.copy_content(new);
        let key = old.key;
        for list in [&mut config.scenes, &mut persisted.scenes] {
            if let Some(scene) = list.iter_mut().find(|s| s.key == key) {
                scene.copy_content(new);
            }
        }
    }
}

/// Primer atajo `Alt+Shift+F<n>` libre, o ninguno.
fn free_hotkey(config: &Config) -> String {
    let used: Vec<_> = config
        .scenes
        .iter()
        .filter_map(|s| config::parse_hotkey(&s.hotkey).ok())
        .collect();
    (1..=12)
        .map(|n| format!("Alt+Shift+F{n}"))
        .find(|k| config::parse_hotkey(k).is_ok_and(|k| !used.contains(&k)))
        .unwrap_or_default()
}

fn summary(scene: &Scene) -> String {
    let plural = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    if !scene.windows.is_empty() {
        let tabs: usize = scene.windows.iter().map(|w| w.urls.len()).sum();
        let windows = plural(scene.windows.len(), "ventana", "ventanas");
        if tabs == 0 {
            windows
        } else {
            format!("{windows} · {}", plural(tabs, "pestaña", "pestañas"))
        }
    } else {
        let mut parts = Vec::new();
        if !scene.apps.is_empty() {
            parts.push(plural(scene.apps.len(), "app", "apps"));
        }
        if !scene.urls.is_empty() {
            parts.push(plural(scene.urls.len(), "dirección", "direcciones"));
        }
        if parts.is_empty() {
            "Vacía".into()
        } else {
            parts.join(" · ")
        }
    }
}

impl Overlay {
    fn new(ctx: &egui::Context, save: bool) -> Self {
        theme::install(ctx);
        let (jobs, job_rx) = channel();
        let (reply_tx, replies) = channel();
        let repaint = ctx.clone();
        // Las pestañas se leen en otro hilo para no congelar la interfaz.
        std::thread::spawn(move || {
            let capturer = Capturer::new();
            for job in job_rx {
                let reply = match job {
                    Job::Scan => Reply::Scanned(capturer.snapshot(false)),
                    Job::Capture => Reply::Captured(capturer.snapshot(true)),
                };
                if reply_tx.send(reply).is_err() {
                    break;
                }
                repaint.request_repaint();
            }
        });
        let (mut config, message) = match config::load() {
            Ok(c) => (c, None),
            Err(e) => (
                Config::default(),
                Some((
                    format!("config.toml no es válido ({e}). Si cambias algo aquí, se sobrescribe."),
                    true,
                )),
            ),
        };
        let mut next_key = 0;
        for s in &mut config.scenes {
            next_key += 1;
            s.key = next_key;
        }
        let state = daemon::load_state().unwrap_or_default();
        let current = state
            .scene
            .as_ref()
            .and_then(|a| config.scenes.iter().find(|s| s.name == a.name))
            .map(|s| s.key);
        let mut overlay = Overlay {
            persisted: config.clone(),
            written: config.clone(),
            config,
            rejected: None,
            next_key,
            state,
            state_read: Instant::now(),
            running: daemon::running(),
            live: None,
            scanned: Instant::now(),
            busy: false,
            jobs,
            replies,
            saving: None,
            pick: current.map_or(Pick::Desktop, Pick::Session),
            settings: None,
            search: String::new(),
            new_name: String::new(),
            message,
            confirm_delete: None,
            noticed: None,
            editing: false,
            focus: None,
            frames: 0,
            entry: 0.0,
            closing: None,
            leaving: None,
            done: false,
            view: (false, false),
            view_age: 0.0,
            side: None,
            autostart: win::autostart(),
            monitor: win::cursor_monitor(&win::monitors()),
            panel: None,
            images: mark::Images::default(),
            picking: None,
            collapsed: false,
            removed: None,
            panel_content: 600.0,
            recording: None,
            procs: processes::View::default(),
            tip: None,
            region: Vec::new(),
            context: ctx.clone(),
        };
        overlay.new_name = overlay.suggested_name();
        overlay.view = (overlay.docked(), false);
        overlay.apply_animations(ctx);
        if !overlay.docked() {
            overlay.focus = Some(search_id());
        }
        // En el dock no hay nada que guardar al abrir: se hace solo al salir de la sesión.
        if !overlay.docked() {
            if save {
                overlay.save_current();
            } else {
                overlay.scan();
            }
        }
        overlay
    }

    fn docked(&self) -> bool {
        self.config.mode == Mode::Dock && self.settings.is_none()
    }

    /// Coloca la ventana: toda la pantalla, o solo lo que ocupa el dock en su borde derecho.
    fn place(&self, ctx: &egui::Context, first: bool) {
        let monitors = win::monitors();
        let Some(m) = monitors.get(self.monitor).or_else(|| monitors.first()) else {
            return;
        };
        let (left, top, width, height) = if self.docked() {
            // Ancho fijo y todo el alto: abrir un panel no cambia el tamaño, solo el recorte.
            let (left, top, right, bottom) = m.work;
            let width = ((dock::WIDTH * ctx.pixels_per_point()).round() as i32).min(right - left);
            (right - width, top, width, bottom - top)
        } else {
            let (left, top, right, bottom) = m.rect;
            (left, top, right - left, bottom - top)
        };
        let title = wide(OVERLAY_TITLE);
        unsafe {
            let hwnd = FindWindowW(null(), title.as_ptr());
            if hwnd.is_null() {
                return;
            }
            if first {
                let attribute = |id: i32, value: u32| {
                    DwmSetWindowAttribute(hwnd, id as u32, (&raw const value).cast(), size_of::<u32>() as u32);
                };
                attribute(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND as u32);
                attribute(DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
                // Sin la animación con la que Windows presenta las ventanas.
                attribute(DWMWA_TRANSITIONS_FORCEDISABLED, 1);
            }
            // Ventana emergente pura: sin ella Windows le dibuja sombra y filo, que se ven
            // alrededor del dock. La biblioteca repone el marco al mostrarla.
            let framed = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CAPTION != 0;
            if first || framed {
                SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_POPUP | WS_VISIBLE | WS_CLIPSIBLINGS) as isize);
            }
            let mut now = std::mem::zeroed();
            GetWindowRect(hwnd, &mut now);
            let moved = (now.left, now.top, now.right - now.left, now.bottom - now.top) != (left, top, width, height);
            if first || framed || moved {
                let flags = SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_FRAMECHANGED;
                SetWindowPos(hwnd, HWND_TOPMOST, left, top, width, height, flags);
            }
        }
        if first {
            // Quien la abre no siempre tiene el foco (menú, bandeja, terminal).
            win::take_focus();
        }
    }

    /// Recorta la ventana a lo que se ve (sin zonas, entera): el resto ni se dibuja ni
    /// recoge clics.
    fn clip(&mut self, ctx: &egui::Context, areas: &[Rect]) {
        let scale = ctx.pixels_per_point();
        let px = |v: f32| (v * scale).round() as i32;
        let region: Vec<[i32; 4]> = areas
            .iter()
            .map(|r| [px(r.left()), px(r.top()), px(r.right()), px(r.bottom())])
            .collect();
        let title = wide(OVERLAY_TITLE);
        unsafe {
            let hwnd = FindWindowW(null(), title.as_ptr());
            if hwnd.is_null() {
                return;
            }
            // Un cambio de estilo puede haber quitado el recorte sin avisar.
            let present = GetWindowRgnBox(hwnd, &mut std::mem::zeroed()) != 0;
            if region == self.region && (present || region.is_empty()) {
                return;
            }
            let mut shape: HRGN = null_mut();
            for [left, top, right, bottom] in &region {
                let part = CreateRectRgn(*left, *top, *right, *bottom);
                if shape.is_null() {
                    shape = part;
                } else {
                    CombineRgn(shape, shape, part, RGN_OR);
                    DeleteObject(part);
                }
            }
            // El sistema pasa a ser dueño de la región.
            SetWindowRgn(hwnd, shape, 1);
        }
        self.region = region;
    }

    /// Pide al daemon cambiar de sesión. El dock sigue abierto; la paleta se cierra.
    fn switch(&mut self, target: Option<&str>) {
        if self.dirty() && !self.persist() {
            return;
        }
        let command = target.map_or_else(|| "leave".into(), |name| format!("open {name}"));
        if !daemon::send(&command) {
            self.message = Some(("spacedd no responde: no se ha podido cambiar de sesión.".into(), true));
        } else if self.config.mode == Mode::Dock {
            // Se señala ya; la siguiente lectura del estado lo confirma.
            self.state.scene = target.map(|name| ActiveScene {
                name: name.into(),
                monitor: None,
            });
            self.state_read = Instant::now();
        } else {
            self.close();
        }
    }

    fn start_daemon(&mut self) {
        if std::env::current_exe()
            .and_then(|e| std::process::Command::new(e).spawn())
            .is_err()
        {
            self.message = Some(("No se pudo iniciar spacedd.".into(), true));
        }
    }

    fn suggested_name(&self) -> String {
        (1..)
            .map(|n| format!("Sesión {n}"))
            .find(|n| !self.config.scenes.iter().any(|s| &s.name == n))
            .unwrap_or_default()
    }

    fn current(&self) -> Option<&Scene> {
        let name = &self.state.scene.as_ref()?.name;
        self.persisted.scenes.iter().find(|s| &s.name == name)
    }

    fn scan(&mut self) {
        if !self.busy && self.jobs.send(Job::Scan).is_ok() {
            self.busy = true;
        }
    }

    fn start_save(&mut self, target: SaveTarget) {
        if self.saving.is_some() {
            return;
        }
        if !daemon::running() {
            self.message = Some(("Inicia spacedd antes de guardar una sesión.".into(), true));
            return;
        }
        if self.jobs.send(Job::Capture).is_ok() {
            self.saving = Some(target);
            self.message = None;
        }
    }

    /// Sesión sin contenido, con atajo y color libres.
    fn blank(&self, name: String) -> Scene {
        Scene {
            name,
            hotkey: free_hotkey(&self.config),
            browser: "chrome.exe".into(),
            color: mark::next_color(&self.config.scenes),
            key: self.next_key,
            ..Scene::default()
        }
    }

    /// Guarda en la sesión actual; sin sesión, pide el nombre de una nueva.
    fn save_current(&mut self) {
        match self.current().map(|s| s.key) {
            Some(key) => self.start_save(SaveTarget::Existing(key)),
            None => self.ask_name(),
        }
    }

    /// En el dock solo se crea con su botón «Nueva».
    fn ask_name(&mut self) {
        if self.docked() {
            return;
        }
        self.settings = None;
        self.focus = Some(new_name_id());
        self.pick = Pick::Desktop;
        self.scan();
    }

    fn save_as(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            self.message = Some(("Escribe un nombre para la sesión.".into(), true));
        } else if self.config.scenes.iter().any(|s| s.name == name) {
            self.message = Some((
                format!("Ya hay una sesión llamada «{name}». Ábrela y guarda, o usa otro nombre."),
                true,
            ));
        } else {
            self.start_save(SaveTarget::New(name.into()));
        }
    }

    fn captured(&mut self, snapshot: Snapshot) {
        win::take_focus();
        let Some(target) = self.saving.take() else { return };
        self.state = daemon::load_state().unwrap_or_default();
        // Si mientras tanto se cambió de sesión, lo leído ya no es de la que se guardaba.
        match target {
            SaveTarget::Existing(key) if self.current().map(|s| s.key) != Some(key) => {
                self.message = Some(("Cambiaste de sesión mientras se guardaba: no se ha guardado.".into(), true));
            }
            target => self.store(target, snapshot),
        }
    }

    fn store(&mut self, target: SaveTarget, snapshot: Snapshot) {
        // Ante una lectura incompleta no se pisa lo que ya estaba guardado.
        if snapshot.failed {
            self.message = Some((format!("No se ha guardado. {}", snapshot.warnings.join(" ")), true));
            return;
        }
        if snapshot.windows.is_empty() {
            self.message = Some(("No hay ventanas abiertas que guardar.".into(), true));
            return;
        }
        let windows: Vec<_> = snapshot.windows.iter().map(|l| l.window.clone()).collect();
        let count = windows.len();
        let before = self.config.clone();
        let (key, new) = match target {
            SaveTarget::Existing(key) => (key, false),
            SaveTarget::New(name) => {
                self.next_key += 1;
                let scene = self.blank(name);
                self.config.scenes.push(scene);
                (self.next_key, true)
            }
        };
        let Some(scene) = self.config.scenes.iter_mut().find(|s| s.key == key) else {
            return;
        };
        scene.replace_windows(windows);
        let name = scene.name.clone();
        if !self.persist() {
            self.config = before;
            return;
        }
        // Lo visible pasa a ser la sesión, y queda marcada como completa.
        daemon::send(&format!("adopt {name}"));
        if new {
            self.panel = None;
            self.pick = Pick::Session(key);
            self.search.clear();
            self.new_name = self.suggested_name();
        }
        let notes = if snapshot.warnings.is_empty() {
            String::new()
        } else {
            format!(" {}", snapshot.warnings.join(" "))
        };
        // En el dock no se anuncia; solo se escribe si hay algo que advertir.
        if !self.docked() || !notes.is_empty() {
            self.message = Some((format!("«{name}» guardada con {count} ventana(s).{notes}"), false));
        }
        self.state_read = Instant::now() - Duration::from_millis(300);
        self.scan();
    }

    /// Escribe la configuración y avisa al daemon.
    fn persist(&mut self) -> bool {
        self.sync_disk();
        let mut clean = self.config.clone();
        for s in &mut clean.scenes {
            // Los campos vacíos son huecos a medio rellenar.
            let tidy = |urls: &mut Vec<String>| {
                urls.iter_mut().for_each(|u| *u = u.trim().into());
                urls.retain(|u| !u.is_empty());
            };
            tidy(&mut s.urls);
            s.windows.iter_mut().for_each(|w| tidy(&mut w.urls));
            s.apps.retain(|a| !a.path.trim().is_empty());
        }
        if let Err(e) = config::save(&clean) {
            self.rejected = Some(self.config.clone());
            self.message = Some((format!("Cambios sin guardar: {e}"), true));
            return false;
        }
        let renames: Vec<_> = self
            .config
            .scenes
            .iter()
            .filter_map(|new| {
                let old = self.persisted.scenes.iter().find(|s| s.key == new.key)?;
                (old.name != new.name).then(|| format!("rename {}\t{}", old.name, new.name))
            })
            .collect();
        if renames.is_empty() {
            daemon::send("reload");
        }
        for command in renames {
            daemon::send(&command);
        }
        self.persisted = self.config.clone();
        self.written = clean;
        self.rejected = None;
        if self.message.as_ref().is_some_and(|m| m.1) {
            self.message = None;
        }
        true
    }

    fn sync_disk(&mut self) {
        if let Ok(disk) = config::load() {
            absorb(&mut self.config, &mut self.persisted, &mut self.written, &disk);
        }
    }

    /// Mientras se graba un atajo, las teclas son para él.
    // shortcut: los atajos globales siguen activos, así que no se puede grabar uno que spacedd ya use ni
    // la tecla Windows; pausarlos desde aquí si llega a estorbar.
    fn record_hotkey(&mut self, ctx: &egui::Context) {
        let Some(slot) = self.recording else { return };
        let keys: Vec<_> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => Some((*key, *modifiers)),
                    _ => None,
                })
                .collect()
        });
        ctx.input_mut(|i| {
            i.events
                .retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_)));
        });
        for (key, modifiers) in keys {
            match settings::record(key, modifiers) {
                settings::Recorded::Ignore => continue,
                settings::Recorded::Cancel => {}
                settings::Recorded::Clear => {
                    if let Some(hotkey) = self.hotkey(slot) {
                        hotkey.clear();
                    }
                }
                settings::Recorded::Combo(combo) => {
                    if let Some(hotkey) = self.hotkey(slot) {
                        *hotkey = combo;
                    }
                }
            }
            self.recording = None;
            break;
        }
    }

    /// Abre o cierra los ajustes. En modo dock cambia la ventana entera, así que la vista
    /// actual se desvanece antes.
    fn show_settings(&mut self, target: Option<Settings>) {
        self.recording = None;
        if self.config.mode == Mode::Dock {
            self.leaving = Some((0.0, target));
        } else {
            self.settings = target;
        }
    }

    fn dirty(&self) -> bool {
        self.config != self.persisted && self.rejected.as_ref() != Some(&self.config)
    }

    fn close(&mut self) {
        // Cortar la lectura de pestañas dejaría el navegador en otra pestaña.
        if self.saving.is_none() && self.closing.is_none() {
            self.closing = Some(0.0);
        }
    }

    fn run_request(&mut self, request: Request) {
        match request {
            Request::Open(name) => self.switch(Some(&name)),
            Request::Leave => self.switch(None),
            Request::SaveCurrent => self.save_current(),
            Request::SaveAs(name) => self.save_as(&name),
            Request::NewEmpty(name) => {
                let name = name.map_or_else(|| self.suggested_name(), |n| n.trim().to_owned());
                if name.is_empty() || self.config.scenes.iter().any(|s| s.name == name) {
                    self.message = Some(("Escribe un nombre que no esté usado.".into(), true));
                    return;
                }
                self.next_key += 1;
                let scene = self.blank(name.clone());
                self.config.scenes.push(scene);
                self.pick = Pick::Session(self.next_key);
                self.search.clear();
                if !self.persist() {
                    return;
                }
                if self.settings.is_some() {
                    self.settings = Some(Settings::Session(self.next_key));
                    self.focus = Some(session_name_id());
                } else if self.docked() {
                    // En el dock se entra directamente, para ir abriendo lo que haga falta.
                    self.panel = None;
                    self.switch(Some(&name));
                } else {
                    self.focus = Some(session_name_id());
                }
            }
            Request::PickImage(key, purpose) => {
                let title = wide(OVERLAY_TITLE);
                let owner = unsafe { FindWindowW(null(), title.as_ptr()) };
                let chosen = mark::pick_image(owner as isize, purpose, self.context.clone());
                self.picking = Some((key, purpose, chosen));
            }
            // En el dock se borra al momento y se ofrece deshacer.
            Request::Delete(key) if self.docked() => {
                let Some(index) = self.config.scenes.iter().position(|s| s.key == key) else {
                    return;
                };
                self.removed = Some((index, self.config.scenes.remove(index)));
                self.pick = Pick::Desktop;
                self.panel = Some(Panel::Removed);
                self.persist();
            }
            Request::Undo => {
                let Some((index, scene)) = self.removed.take() else {
                    return;
                };
                if self.config.scenes.iter().any(|s| s.name == scene.name) {
                    self.message = Some((format!("Ya hay otra sesión llamada «{}».", scene.name), true));
                    return;
                }
                let key = scene.key;
                self.config.scenes.insert(index.min(self.config.scenes.len()), scene);
                if self.persist() {
                    self.panel = Some(Panel::Edit(key));
                }
            }
            Request::Delete(key) => {
                let confirmed = self
                    .confirm_delete
                    .is_some_and(|(k, at)| k == key && at.elapsed() < Duration::from_secs(4));
                if !confirmed {
                    self.confirm_delete = Some((key, Instant::now()));
                    return;
                }
                self.confirm_delete = None;
                self.config.scenes.retain(|s| s.key != key);
                self.pick = Pick::Desktop;
                self.panel = None;
                if self.settings == Some(Settings::Session(key)) {
                    self.settings = Some(Settings::Processes);
                }
                // En el dock, que desaparezca su casilla ya lo dice.
                if self.persist() && !self.docked() {
                    self.message = Some(("Sesión eliminada.".into(), false));
                }
            }
        }
    }

    /// Lo buscado, cuando no coincide con ninguna sesión y por tanto se ofrece crearla.
    fn new_search(&self) -> Option<String> {
        let wanted = self.search.trim();
        (!wanted.is_empty() && self.matches().is_empty()).then(|| wanted.to_owned())
    }

    /// Sesiones que coinciden con la búsqueda.
    fn matches(&self) -> Vec<u64> {
        let wanted = self.search.trim().to_lowercase();
        self.config
            .scenes
            .iter()
            .filter(|s| s.name.to_lowercase().contains(&wanted))
            .map(|s| s.key)
            .collect()
    }

    fn keyboard(&mut self, ctx: &egui::Context) -> Option<Request> {
        if self.recording.is_some() {
            self.record_hotkey(ctx);
            return None;
        }
        // Con un menú abierto, las teclas son para él.
        if egui::Popup::is_any_open(ctx) {
            return None;
        }
        let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if pressed(Modifiers::NONE, Key::Escape) {
            // En «Procesos», Esc suelta antes lo seleccionado.
            if self.settings == Some(Settings::Processes) && self.procs.clear_selection() {
                return None;
            }
            if self.panel.take().is_none() {
                if self.settings.is_some() {
                    self.show_settings(None);
                } else {
                    self.close();
                }
            }
            return None;
        }
        if pressed(Modifiers::CTRL, Key::S) {
            return Some(Request::SaveCurrent);
        }
        if pressed(Modifiers::CTRL, Key::N) {
            self.ask_name();
        }
        // En el dock, F2 lo atiende la casilla que tenga el foco.
        if !self.docked() && pressed(Modifiers::NONE, Key::F2) && matches!(self.pick, Pick::Session(_)) {
            self.focus = Some(session_name_id());
        }
        if self.docked() || self.settings.is_some() || !ctx.memory(|m| m.has_focus(search_id())) {
            return None;
        }
        let mut rows = vec![Pick::Desktop];
        if !self.search.trim().is_empty() {
            rows.clear();
        }
        rows.extend(self.matches().into_iter().map(Pick::Session));
        let step = i32::from(pressed(Modifiers::NONE, Key::ArrowDown)) - i32::from(pressed(Modifiers::NONE, Key::ArrowUp));
        if step != 0 && !rows.is_empty() {
            let at = rows.iter().position(|r| *r == self.pick).map_or(0, |i| i as i32 + step);
            self.pick = rows[at.rem_euclid(rows.len() as i32) as usize];
        }
        if pressed(Modifiers::NONE, Key::Enter) {
            if rows.is_empty() {
                return Some(Request::SaveAs(self.search.clone()));
            }
            return match self.pick {
                Pick::Desktop => Some(Request::Leave),
                Pick::Session(key) => self
                    .config
                    .scenes
                    .iter()
                    .find(|s| s.key == key)
                    .map(|s| Request::Open(s.name.clone())),
            };
        }
        None
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        {
            let edit = egui::TextEdit::singleline(&mut self.search)
                .id(search_id())
                .font(theme::regular(18.0))
                .frame(egui::Frame::NONE)
                .align(egui::Align2::LEFT_CENTER)
                .min_size(vec2(0.0, 36.0))
                .hint_text(egui::RichText::new("Buscar una sesión o escribir un nombre nuevo").color(theme::MUTED))
                .desired_width(ui.available_width() - 190.0);
            let response = ui.add(edit);
            if response.changed() {
                // La selección sigue a la búsqueda.
                if let Some(first) = self.matches().first() {
                    self.pick = Pick::Session(*first);
                }
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            theme::keycap(ui, "Esc");
            if ui.button("Ajustes").clicked() {
                self.show_settings(self.settings.is_none().then_some(Settings::Processes));
            }
        });
    }

    fn list(&mut self, ui: &mut egui::Ui) -> Option<Request> {
        let mut request = None;
        let current = self.state.scene.as_ref().map(|a| a.name.clone());
        let matches = self.matches();
        let searching = !self.search.trim().is_empty();
        egui::ScrollArea::vertical()
            .id_salt("sessions")
            .auto_shrink(false)
            .max_height(ui.available_height() - 40.0)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                if !searching {
                    let selected = self.pick == Pick::Desktop;
                    let row = theme::list_row(ui, "Escritorio", "Sin sesión", selected, current.is_none(), MARK);
                    mark::paint_desktop(ui.painter(), mark_rect(row.rect));
                    if row.clicked() {
                        self.pick = Pick::Desktop;
                    }
                    if row.double_clicked() {
                        request = Some(Request::Leave);
                    }
                }
                for scene in self.config.scenes.iter().filter(|s| matches.contains(&s.key)) {
                    let active = current.is_some()
                        && self.persisted.scenes.iter().find(|s| s.key == scene.key).map(|s| &s.name) == current.as_ref();
                    let selected = self.pick == Pick::Session(scene.key);
                    let row = theme::list_row(ui, &scene.name, &summary(scene), selected, active, MARK);
                    mark::paint(ui.painter(), mark_rect(row.rect), scene, &mut self.images);
                    if row.clicked() {
                        self.pick = Pick::Session(scene.key);
                    }
                    if row.double_clicked() {
                        request = Some(Request::Open(scene.name.clone()));
                    }
                }
                if searching && matches.is_empty() {
                    let title = format!("Guardar como «{}»", self.search.trim());
                    if theme::list_row(ui, &title, "Con lo que tienes abierto · Intro", true, false, 0.0).clicked() {
                        request = Some(Request::SaveAs(self.search.clone()));
                    }
                } else if self.config.scenes.is_empty() {
                    ui.add_space(8.0);
                    // Alineado con el texto de las filas.
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(12, 0))
                        .show(ui, |ui| {
                            let text = "Aún no hay sesiones. Abre lo que necesites y guárdalo.";
                            ui.label(egui::RichText::new(text).color(theme::MUTED));
                        });
                }
            });
        ui.add_space(6.0);
        if ui
            .add_sized([ui.available_width(), 30.0], egui::Button::new("Nueva sesión vacía"))
            .clicked()
        {
            request = Some(Request::NewEmpty(None));
        }
        request
    }

    fn footer(&mut self, ui: &mut egui::Ui) -> Option<Request> {
        let mut request = None;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let idle = self.saving.is_none() && self.running;
            // Sin sesión, la vista del escritorio ya tiene su propio botón de guardar.
            let naming = self.current().is_none() && self.pick == Pick::Desktop && self.settings.is_none();
            if !naming {
                theme::keycap(ui, "Ctrl S");
                let label = if self.current().is_some() {
                    "Guardar sesión"
                } else {
                    "Guardar como sesión"
                };
                // Solo se rellena si el detalle no muestra ya otra acción principal.
                let pending = self.settings.is_none()
                    && self.new_search().is_none()
                    && self
                        .current()
                        .zip(self.live.as_ref())
                        .is_some_and(|(s, l)| self.pick == Pick::Session(s.key) && !capture::up_to_date(&s.windows, &l.windows));
                let clicked = if pending {
                    theme::primary(ui, idle, label).clicked()
                } else {
                    ui.add_enabled(idle, egui::Button::new(label)).clicked()
                };
                if clicked {
                    request = Some(Request::SaveCurrent);
                }
            }
            if self.current().is_some() && ui.add_enabled(idle, egui::Button::new("Guardar como nueva")).clicked() {
                self.ask_name();
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| self.status_line(ui));
        });
        request
    }

    fn status_line(&mut self, ui: &mut egui::Ui) {
        if !self.running {
            theme::status(ui, theme::DANGER, false, "spacedd no está en ejecución");
            if ui.button("Iniciar spacedd").clicked() {
                self.start_daemon();
            }
        } else if self.saving.is_some() {
            ui.spinner();
            ui.label("Leyendo las pestañas… no toques el navegador");
        } else if let Some((text, error)) = &self.message {
            theme::status(ui, if *error { theme::DANGER } else { theme::ACCENT }, !*error, text);
        } else if let Some(current) = self.current() {
            let name = current.name.clone();
            match &self.live {
                None => theme::status(ui, theme::MUTED, false, &format!("{name}: comprobando…")),
                Some(_) if current.windows.is_empty() => {
                    theme::status(ui, theme::WARN, false, &format!("{name}: todavía sin guardar"));
                }
                Some(live) if capture::up_to_date(&current.windows, &live.windows) => {
                    theme::status(ui, theme::ACCENT, true, &format!("{name}: al día"));
                }
                Some(_) => theme::status(ui, theme::WARN, false, &format!("{name}: con cambios sin guardar")),
            }
        } else {
            theme::status(ui, theme::MUTED, false, "No estás en ninguna sesión");
        }
    }

    fn body(&mut self, ui: &mut egui::Ui, panel: Rect) -> Option<Request> {
        let mut request = self.keyboard(ui.ctx());
        let area = |rect: Rect, layout: Layout, fill: Color32, ui: &mut egui::Ui| {
            let builder = UiBuilder::new().max_rect(rect).layout(layout).ui_stack_info(theme::on(fill));
            let mut child = ui.new_child(builder);
            child.set_clip_rect(rect.expand(2.0).intersect(panel));
            child
        };
        let header = Rect::from_min_size(panel.min, vec2(panel.width(), HEADER));
        let footer = Rect::from_min_max(egui::pos2(panel.left(), panel.bottom() - FOOTER), panel.max);
        let middle = Rect::from_min_max(header.left_bottom(), footer.right_top());
        let list = Rect::from_min_max(egui::pos2(middle.right() - LIST, middle.top()), middle.max);
        let detail = Rect::from_min_max(middle.min, egui::pos2(list.left(), middle.bottom()));

        ui.painter().rect_filled(list.shrink2(vec2(1.0, 0.0)), 0.0, theme::SURFACE);
        let line = Stroke::new(1.0, theme::LINE);
        ui.painter().hline(panel.x_range(), header.bottom(), line);
        ui.painter().hline(panel.x_range(), footer.top(), line);

        let across = Layout::left_to_right(Align::Center);
        self.header(&mut area(header.shrink2(vec2(20.0, 8.0)), across, theme::BG, ui));
        let down = Layout::top_down(Align::Min);
        let from_list = self.list(&mut area(list.shrink(10.0), down, theme::SURFACE, ui));
        let from_detail = self.detail(&mut area(detail.shrink2(vec2(20.0, 12.0)), down, theme::BG, ui));
        request = request.or(from_list).or(from_detail);
        let from_footer = self.footer(&mut area(footer.shrink2(vec2(20.0, 8.0)), across, theme::BG, ui));
        request.or(from_footer)
    }

    fn tick(&mut self, ctx: &egui::Context) {
        // Los errores se quedan; las confirmaciones dejan paso al estado.
        match &self.message {
            Some((text, false)) if self.noticed.as_ref().is_none_or(|n| &n.0 != text) => {
                self.noticed = Some((text.clone(), Instant::now()));
            }
            Some((_, false)) if self.noticed.as_ref().is_some_and(|n| n.1.elapsed() >= NOTICE) => {
                self.message = None;
                self.noticed = None;
            }
            None => self.noticed = None,
            _ => {}
        }
        while let Ok(reply) = self.replies.try_recv() {
            match reply {
                Reply::Scanned(s) => {
                    self.busy = false;
                    self.scanned = Instant::now();
                    self.live = Some(s);
                }
                Reply::Captured(s) => self.captured(s),
            }
        }
        if self.state_read.elapsed() >= Duration::from_millis(500) {
            self.state = daemon::load_state().unwrap_or_default();
            let running = daemon::running();
            // Al salir de spacedd no debe quedar nada suyo en marcha.
            if self.running && !running {
                self.close();
            }
            self.running = running;
            // Lo guardado en segundo plano.
            self.sync_disk();
            self.state_read = Instant::now();
        }
        if let Some((key, purpose, chosen)) = &self.picking {
            let (key, purpose) = (*key, *purpose);
            match chosen.try_recv() {
                Ok(Some(path)) => {
                    self.picking = None;
                    if !self.images.reload(ctx, &path) {
                        self.message = Some(("No se pudo leer esa imagen.".into(), true));
                    } else if let Some(scene) = self.config.scenes.iter_mut().find(|s| s.key == key) {
                        match purpose {
                            mark::Use::Mark => scene.image = path,
                            mark::Use::Wallpaper => scene.wallpaper = path,
                        }
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                _ => self.picking = None,
            }
        }
        // El dock no muestra si hay cambios, así que no revisa las ventanas.
        if !self.docked() && self.saving.is_none() && self.scanned.elapsed() >= Duration::from_secs(2) {
            self.scan();
        }
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    /// Vista completa. Devuelve lo pedido y si se ha hecho clic fuera del panel.
    fn palette(&mut self, ui: &mut egui::Ui, t: f32) -> (Option<Request>, bool) {
        let screen = ui.max_rect();
        let size = vec2((screen.width() - 48.0).min(960.0), (screen.height() - 48.0).min(620.0));
        let panel = Rect::from_center_size(screen.center() + vec2(0.0, (1.0 - t) * 18.0), size);
        let outside = ui.interact(screen, Id::unique("backdrop"), egui::Sense::click());
        ui.interact(panel, Id::unique("panel"), egui::Sense::click());
        ui.painter()
            .rect_filled(screen, 0.0, Color32::from_black_alpha((165.0 * t) as u8));
        ui.set_opacity(t);
        let radius = CornerRadius::same(12);
        let shadow = egui::Shadow {
            offset: [0, 14],
            blur: 40,
            spread: 0,
            color: Color32::from_black_alpha(130),
        };
        ui.painter().add(shadow.as_shape(panel, radius));
        ui.painter()
            .rect(panel, radius, theme::BG, Stroke::new(1.0, theme::LINE), StrokeKind::Outside);
        ui.multiply_opacity(ease(self.progress(self.view_age, FADE_IN)));
        (self.body(ui, panel), outside.clicked())
    }

    /// Duración de las transiciones propias de egui según el ajuste.
    fn apply_animations(&self, ctx: &egui::Context) {
        let swap = if self.config.animations { SWAP } else { 0.0 };
        ctx.all_styles_mut(|style| style.animation_time = swap);
    }

    /// Fracción recorrida de una transición que lleva `age` segundos.
    fn progress(&self, age: f32, duration: f32) -> f32 {
        if self.config.animations {
            (age / duration).min(1.0)
        } else {
            1.0
        }
    }

    /// Hace avanzar las transiciones un fotograma.
    fn advance(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.done {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            // Plegado, el atajo lo despliega en vez de cerrarlo.
            if self.collapsed && self.docked() {
                self.collapsed = false;
            } else {
                self.close();
            }
        }
        // Con tope por fotograma: uno lento no se salta parte de la animación.
        let step = ctx.input(|i| i.stable_dt).min(1.0 / 50.0);
        self.entry += step;
        self.view_age += step;
        // El indicador de guardado gira.
        if self.saving.is_some() {
            ctx.request_repaint();
        }
        if let Some(age) = &mut self.closing {
            *age += step;
        }
        if let Some((age, target)) = self.leaving {
            if self.progress(age + step, FADE_OUT) >= 1.0 {
                self.leaving = None;
                self.settings = target;
            } else {
                self.leaving = Some((age + step, target));
            }
        }
    }

    /// Opacidad del fotograma; cierra el proceso cuando termina la salida.
    fn fade(&mut self, ctx: &egui::Context) -> f32 {
        let out = |age| 1.0 - ease_in_out(self.progress(age, FADE_OUT));
        let t = match (self.closing, self.leaving) {
            (Some(age), _) => {
                let t = out(age);
                if t <= 0.0 && !self.done {
                    if self.dirty() {
                        self.persist();
                    }
                    self.done = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                t
            }
            (None, Some((age, _))) => out(age),
            (None, None) => ease_in_out(self.progress(self.entry, FADE_IN)),
        };
        let entering = self.progress(self.entry.min(self.view_age), FADE_IN) < 1.0;
        if entering || self.closing.is_some() || self.leaving.is_some() {
            ctx.request_repaint();
        }
        t
    }
}

/// Arranca y frena con suavidad.
fn ease_in_out(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn ease(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

impl eframe::App for Overlay {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // La ventana se coloca cuando ya existe; hasta entonces es transparente.
        // Los primeros fotogramas son los lentos: se preparan antes de empezar a mostrarse.
        let first = self.frames < 4;
        if first {
            self.frames += 1;
            ctx.request_repaint();
        }
        self.tick(&ctx);
        self.advance(&ctx);
        if first {
            self.entry = 0.0;
        }
        let view = (self.docked(), self.settings.is_some());
        if view != self.view {
            // Entre dock y panel completo cambia la ventana: se repite la entrada entera.
            if view.0 != self.view.0 {
                self.entry = 0.0;
            }
            self.view = view;
            self.view_age = 0.0;
        }
        // Mientras se prepara, de la ventana solo existe un punto: no hay nada que ver.
        if first {
            self.clip(&ctx, &[Rect::from_min_size(egui::Pos2::ZERO, vec2(1.0, 1.0))]);
        }
        self.place(&ctx, first);
        let t = self.fade(&ctx);
        self.editing = false;
        let (request, outside) = if self.docked() {
            let (request, areas) = self.dock(ui, t);
            if !first {
                self.clip(&ctx, &areas);
            }
            (request, false)
        } else {
            if !first {
                self.clip(&ctx, &[]);
            }
            if self.settings.is_some() {
                self.settings_panel(ui, t)
            } else {
                self.palette(ui, t)
            }
        };
        if let Some(request) = request {
            self.run_request(request);
        }
        // Mientras se arrastra (el selector de color) tampoco se guarda.
        self.editing |= ctx.input(|i| i.pointer.any_down());
        if let Some(id) = self.focus.take() {
            ctx.memory_mut(|m| m.request_focus(id));
            ctx.request_repaint();
        } else if !self.editing && self.saving.is_none() && self.dirty() {
            self.persist();
        }
        if outside {
            self.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transitions_start_and_end_where_they_should() {
        for curve in [ease, ease_in_out] {
            assert_eq!((curve(0.0), curve(1.0), curve(2.0)), (0.0, 1.0, 1.0));
        }
        // La salida arranca despacio; la entrada, deprisa.
        assert!(ease_in_out(0.1) < 0.1 && ease(0.1) > 0.1);
    }

    #[test]
    fn takes_saved_content_without_losing_edits() {
        let mut written = Config::default();
        written.scenes[0].key = 1;
        let mut persisted = written.clone();
        // Una fila aún vacía no llega al archivo, y no debe desaparecer al releerlo.
        persisted.scenes[0].urls.push(String::new());
        let mut config = persisted.clone();
        config.scenes[0].color = "#112233".into();
        let mut disk = written.clone();
        disk.scenes[0].key = 0;
        absorb(&mut config, &mut persisted, &mut written, &disk);
        assert_eq!(config.scenes[0].urls.len(), 2);

        disk.scenes[0].replace_windows(vec![config::SavedWindow {
            exe: "a.exe".into(),
            ..Default::default()
        }]);
        absorb(&mut config, &mut persisted, &mut written, &disk);
        for scene in [&config.scenes[0], &persisted.scenes[0], &written.scenes[0]] {
            assert!(scene.same_content(&disk.scenes[0]));
        }
        assert_eq!(config.scenes[0].color, "#112233");
    }
}
