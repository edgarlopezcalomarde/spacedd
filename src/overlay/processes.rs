//! Página «Procesos» de los ajustes: lo que está abierto, por sesión, con lo que gasta, y
//! las acciones sobre ello (moverlo, cerrarlo o finalizarlo).

use super::widgets::{self, BRIGHT, CARD, DANGER, LINE, MUTED, Pill, QUIET, RAISED, SOFT, SURFACE};
use super::{Overlay, mark, settings};
use crate::daemon;
use crate::freeze;
use crate::model::Space;
use crate::procs::{self, Info, Program, Sampler, Window};
use crate::theme;
use crate::win;
use eframe::egui::{
    self, Align, Color32, CornerRadius, Id, Layout, Rect, RichText, Sense, Stroke, StrokeKind, UiBuilder, pos2, vec2,
};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(2);
const CONFIRM: Duration = Duration::from_secs(4);
/// Antes de este tiempo no se acepta la confirmación: un doble clic no debe bastar.
const ARMING: Duration = Duration::from_millis(600);
const ROW: f32 = 44.0;
/// Anchos de las columnas de estado, memoria, procesador y menú.
const STATE: f32 = 104.0;
const MEMORY: f32 = 76.0;
const CPU: f32 = 52.0;
const MENU: f32 = 28.0;
const GAP: f32 = 12.0;
/// Por debajo de este ancho no cabe la columna del procesador.
const NARROW: f32 = 620.0;

/// Ventanas que se arrastran hasta una sesión de la barra lateral.
pub(super) struct Moving {
    pub windows: Vec<isize>,
    pub label: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Group {
    Session,
    Program,
    Flat,
}

#[derive(Clone, Copy, PartialEq)]
enum Sort {
    Name,
    Memory,
    Cpu,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
enum Key {
    /// Un programa (por su proceso principal) en un espacio; sin ventanas, en ninguno.
    Program(u32, Option<Space>),
    Window(isize),
    Process(u32),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    Visible,
    Hidden,
    Frozen,
    Background,
}

/// Lo que se ve en una fila y lo que se puede hacer con ella.
#[derive(Clone)]
struct Row {
    key: Key,
    root: u32,
    name: String,
    detail: String,
    icon: String,
    state: State,
    memory: u64,
    cpu: Option<f32>,
    /// (ventana, título)
    windows: Vec<(isize, String, bool)>,
    /// Procesos que se pueden finalizar: (número, arranque).
    killable: Vec<(u32, i64)>,
    /// El programa tiene además ventanas en otro espacio.
    shared: bool,
}

/// Bloque de filas con su cabecera.
struct Section {
    id: String,
    title: String,
    /// Color de la sesión; sin color, un punto hueco.
    color: Option<Color32>,
    rows: Vec<Row>,
}

enum Act {
    Move(Vec<isize>, Option<String>),
    Close(Vec<isize>),
    /// Selecciona una fila y pide confirmar que se finalice.
    AskKill(Key),
    Kill(Vec<(u32, i64)>),
}

pub(super) struct View {
    sampler: Option<(Sender<()>, Receiver<Vec<Info>>)>,
    waiting: bool,
    asked: Option<Instant>,
    pub(super) sample: Vec<Info>,
    search: String,
    group: Group,
    sort: Sort,
    with_windows: bool,
    background: bool,
    only_frozen: bool,
    system: bool,
    selected: HashSet<Key>,
    expanded: HashSet<u32>,
    folded: HashSet<String>,
    confirm: Option<Instant>,
    /// Gasto con el que se ordena: no cambia mientras el puntero está en la lista, para que
    /// las filas no se muevan al ir a pulsarlas.
    ranks: HashMap<u32, (u64, f32)>,
    hovered: bool,
}

impl Default for View {
    fn default() -> Self {
        Self {
            sampler: None,
            waiting: false,
            asked: None,
            sample: Vec::new(),
            search: String::new(),
            group: Group::Session,
            sort: Sort::Memory,
            with_windows: true,
            background: true,
            only_frozen: false,
            system: false,
            selected: HashSet::new(),
            expanded: HashSet::new(),
            folded: HashSet::new(),
            confirm: None,
            ranks: HashMap::new(),
            hovered: false,
        }
    }
}

impl View {
    /// Suelta lo seleccionado. `false` si no había nada.
    pub(super) fn clear_selection(&mut self) -> bool {
        self.confirm = None;
        let any = !self.selected.is_empty();
        self.selected.clear();
        any
    }

    /// Pide una medida cada pocos segundos, en otro hilo, mientras se mira la página.
    fn poll(&mut self, ctx: &egui::Context) {
        let (jobs, replies) = self.sampler.get_or_insert_with(|| {
            let (jobs, job_rx) = channel();
            let (reply, replies) = channel();
            let repaint = ctx.clone();
            std::thread::spawn(move || {
                let mut sampler = Sampler::default();
                for () in job_rx {
                    if reply.send(sampler.sample()).is_err() {
                        break;
                    }
                    repaint.request_repaint();
                }
            });
            (jobs, replies)
        });
        if let Ok(sample) = replies.try_recv() {
            self.sample = sample;
            self.waiting = false;
            if !self.hovered {
                self.ranks.clear();
            }
        }
        // La primera vez, otra medida enseguida: sin dos no se sabe el uso de procesador.
        let wait = if self.sample.iter().all(|p| p.cpu.is_none()) {
            Duration::from_millis(500)
        } else {
            EVERY
        };
        if !self.waiting && self.asked.is_none_or(|at| at.elapsed() >= wait) && jobs.send(()).is_ok() {
            self.waiting = true;
            self.asked = Some(Instant::now());
        }
        ctx.request_repaint_after(wait);
    }
}

/// «1,3 GB» o «612 MB».
fn size(bytes: u64) -> String {
    let megas = bytes as f64 / (1024.0 * 1024.0);
    if megas >= 1024.0 {
        format!("{:.1} GB", megas / 1024.0).replace('.', ",")
    } else {
        format!("{megas:.0} MB")
    }
}

fn percent(cpu: Option<f32>) -> String {
    match cpu {
        None => "—".into(),
        Some(c) if c < 0.05 => "0 %".into(),
        Some(c) => format!("{c:.1} %").replace('.', ","),
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Icono del programa, o su inicial si no tiene.
pub(super) fn program_icon(ui: &egui::Ui, at: Rect, path: &str, name: &str, images: &mut mark::Images) {
    if let Some(texture) = images.icon(ui.ctx(), path) {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(texture, at, uv, Color32::WHITE);
        return;
    }
    ui.painter().rect_filled(at, CornerRadius::same(6), RAISED);
    let initial: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
    ui.painter().text(
        at.center(),
        egui::Align2::CENTER_CENTER,
        initial,
        theme::semibold(at.height() * 0.55),
        SOFT,
    );
}

/// Qué se muestra, según los filtros y la búsqueda.
struct Filter {
    search: String,
    with_windows: bool,
    background: bool,
    only_frozen: bool,
    system: bool,
}

impl Filter {
    fn shows(&self, program: &Program, sample: &[Info], frozen: bool) -> bool {
        let members = || program.processes.iter().map(|&i| &sample[i]);
        let kind = if !program.windows.is_empty() {
            self.with_windows
        } else if members().all(|p| p.system) {
            self.system
        } else {
            self.background
        };
        // Lo congelado se enseña aunque su clase esté apagada: es lo que se está buscando.
        if self.only_frozen {
            if !frozen {
                return false;
            }
        } else if !kind {
            return false;
        }
        let wanted = self.search.trim().to_lowercase();
        wanted.is_empty()
            || members()
                .any(|p| p.name.to_lowercase().contains(&wanted) || p.exe.contains(&wanted) || p.pid.to_string() == wanted)
            || program.windows.iter().any(|w| w.title.to_lowercase().contains(&wanted))
    }
}

/// Las filas de un programa: una por cada espacio donde tiene ventanas, o una sola.
fn program_rows(program: &Program, sample: &[Info], frozen: &HashSet<(u32, i64)>) -> Vec<(Option<Space>, Row)> {
    let root = program.processes.iter().map(|&i| &sample[i]).find(|p| p.pid == program.root);
    let Some(root) = root else { return Vec::new() };
    let members = || program.processes.iter().map(|&i| &sample[i]);
    let memory = members().map(|p| p.memory).sum();
    let cpu = members().map(|p| p.cpu).sum::<Option<f32>>();
    let icy = members().any(|p| frozen.contains(&(p.pid, p.created)));
    let killable: Vec<(u32, i64)> = members().filter(|p| !p.system).map(|p| (p.pid, p.created)).collect();
    let mut spaces: Vec<Option<Space>> = Vec::new();
    for w in &program.windows {
        if !spaces.contains(&Some(w.space.clone())) {
            spaces.push(Some(w.space.clone()));
        }
    }
    let shared = spaces.len() > 1;
    if spaces.is_empty() {
        spaces.push(None);
    }
    spaces
        .into_iter()
        .map(|space| {
            let own: Vec<&Window> = program.windows.iter().filter(|w| Some(&w.space) == space.as_ref()).collect();
            let mut detail = Vec::new();
            if let Some(first) = own.first() {
                detail.push(first.title.clone());
            }
            if own.len() > 1 {
                detail.push(plural(own.len(), "ventana", "ventanas"));
            }
            if program.processes.len() > 1 {
                detail.push(plural(program.processes.len(), "proceso", "procesos"));
            }
            if own.is_empty() && program.processes.len() == 1 {
                detail.push(root.exe.clone());
            }
            let state = if icy {
                State::Frozen
            } else if own.is_empty() {
                State::Background
            } else if own.iter().any(|w| w.visible) {
                State::Visible
            } else {
                State::Hidden
            };
            let row = Row {
                key: Key::Program(program.root, space.clone()),
                root: program.root,
                name: root.name.clone(),
                detail: detail.join(" · "),
                icon: root.icon.clone(),
                state,
                memory,
                cpu,
                windows: own.iter().map(|w| (w.hwnd, w.title.clone(), w.visible)).collect(),
                killable: killable.clone(),
                shared,
            };
            (space, row)
        })
        .collect()
}

/// Cada proceso de un programa como una fila.
fn process_rows(program: &Program, sample: &[Info], frozen: &HashSet<(u32, i64)>) -> Vec<Row> {
    program
        .processes
        .iter()
        .map(|&i| {
            let p = &sample[i];
            let windows: Vec<(isize, String, bool)> = program
                .windows
                .iter()
                .filter(|w| w.pid == p.pid)
                .map(|w| (w.hwnd, w.title.clone(), w.visible))
                .collect();
            let state = if frozen.contains(&(p.pid, p.created)) {
                State::Frozen
            } else if windows.is_empty() {
                State::Background
            } else if windows.iter().any(|w| w.2) {
                State::Visible
            } else {
                State::Hidden
            };
            let mut detail = format!("{} · {}", p.exe, p.pid);
            if let Some(first) = windows.first() {
                detail = format!("{detail} · {}", first.1);
            }
            Row {
                key: Key::Process(p.pid),
                root: p.pid,
                name: p.name.clone(),
                detail,
                icon: p.icon.clone(),
                state,
                memory: p.memory,
                cpu: p.cpu,
                windows,
                killable: if p.system { Vec::new() } else { vec![(p.pid, p.created)] },
                shared: false,
            }
        })
        .collect()
}

/// Memoria y número de programas, sin contar dos veces el que sale en varias filas.
fn totals<'a>(rows: impl Iterator<Item = &'a Row>) -> (usize, u64, usize) {
    let mut seen = HashMap::new();
    for row in rows {
        seen.insert(row.root, (row.memory, row.state == State::Frozen));
    }
    let memory = seen.values().map(|v| v.0).sum();
    let frozen = seen.values().filter(|v| v.1).count();
    (seen.len(), memory, frozen)
}

/// Qué abarca la selección: ventanas, procesos que finalizar y memoria.
struct Chosen {
    count: usize,
    windows: Vec<isize>,
    killable: Vec<(u32, i64)>,
    memory: u64,
    shared: bool,
}

fn chosen(rows: &[Row], selected: &HashSet<Key>) -> Chosen {
    let mut out = Chosen {
        count: 0,
        windows: Vec::new(),
        killable: Vec::new(),
        memory: 0,
        shared: false,
    };
    let mut counted = HashSet::new();
    for row in rows {
        let whole = selected.contains(&row.key);
        let some: Vec<isize> = row
            .windows
            .iter()
            .filter(|w| whole || selected.contains(&Key::Window(w.0)))
            .map(|w| w.0)
            .collect();
        if whole {
            out.count += 1;
            out.shared |= row.shared;
            if counted.insert(row.root) {
                out.memory += row.memory;
            }
            for process in &row.killable {
                if !out.killable.contains(process) {
                    out.killable.push(*process);
                }
            }
        } else {
            out.count += some.len();
        }
        for hwnd in some {
            if !out.windows.contains(&hwnd) {
                out.windows.push(hwnd);
            }
        }
    }
    out
}

impl Overlay {
    /// Pasa ventanas a una sesión, o al escritorio.
    pub(super) fn move_windows(&mut self, windows: &[isize], session: Option<&str>) {
        let sent = windows.iter().all(|hwnd| {
            daemon::send(&match session {
                Some(name) => format!("assign {hwnd} {name}"),
                None => format!("assign {hwnd}"),
            })
        });
        self.after_action(sent, "mover");
    }

    fn after_action(&mut self, sent: bool, what: &str) {
        if !sent {
            self.message = Some((format!("spacedd no responde: no se ha podido {what}."), true));
        }
        self.procs.clear_selection();
        // Releer pronto para reflejar el cambio.
        self.state_read = Instant::now() - Duration::from_millis(300);
    }

    fn run_act(&mut self, act: Act) {
        match act {
            Act::Move(windows, session) => self.move_windows(&windows, session.as_deref()),
            Act::Close(windows) => {
                let sent = windows.iter().all(|hwnd| daemon::send(&format!("close {hwnd}")));
                self.after_action(sent, "cerrar");
            }
            Act::AskKill(key) => {
                self.procs.selected = HashSet::from([key]);
                self.procs.confirm = Some(Instant::now());
            }
            Act::Kill(processes) => {
                let failed = processes
                    .iter()
                    .filter(|&&(pid, created)| !freeze::terminate(pid, created))
                    .count();
                if failed > 0 {
                    let what = plural(
                        failed,
                        "proceso no se ha podido finalizar",
                        "procesos no se han podido finalizar",
                    );
                    let text = format!("{what}: puede que haga falta ser administrador.");
                    self.message = Some((text, true));
                }
                self.procs.clear_selection();
                self.procs.asked = None;
            }
        }
    }

    fn live_windows_by_space(&self) -> Vec<Window> {
        self.state
            .windows
            .iter()
            .filter(|w| win::exists(w.hwnd, w.pid))
            .filter_map(|w| {
                let title = win::title(w.hwnd);
                (!title.is_empty()).then(|| Window {
                    hwnd: w.hwnd,
                    // Las apps de la Store muestran su ventana desde otro proceso.
                    pid: win::hosted_pid(w.hwnd).unwrap_or(w.pid),
                    space: w.space.clone(),
                    visible: win::on_screen(w.hwnd),
                    title,
                })
            })
            .collect()
    }

    fn sections(&self) -> Vec<Section> {
        let view = &self.procs;
        let filter = Filter {
            search: view.search.clone(),
            with_windows: view.with_windows,
            background: view.background,
            only_frozen: view.only_frozen,
            system: view.system,
        };
        let frozen: HashSet<(u32, i64)> = self.state.frozen.iter().copied().collect();
        let programs: Vec<Program> = procs::programs(&view.sample, &self.live_windows_by_space())
            .into_iter()
            .filter(|p| {
                let icy = p
                    .processes
                    .iter()
                    .any(|&i| frozen.contains(&(view.sample[i].pid, view.sample[i].created)));
                filter.shows(p, &view.sample, icy)
            })
            .collect();
        let spent = |row: &Row| *view.ranks.get(&row.root).unwrap_or(&(row.memory, row.cpu.unwrap_or(0.0)));
        let sort = |rows: &mut Vec<Row>| {
            rows.sort_by(|a, b| {
                let by_name = || a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.root.cmp(&b.root));
                match view.sort {
                    Sort::Name => by_name(),
                    Sort::Memory => spent(b).0.cmp(&spent(a).0).then_with(by_name),
                    Sort::Cpu => spent(b).1.total_cmp(&spent(a).1).then_with(by_name),
                }
            });
        };
        let section = |id: &str, title: &str, color, mut rows: Vec<Row>| {
            sort(&mut rows);
            Section {
                id: id.into(),
                title: title.into(),
                color,
                rows,
            }
        };
        let mut out = Vec::new();
        match view.group {
            Group::Program => {
                for program in &programs {
                    let rows = process_rows(program, &view.sample, &frozen);
                    let name = rows
                        .iter()
                        .find(|r| r.key == Key::Process(program.root))
                        .map(|r| r.name.clone())
                        .unwrap_or_default();
                    out.push(section(&format!("program-{}", program.root), &name, None, rows));
                }
                // Los programas que más gastan, primero.
                out.sort_by_key(|s| {
                    let memory: u64 = s.rows.iter().map(|r| spent(r).0).sum();
                    (std::cmp::Reverse(memory), s.title.to_lowercase())
                });
            }
            Group::Flat => {
                let rows = programs
                    .iter()
                    .flat_map(|p| program_rows(p, &view.sample, &frozen))
                    .map(|r| r.1)
                    .collect();
                out.push(section("all", "", None, rows));
            }
            Group::Session => {
                let mut rows: Vec<(Option<Space>, Row)> =
                    programs.iter().flat_map(|p| program_rows(p, &view.sample, &frozen)).collect();
                let mut take = |wanted: &dyn Fn(&Option<Space>, &Row) -> bool| {
                    let (found, rest): (Vec<_>, Vec<_>) = rows.drain(..).partition(|(s, r)| wanted(s, r));
                    rows = rest;
                    found.into_iter().map(|r| r.1).collect::<Vec<_>>()
                };
                for scene in &self.persisted.scenes {
                    let space = Some(Space::Scene(scene.name.clone()));
                    let found = take(&|s, _| *s == space);
                    out.push(section(&scene.name, &scene.name, Some(mark::accent(scene).0), found));
                }
                let found = take(&|s, _| *s == Some(Space::Desktop));
                out.push(section("desktop", "Sin sesión", None, found));
                let system: HashSet<u32> = view.sample.iter().filter(|p| p.system).map(|p| p.pid).collect();
                let found = take(&|s, r| s.is_none() && !system.contains(&r.root));
                out.push(section("background", "En segundo plano", None, found));
                let found = take(&|s, _| s.is_none());
                out.push(section("system", "Windows", None, found));
            }
        }
        out.retain(|s| !s.rows.is_empty());
        out
    }

    pub(super) fn processes_page(&mut self, ui: &mut egui::Ui) {
        self.procs.poll(ui.ctx());
        let sections = self.sections();
        let rows: Vec<Row> = sections.iter().flat_map(|s| s.rows.iter().cloned()).collect();
        // Lo que ya no se ve deja de estar seleccionado.
        let present: HashSet<Key> = rows
            .iter()
            .flat_map(|r| std::iter::once(r.key.clone()).chain(r.windows.iter().map(|w| Key::Window(w.0))))
            .collect();
        self.procs.selected.retain(|k| present.contains(k));
        for row in &rows {
            let spent = (row.memory, row.cpu.unwrap_or(0.0));
            self.procs.ranks.entry(row.root).or_insert(spent);
        }

        let (count, memory, frozen) = totals(rows.iter());
        // Por programa, cada fila es un proceso.
        let (one, many) = match self.procs.group {
            Group::Program => ("proceso", "procesos"),
            _ => ("programa", "programas"),
        };
        let mut summary = format!("{} · {}", plural(count, one, many), size(memory));
        if frozen > 0 {
            summary = format!("{summary} · {}", plural(frozen, "congelado", "congelados"));
        }
        settings::page_title(ui, "Procesos", &summary);
        self.toolbar(ui);
        let mut act = None;
        let wide = ui.available_width() >= NARROW;
        self.columns(ui, wide, &rows);

        let picked = chosen(&rows, &self.procs.selected);
        let bar = match (picked.count, wide) {
            (0, _) => 0.0,
            (_, true) => 64.0,
            (_, false) => 94.0,
        };
        let room = ui.available_height() - bar;
        let list = egui::ScrollArea::vertical()
            .id_salt("processes")
            .auto_shrink(false)
            .max_height(room.max(ROW))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if self.procs.sample.is_empty() {
                    ui.add_space(12.0);
                    ui.label(RichText::new("Midiendo los procesos…").color(MUTED));
                } else if sections.is_empty() {
                    ui.add_space(12.0);
                    ui.label(RichText::new("Nada coincide con la búsqueda y los filtros.").color(MUTED));
                }
                for section in &sections {
                    let open = !self.procs.folded.contains(&section.id);
                    if !section.title.is_empty() {
                        self.section_header(ui, section, open);
                    }
                    if !open {
                        continue;
                    }
                    for row in &section.rows {
                        let expanded = self.procs.expanded.contains(&row.root);
                        act = self.row(ui, row, wide, &picked).or(act.take());
                        if expanded && row.windows.len() > 1 && matches!(row.key, Key::Program(..)) {
                            for window in &row.windows {
                                act = self.window_row(ui, row, window, wide, &picked).or(act.take());
                            }
                        }
                    }
                }
            });
        self.procs.hovered = ui.rect_contains_pointer(list.inner_rect);
        if picked.count > 0 {
            act = self.selection_bar(ui, &picked).or(act);
        }
        if let Some(act) = act {
            self.run_act(act);
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            // Lo que ocupan «Agrupar» y sus tres opciones.
            let width = (ui.available_width() - 262.0).max(120.0);
            let frame = egui::Frame::new()
                .fill(SURFACE)
                .stroke(Stroke::new(1.0, LINE))
                .corner_radius(CornerRadius::same(17))
                .inner_margin(egui::Margin::symmetric(14, 4));
            let shown = frame.show(ui, |ui| {
                let edit = egui::TextEdit::singleline(&mut self.procs.search)
                    .id(Id::unique("process-search"))
                    .frame(egui::Frame::NONE)
                    .align(egui::Align2::LEFT_CENTER)
                    .min_size(vec2(0.0, 24.0))
                    .hint_text(RichText::new("Buscar por programa o ventana").color(MUTED))
                    .desired_width(width - 30.0);
                ui.add(edit)
            });
            shown
                .inner
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Buscar procesos"));
            if shown.inner.has_focus() {
                ui.painter().rect_stroke(
                    shown.response.rect,
                    CornerRadius::same(17),
                    Stroke::new(1.5, BRIGHT),
                    StrokeKind::Inside,
                );
            }
            ui.label(RichText::new("Agrupar").size(12.0).color(MUTED));
            let groups = [(Group::Session, "Sesión"), (Group::Program, "Programa"), (Group::Flat, "No")];
            if widgets::segmented(ui, &mut self.procs.group, &groups, "Agrupar") {
                self.procs.clear_selection();
            }
        });
        ui.horizontal(|ui| {
            let view = &mut self.procs;
            widgets::chip(ui, &mut view.with_windows, "Con ventana");
            widgets::chip(ui, &mut view.background, "En segundo plano");
            widgets::chip(ui, &mut view.only_frozen, "Solo congelados");
            widgets::chip(ui, &mut view.system, "De Windows");
        });
    }

    /// Cabecera de la tabla: selecciona todo y cambia el orden.
    fn columns(&mut self, ui: &mut egui::Ui, wide: bool, rows: &[Row]) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        let all = !rows.is_empty() && rows.iter().all(|r| self.procs.selected.contains(&r.key));
        let at = Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(22.0, 22.0));
        if widgets::check(ui, at, Id::unique("process-all"), all, "Seleccionar todo").clicked() {
            self.procs.confirm = None;
            self.procs.selected = if all {
                HashSet::new()
            } else {
                rows.iter().map(|r| r.key.clone()).collect()
            };
        }
        let cells = Cells::new(rect, wide);
        let mut columns = vec![
            (Sort::Name, "Proceso", rect.left() + 40.0, egui::Align2::LEFT_CENTER),
            (Sort::Memory, "Memoria", cells.memory, egui::Align2::RIGHT_CENTER),
        ];
        if wide {
            columns.push((Sort::Cpu, "CPU", cells.cpu, egui::Align2::RIGHT_CENTER));
        }
        for (sort, label, x, align) in columns {
            let on = self.procs.sort == sort;
            let text = if on { format!("{label} ↓") } else { label.into() };
            let color = if on { BRIGHT } else { MUTED };
            let galley = ui.painter().layout_no_wrap(text, theme::regular(11.5), color);
            let area = align.anchor_size(pos2(x, rect.center().y), galley.size());
            let response = ui.interact(area.expand(4.0), Id::unique(("process-sort", label)), Sense::click());
            let name = format!("Ordenar por {label}");
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &name));
            ui.painter().galley(area.min, galley, color);
            widgets::focus_ring(ui, &response, area.expand(4.0), 6.0);
            if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.procs.sort = sort;
                self.procs.ranks.clear();
            }
        }
        ui.painter().text(
            pos2(cells.state, rect.center().y),
            egui::Align2::LEFT_CENTER,
            "Estado",
            theme::regular(11.5),
            MUTED,
        );
        ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, LINE));
    }

    fn section_header(&mut self, ui: &mut egui::Ui, section: &Section, open: bool) {
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
        let (count, memory, _) = totals(section.rows.iter());
        let summary = if self.procs.group == Group::Program {
            let processes = plural(section.rows.len(), "proceso", "procesos");
            let memory: u64 = section.rows.iter().map(|r| r.memory).sum();
            format!("{processes} · {}", size(memory))
        } else {
            format!("{} · {}", plural(count, "programa", "programas"), size(memory))
        };
        let name = format!("{}, {summary}", section.title);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, &name));
        let y = rect.center().y + 2.0;
        widgets::chevron(ui.painter(), pos2(rect.left() + 18.0, y), open);
        let mut x = rect.left() + 34.0;
        if self.procs.group == Group::Session {
            match section.color {
                Some(color) => ui.painter().circle_filled(pos2(x + 4.0, y), 4.0, color),
                None => ui.painter().circle_stroke(pos2(x + 4.0, y), 3.5, Stroke::new(1.5, MUTED)),
            };
            x += 16.0;
        }
        let title = ui.painter().text(
            pos2(x, y),
            egui::Align2::LEFT_CENTER,
            &section.title,
            theme::semibold(13.0),
            BRIGHT,
        );
        ui.painter().text(
            pos2(title.right() + 8.0, y),
            egui::Align2::LEFT_CENTER,
            summary,
            theme::regular(12.0),
            MUTED,
        );
        widgets::focus_ring(ui, &response, rect.shrink(3.0), 6.0);
        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            if open {
                self.procs.folded.insert(section.id.clone());
            } else {
                self.procs.folded.remove(&section.id);
            }
        }
    }

    fn toggle(&mut self, key: &Key) {
        self.procs.confirm = None;
        if !self.procs.selected.remove(key) {
            self.procs.selected.insert(key.clone());
        }
    }

    /// Fondo, selección, arrastre y menú comunes a las filas de programas y ventanas.
    #[allow(clippy::too_many_arguments)]
    fn base_row(
        &mut self,
        ui: &mut egui::Ui,
        height: f32,
        key: &Key,
        label: &str,
        windows: &[isize],
        can_kill: bool,
        picked: &Chosen,
    ) -> (Rect, Option<Act>) {
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
        let selected = self.procs.selected.contains(key);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
        let fill = if selected {
            RAISED
        } else if response.hovered() {
            CARD
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, CornerRadius::same(10), fill);
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect.shrink(1.0),
                CornerRadius::same(10),
                Stroke::new(1.5, BRIGHT),
                StrokeKind::Inside,
            );
            response.scroll_to_me(None);
        }
        if !windows.is_empty() && response.drag_started() {
            // Arrastrar una fila seleccionada lleva toda la selección.
            let (windows, label) = if selected && picked.count > 1 {
                (picked.windows.clone(), format!("{} elementos", picked.count))
            } else {
                (windows.to_vec(), label.to_owned())
            };
            response.dnd_set_drag_payload(Moving { windows, label });
        }
        if response.clicked() {
            self.toggle(key);
        }
        let at = Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(22.0, 22.0));
        let id = Id::unique(("process-check", key));
        if widgets::check(ui, at, id, selected, &format!("Seleccionar {label}")).clicked() {
            self.toggle(key);
        }
        let mut act = None;
        let sessions: Vec<String> = self.persisted.scenes.iter().map(|s| s.name.clone()).collect();
        let mut menu = |ui: &mut egui::Ui| {
            ui.add_enabled_ui(!windows.is_empty(), |ui| {
                ui.menu_button("Mover a", |ui| {
                    if ui.button("Sin sesión").clicked() {
                        act = Some(Act::Move(windows.to_vec(), None));
                    }
                    for name in &sessions {
                        if ui.button(name).clicked() {
                            act = Some(Act::Move(windows.to_vec(), Some(name.clone())));
                        }
                    }
                });
                if ui.button("Cerrar ventanas").clicked() {
                    act = Some(Act::Close(windows.to_vec()));
                }
            });
            if !matches!(key, Key::Window(_)) {
                let finish = egui::Button::new(RichText::new("Finalizar…").color(DANGER));
                if ui.add_enabled(can_kill, finish).clicked() {
                    act = Some(Act::AskKill(key.clone()));
                }
            }
        };
        egui::Popup::context_menu(&response).show(&mut menu);
        let at = Rect::from_center_size(pos2(rect.right() - 10.0 - MENU / 2.0, rect.center().y), vec2(MENU, MENU));
        let dots = ui.interact(at, Id::unique(("process-menu", key)), Sense::click());
        let name = format!("Acciones de {label}");
        dots.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        if dots.hovered() {
            ui.painter().circle_filled(at.center(), 13.0, SURFACE);
        }
        for dx in [-5.0, 0.0, 5.0] {
            ui.painter().circle_filled(at.center() + vec2(dx, 0.0), 1.5, QUIET);
        }
        widgets::focus_ring(ui, &dots, at, 14.0);
        let dots = dots.on_hover_cursor(egui::CursorIcon::PointingHand);
        egui::Popup::menu(&dots).show(&mut menu);
        (rect, act)
    }

    fn row(&mut self, ui: &mut egui::Ui, row: &Row, wide: bool, picked: &Chosen) -> Option<Act> {
        let windows: Vec<isize> = row.windows.iter().map(|w| w.0).collect();
        let can_kill = !row.killable.is_empty();
        let (rect, act) = self.base_row(ui, ROW, &row.key, &row.name, &windows, can_kill, picked);
        let cells = Cells::new(rect, wide);
        let y = rect.center().y;
        if windows.len() > 1 && matches!(row.key, Key::Program(..)) {
            let open = self.procs.expanded.contains(&row.root);
            let at = Rect::from_center_size(pos2(rect.left() + 42.0, y), vec2(18.0, 26.0));
            let id = Id::unique(("process-expand", &row.key));
            let response = ui.interact(at, id, Sense::click());
            let name = format!("Ventanas de {}", row.name);
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, &name));
            widgets::chevron(ui.painter(), at.center(), open);
            widgets::focus_ring(ui, &response, at, 6.0);
            if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !self.procs.expanded.remove(&row.root) {
                self.procs.expanded.insert(row.root);
            }
        }
        let icon = Rect::from_center_size(pos2(rect.left() + 68.0, y), vec2(24.0, 24.0));
        program_icon(ui, icon, &row.icon, &row.name, &mut self.images);
        let text = Rect::from_min_max(
            pos2(rect.left() + 90.0, rect.top() + 5.0),
            pos2(cells.state - GAP, rect.bottom()),
        );
        two_lines(ui, text, &row.name, &row.detail);
        state(ui, pos2(cells.state, y), row.state);
        let memory = ui.painter().text(
            pos2(cells.memory, y),
            egui::Align2::RIGHT_CENTER,
            size(row.memory),
            theme::regular(12.5),
            if row.shared { MUTED } else { SOFT },
        );
        if row.shared {
            ui.interact(memory, Id::unique(("process-shared", &row.key)), Sense::hover())
                .on_hover_text("Es la de todo el programa, que tiene ventanas en otras sesiones.");
        }
        if wide {
            ui.painter().text(
                pos2(cells.cpu, y),
                egui::Align2::RIGHT_CENTER,
                percent(row.cpu),
                theme::regular(12.5),
                SOFT,
            );
        }
        act
    }

    /// Una de las ventanas de un programa desplegado.
    fn window_row(
        &mut self,
        ui: &mut egui::Ui,
        row: &Row,
        window: &(isize, String, bool),
        wide: bool,
        picked: &Chosen,
    ) -> Option<Act> {
        let (hwnd, title, visible) = window;
        let key = Key::Window(*hwnd);
        let (rect, act) = self.base_row(ui, 32.0, &key, title, &[*hwnd], false, picked);
        let cells = Cells::new(rect, wide);
        let text = Rect::from_min_max(
            pos2(rect.left() + 90.0, rect.top() + 7.0),
            pos2(cells.state - GAP, rect.bottom()),
        );
        let mut child = ui.new_child(UiBuilder::new().max_rect(text).layout(Layout::left_to_right(Align::Min)));
        let label = RichText::new(title).size(12.5).color(QUIET);
        child.add(egui::Label::new(label).truncate().selectable(false));
        let shown = match (row.state, visible) {
            (State::Frozen, _) => State::Frozen,
            (_, true) => State::Visible,
            _ => State::Hidden,
        };
        state(ui, pos2(cells.state, rect.center().y), shown);
        act
    }

    fn selection_bar(&mut self, ui: &mut egui::Ui, picked: &Chosen) -> Option<Act> {
        let mut act = None;
        let confirming = self.procs.confirm.is_some_and(|at| at.elapsed() < CONFIRM);
        ui.add_space(8.0);
        let frame = egui::Frame::new()
            .fill(RAISED)
            .stroke(Stroke::new(1.0, widgets::DASH))
            .corner_radius(CornerRadius::same(26))
            .inner_margin(egui::Margin::symmetric(14, 7));
        // En estrecho, el resumen va en su propia línea.
        let narrow = ui.available_width() < NARROW;
        let summary = if confirming {
            let others = if picked.shared {
                " Incluye ventanas de otras sesiones."
            } else {
                ""
            };
            RichText::new(format!("Se pierde lo no guardado.{others}")).color(DANGER)
        } else {
            let count = plural(picked.count, "seleccionado", "seleccionados");
            RichText::new(format!("{count} · {}", size(picked.memory))).color(BRIGHT)
        };
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            if narrow {
                ui.add(egui::Label::new(summary.clone()).truncate());
            }
            let height = vec2(ui.available_width(), 34.0);
            ui.allocate_ui_with_layout(height, Layout::right_to_left(Align::Center), |ui| {
                let cross = widgets::pill(ui, "Cancelar", Pill::Quiet, 32.0, false).clicked();
                ui.add_enabled_ui(!picked.killable.is_empty(), |ui| {
                    let label = if confirming {
                        format!(
                            "Confirmar: finalizar {}",
                            plural(picked.killable.len(), "proceso", "procesos")
                        )
                    } else {
                        "Finalizar".into()
                    };
                    if widgets::pill(ui, &label, Pill::Danger, 32.0, false).clicked() {
                        if !confirming {
                            self.procs.confirm = Some(Instant::now());
                        } else if self.procs.confirm.is_some_and(|at| at.elapsed() >= ARMING) {
                            act = Some(Act::Kill(picked.killable.clone()));
                        }
                    }
                });
                ui.add_enabled_ui(!picked.windows.is_empty(), |ui| {
                    if !confirming && widgets::pill(ui, "Cerrar ventanas", Pill::Quiet, 32.0, false).clicked() {
                        act = Some(Act::Close(picked.windows.clone()));
                    }
                    if !confirming {
                        let button = widgets::pill(ui, "Mover a…", Pill::Primary, 32.0, false);
                        egui::Popup::menu(&button).show(|ui| {
                            if ui.button("Sin sesión").clicked() {
                                act = Some(Act::Move(picked.windows.clone(), None));
                            }
                            for scene in &self.persisted.scenes {
                                if ui.button(&scene.name).clicked() {
                                    act = Some(Act::Move(picked.windows.clone(), Some(scene.name.clone())));
                                }
                            }
                        });
                    }
                });
                if cross {
                    self.procs.clear_selection();
                }
                if !narrow {
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(summary).truncate());
                    });
                }
            });
        });
        act
    }
}

/// Dónde empieza o acaba cada columna de una fila.
struct Cells {
    /// Borde izquierdo del estado, y derechos de la memoria y el procesador.
    state: f32,
    memory: f32,
    cpu: f32,
}

impl Cells {
    fn new(row: Rect, wide: bool) -> Self {
        let cpu = row.right() - 10.0 - MENU - GAP;
        let memory = if wide { cpu - CPU - GAP } else { cpu };
        Self {
            state: memory - MEMORY - GAP - STATE,
            memory,
            cpu,
        }
    }
}

fn two_lines(ui: &mut egui::Ui, at: Rect, title: &str, detail: &str) {
    let mut child = ui.new_child(UiBuilder::new().max_rect(at).layout(Layout::top_down(Align::Min)));
    child.set_clip_rect(at.intersect(ui.clip_rect()));
    child.spacing_mut().item_spacing.y = 0.0;
    let title = RichText::new(title).font(theme::semibold(13.0)).color(BRIGHT);
    child.add(egui::Label::new(title).truncate().selectable(false));
    let detail = RichText::new(detail).size(11.5).color(MUTED);
    child.add(egui::Label::new(detail).truncate().selectable(false));
}

/// Estado con forma y texto, no solo color.
fn state(ui: &egui::Ui, at: egui::Pos2, state: State) {
    const LIVE: Color32 = Color32::from_rgb(0x4c, 0xc9, 0xa0);
    const ICE: Color32 = Color32::from_rgb(0x8f, 0xc7, 0xff);
    let (label, color) = match state {
        State::Visible => ("A la vista", SOFT),
        State::Hidden => ("Oculto", MUTED),
        State::Frozen => ("Congelado", ICE),
        State::Background => ("De fondo", MUTED),
    };
    let dot = at + vec2(4.0, 0.0);
    match state {
        State::Visible => {
            ui.painter().circle_filled(dot, 3.5, LIVE);
        }
        State::Hidden => {
            ui.painter().circle_stroke(dot, 3.0, Stroke::new(1.5, MUTED));
        }
        State::Frozen => {
            let flake: &[&[[f32; 2]]] = &[&[[12., 2.], [12., 22.]], &[[3.3, 7.], [20.7, 17.]], &[[3.3, 17.], [20.7, 7.]]];
            widgets::glyph(ui.painter(), dot, 11.0, 2.6, ICE, flake);
        }
        State::Background => {
            ui.painter()
                .line_segment([dot - vec2(3.5, 0.0), dot + vec2(3.5, 0.0)], Stroke::new(1.5, MUTED));
        }
    }
    ui.painter().text(
        at + vec2(14.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        theme::regular(12.0),
        color,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(pid: u32, memory: u64, system: bool) -> Info {
        Info {
            pid,
            created: i64::from(pid),
            exe: "app.exe".into(),
            name: "App".into(),
            memory,
            system,
            ..Info::default()
        }
    }

    fn window(hwnd: isize, space: Space) -> Window {
        Window {
            hwnd,
            pid: 1,
            space,
            visible: false,
            title: format!("ventana {hwnd}"),
        }
    }

    #[test]
    fn a_program_in_two_sessions_counts_its_memory_once() {
        let sample = [info(1, 100, false), info(2, 50, true)];
        let program = Program {
            root: 1,
            processes: vec![0, 1],
            windows: vec![
                window(10, Space::Scene("a".into())),
                window(11, Space::Desktop),
                window(12, Space::Desktop),
            ],
        };
        let rows: Vec<Row> = program_rows(&program, &sample, &HashSet::new())
            .into_iter()
            .map(|r| r.1)
            .collect();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r.shared && r.state == State::Hidden));
        assert_eq!(totals(rows.iter()), (1, 150, 0));
        // Lo que es de Windows no se finaliza.
        assert_eq!(rows[0].killable, [(1, 1)]);

        let all: HashSet<Key> = rows.iter().map(|r| r.key.clone()).collect();
        let both = chosen(&rows, &all);
        assert_eq!((both.count, both.memory, both.killable.len()), (2, 150, 1));
        assert_eq!(both.windows, [10, 11, 12]);

        // Una sola ventana se mueve o se cierra sin tocar el programa.
        let one = chosen(&rows, &HashSet::from([Key::Window(12)]));
        assert_eq!((one.count, one.windows, one.killable.len()), (1, vec![12], 0));
    }

    #[test]
    fn filters_by_kind_and_text() {
        let sample = [info(1, 1, false), info(2, 1, true)];
        let program = |index: usize, windows| Program {
            root: sample[index].pid,
            processes: vec![index],
            windows,
        };
        let mut filter = Filter {
            search: String::new(),
            with_windows: true,
            background: false,
            only_frozen: false,
            system: false,
        };
        let open = program(0, vec![window(10, Space::Desktop)]);
        assert!(filter.shows(&open, &sample, false));
        assert!(!filter.shows(&program(0, vec![]), &sample, false));
        assert!(!filter.shows(&program(1, vec![]), &sample, false));
        filter.system = true;
        assert!(filter.shows(&program(1, vec![]), &sample, false));
        filter.only_frozen = true;
        assert!(!filter.shows(&open, &sample, false));
        assert!(filter.shows(&program(0, vec![]), &sample, true));
        filter.only_frozen = false;
        filter.search = "VENTANA 10".into();
        assert!(filter.shows(&open, &sample, false));
        filter.search = "otra".into();
        assert!(!filter.shows(&open, &sample, false));
    }

    #[test]
    fn writes_sizes_the_spanish_way() {
        assert_eq!(size(612 << 20), "612 MB");
        assert_eq!(size(1_395_864_371), "1,3 GB");
        assert_eq!((percent(None), percent(Some(0.01))), ("—".into(), "0 %".into()));
        assert_eq!(percent(Some(2.44)), "2,4 %");
    }
}
