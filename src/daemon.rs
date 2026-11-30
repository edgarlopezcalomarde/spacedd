//! Proceso en segundo plano: atajos, eventos de ventanas, bandeja y estado.
//!
//! Las funciones de ventana solo encolan `Event`; todo se procesa en el bucle principal,
//! así que no hay reentrada sobre el estado.

use crate::capture;
use crate::config::{self, Action, Config, SavedWindow, Scene};
use crate::desktop;
use crate::freeze;
use crate::model::{Model, Space};
use crate::overlay;
use crate::win::{self, Monitor, wide};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering::Relaxed};
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "spaceddMain";
const MAGIC: usize = 0x5350_4444;
const WM_WAKE: u32 = WM_APP;
const WM_TRAY: u32 = WM_APP + 1;
const VERIFY_TIMER: usize = 1;
const LAUNCH_TIMER: usize = 2;
const FREEZE_TIMER: usize = 3;
/// Margen antes de congelar: las apps terminan de ocultarse.
const FREEZE_MS: u32 = 3_000;
/// Pausa entre aperturas para que las ventanas aparezcan en orden.
const LAUNCH_GAP_MS: u32 = 700;
/// Tiempo durante el que se recolocan las ventanas que lanza una escena.
const CLAIM_MS: u32 = 15_000;
/// Margen para que se complete un mostrar/mover asíncrono.
const SETTLE_MS: u32 = 1_000;

pub enum Event {
    Action(Action),
    Hotkey(usize),
    Window { event: u32, hwnd: isize, time: u32 },
    Menu,
    Display,
    TaskbarCreated,
    Verify,
    LaunchNext,
    Freeze,
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Event>> = const { RefCell::new(VecDeque::new()) };
}
static MAIN: AtomicIsize = AtomicIsize::new(0);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

pub fn push(event: Event) {
    QUEUE.with(|q| q.borrow_mut().push_back(event));
    unsafe { PostMessageW(win::handle(MAIN.load(Relaxed)), WM_WAKE, 0, 0) };
}

fn class_name() -> Vec<u16> {
    wide(&win::instance(CLASS))
}

pub fn running() -> bool {
    !unsafe { FindWindowW(class_name().as_ptr(), null()) }.is_null()
}

/// Envía una orden al spacedd en ejecución. `false` si no hay ninguno o no responde.
pub fn send(command: &str) -> bool {
    let class = class_name();
    unsafe {
        let hwnd = FindWindowW(class.as_ptr(), null());
        if hwnd.is_null() {
            return false;
        }
        AllowSetForegroundWindow(ASFW_ANY);
        let data = COPYDATASTRUCT {
            dwData: MAGIC,
            cbData: command.len() as u32,
            lpData: command.as_ptr() as *mut _,
        };
        let mut result = 0;
        SendMessageTimeoutW(
            hwnd,
            WM_COPYDATA,
            0,
            &raw const data as LPARAM,
            SMTO_ABORTIFHUNG,
            3000,
            &mut result,
        ) != 0
            && result == 1
    }
}

fn state_path() -> std::path::PathBuf {
    config::dir().join("state.toml")
}

pub fn load_state() -> Option<Model> {
    toml::from_str(&std::fs::read_to_string(state_path()).ok()?).ok()
}

/// Devuelve el fondo y los iconos que hubiera antes de las sesiones. `false` si no se puede.
fn reset_desktop(model: &mut Model) -> bool {
    if std::mem::take(&mut model.icons_hidden) {
        desktop::show_icons(true);
    }
    reset_wallpaper(model)
}

fn reset_wallpaper(model: &mut Model) -> bool {
    let Some(before) = &model.wallpaper_before else { return true };
    // Si falla se conserva, para reintentarlo.
    let done = desktop::restore(before).is_ok();
    if done {
        model.wallpaper_before = None;
    }
    done
}

fn thaw_all(model: &mut Model) {
    for (pid, created) in model.frozen.drain(..) {
        freeze::resume(pid, created);
    }
}

fn show_all(model: &mut Model) {
    // Antes de mostrar nada: una ventana congelada no responde.
    thaw_all(model);
    model.scene = None;
    reset_desktop(model);
    for w in &mut model.windows {
        if w.hidden && win::exists(w.hwnd, w.pid) {
            win::show(w.hwnd, true);
            w.owned.iter().for_each(|&o| win::show(o, true));
        }
        w.hidden = false;
        w.owned.clear();
    }
}

/// Muestra todo lo oculto a partir del estado guardado (emergencias, sin daemon).
pub fn restore_from_file() {
    if let Some(mut model) = load_state() {
        show_all(&mut model);
        if let Ok(text) = toml::to_string(&model) {
            let _ = config::write_atomic(&state_path(), &text);
        }
    }
}

/// Ventanas que se esperan tras abrir una sesión.
struct Claim {
    since: u32,
    session: String,
    /// Ejecutables de los que aún no ha llegado ninguna ventana.
    missing: Vec<String>,
    /// (ejecutable, posición guardada si la tiene).
    pending: Vec<(String, Option<SavedWindow>)>,
    queue: VecDeque<(String, String)>,
}

struct Daemon {
    hwnd: HWND,
    config: Config,
    model: Model,
    monitors: Vec<Monitor>,
    hotkeys: Vec<Action>,
    claim: Option<Claim>,
    saved: String,
    /// Guardados automáticos en marcha: leen ventanas que aún no se pueden congelar.
    savers: Vec<std::process::Child>,
    freeze_pending: bool,
    /// (fondo, iconos ocultos) aplicados, para no repetirlo en cada cambio.
    desktop: Option<(String, bool)>,
    /// Solo para pruebas: gestionar únicamente ventanas cuyo título contenga este texto.
    only: Option<String>,
}

impl Daemon {
    fn manageable(&self, hwnd: isize) -> bool {
        win::manageable(hwnd) && self.only.as_ref().is_none_or(|t| win::title(hwnd).contains(t))
    }

    fn save(&mut self) {
        let Ok(text) = toml::to_string(&self.model) else { return };
        if text != self.saved {
            match config::write_atomic(&state_path(), &text) {
                Ok(()) => self.saved = text,
                Err(e) => self.notify(&format!("No se pudo guardar el estado: {e}")),
            }
        }
    }

    fn check_monitors(&mut self) -> bool {
        let monitors = win::monitors();
        if monitors.is_empty() || monitors == self.monitors {
            return false;
        }
        self.monitors = monitors;
        self.model.set_monitors(self.monitors.len());
        true
    }

    /// Registra la ventana si es nueva. Devuelve `true` si la sesión debe recolocarla.
    fn add(&mut self, hwnd: isize) -> bool {
        if self.model.window(hwnd).is_some() || !self.manageable(hwnd) {
            return false;
        }
        let pid = win::pid(hwnd);
        self.model.add(hwnd, pid, win::slot_of(hwnd, &self.monitors));
        if self.model.scene.is_none() {
            return false;
        }
        let Some(claim) = self.claim.as_mut().filter(|c| win::now().wrapping_sub(c.since) < CLAIM_MS) else {
            return false;
        };
        let exe = win::exe_name(pid);
        let Some(i) = claim.pending.iter().position(|p| p.0 == exe) else {
            return false;
        };
        if let Some(arrived) = claim.missing.iter().position(|m| *m == exe) {
            claim.missing.swap_remove(arrived);
            if claim.missing.is_empty() {
                self.model.set_incomplete(&claim.session, false);
            }
        }
        match &claim.pending[i].1 {
            Some(saved) => {
                win::place(hwnd, saved, &self.monitors);
                claim.pending.remove(i);
                false
            }
            None => true,
        }
    }

    /// Pone el modelo al día con la realidad antes de ejecutar una orden.
    fn refresh(&mut self) {
        let monitors_changed = self.check_monitors();
        let now = win::now();
        let settled = |shown_at: u32| now.wrapping_sub(shown_at) > SETTLE_MS;
        // Fuera: ventanas cerradas y las que la propia app ocultó (p. ej. a la bandeja).
        self.model
            .windows
            .retain(|w| win::exists(w.hwnd, w.pid) && (w.hidden || win::visible(w.hwnd) || !settled(w.shown_at)));
        // Tras un cambio de pantallas, Windows recoloca ventanas: no se interpreta como arrastre.
        if !monitors_changed {
            let moved: Vec<_> = self
                .model
                .windows
                .iter()
                .filter(|w| !w.hidden && settled(w.shown_at))
                .map(|w| w.hwnd)
                .collect();
            for hwnd in moved {
                self.model.adopt(hwnd, win::slot_of(hwnd, &self.monitors));
            }
        }
        for hwnd in win::list_windows() {
            self.add(hwnd);
        }
    }

    /// Archivo que hay que poner para un fondo: la imagen, o una generada para un color.
    fn wallpaper_file(&self, wallpaper: &str) -> Option<String> {
        let Some(color) = config::parse_color(wallpaper) else {
            return Some(wallpaper.into());
        };
        // Del tamaño de la pantalla mayor, para que cubra con cualquier ajuste.
        let size = self.monitors.iter().fold((16, 16), |size: (i32, i32), m| {
            (size.0.max(m.rect.2 - m.rect.0), size.1.max(m.rect.3 - m.rect.1))
        });
        desktop::solid(&config::dir().join("fondos"), color, (size.0 as u32, size.1 as u32))
            .ok()
            .map(|path| path.display().to_string())
    }

    /// Fondo e iconos de la sesión activa, o los de siempre.
    fn apply_desktop(&mut self) {
        let active = self.model.scene.as_ref().map(|a| &a.name);
        let wanted = self
            .config
            .scenes
            .iter()
            .find(|s| Some(&s.name) == active)
            .map_or_else(Default::default, |s| (s.wallpaper.clone(), s.hide_icons));
        if self.desktop.as_ref() == Some(&wanted) {
            return;
        }
        if wanted.0.is_empty() {
            if !reset_wallpaper(&mut self.model) {
                self.notify("No se pudo recuperar el fondo de pantalla anterior");
            }
        } else {
            // Sin saber cuál había, no se cambia: no se podría devolver.
            if self.model.wallpaper_before.is_none() {
                self.model.wallpaper_before = desktop::current().ok();
                self.save();
            }
            let file = self.wallpaper_file(&wanted.0);
            if self.model.wallpaper_before.is_none() || file.is_none_or(|f| desktop::set(&f).is_err()) {
                self.notify("No se pudo poner el fondo de pantalla de la sesión");
            }
        }
        if wanted.1 {
            if desktop::icons_visible() {
                self.model.icons_hidden = true;
                self.save();
                desktop::show_icons(false);
            }
        } else if std::mem::take(&mut self.model.icons_hidden) {
            desktop::show_icons(true);
        }
        self.desktop = Some(wanted);
    }

    /// Procesos que deberían estar congelados.
    fn sleepers(&self) -> Vec<(u32, i64)> {
        let (idle, mut busy) = self.model.processes_by_use(&self.config);
        if idle.is_empty() {
            return Vec::new();
        }
        let shown = win::list_windows().into_iter().filter(|&w| win::on_screen(w));
        busy.extend(shown.map(win::pid));
        freeze::select(&freeze::processes(), &idle, &busy)
    }

    /// Despierta lo que ya no deba estar congelado.
    fn thaw(&mut self) {
        if self.model.frozen.is_empty() {
            return;
        }
        let wanted = self.sleepers();
        self.model.frozen.retain(|&(pid, created)| {
            let sleeps = wanted.contains(&(pid, created));
            if !sleeps {
                freeze::resume(pid, created);
            }
            sleeps
        });
    }

    fn schedule_freeze(&mut self) {
        // Sin reiniciar la cuenta: los eventos continuos la aplazarían sin fin.
        if !self.freeze_pending {
            self.freeze_pending = true;
            unsafe { SetTimer(self.hwnd, FREEZE_TIMER, FREEZE_MS, None) };
        }
    }

    fn freeze(&mut self) {
        unsafe { KillTimer(self.hwnd, FREEZE_TIMER) };
        self.freeze_pending = false;
        self.savers.retain_mut(|saver| matches!(saver.try_wait(), Ok(None)));
        let opening = self
            .claim
            .as_ref()
            .is_some_and(|c| !c.missing.is_empty() && win::now().wrapping_sub(c.since) < CLAIM_MS);
        // Se espera a que terminen de guardarse y de abrirse.
        if opening || !self.savers.is_empty() {
            return self.schedule_freeze();
        }
        let new: Vec<_> = self
            .sleepers()
            .into_iter()
            .filter(|p| !self.model.frozen.contains(p))
            .collect();
        if new.is_empty() {
            return;
        }
        // Se anota antes de congelar: si algo falla, `restore` sabe qué despertar.
        self.model.frozen.extend(&new);
        self.save();
        for (pid, created) in new {
            if !freeze::suspend(pid, created) {
                self.model.frozen.retain(|p| *p != (pid, created));
            }
        }
        self.save();
    }

    /// Aplica el modelo a las ventanas reales. `moving` son las que además hay que recolocar.
    fn sync(&mut self, mut moving: Vec<isize>) {
        let now = win::now();
        self.thaw();
        let (show, hide): (Vec<_>, Vec<_>) = self.model.plan().into_iter().partition(|p| p.1);
        for &(hwnd, _) in &hide {
            let owned = win::owned_by(hwnd);
            if let Some(w) = self.model.window_mut(hwnd) {
                for o in owned {
                    if !w.owned.contains(&o) {
                        w.owned.push(o);
                    }
                }
                (w.hidden, w.hidden_at) = (true, now);
            }
        }
        // El estado se guarda antes de ocultar: si algo falla, `restore` sabe qué mostrar.
        self.save();
        for &(hwnd, _) in &hide {
            if let Some(w) = self.model.window(hwnd) {
                w.owned.iter().for_each(|&o| win::show(o, false));
                win::show(hwnd, false);
            }
        }
        self.apply_desktop();
        for &(hwnd, _) in &show {
            if let Some(w) = self.model.window_mut(hwnd) {
                win::show(hwnd, true);
                std::mem::take(&mut w.owned).into_iter().for_each(|o| win::show(o, true));
                (w.hidden, w.shown_at) = (false, now);
                moving.push(hwnd);
            }
        }
        for hwnd in moving {
            let Some(w) = self.model.window(hwnd) else { continue };
            if self.model.should_show(w)
                && let Some(target) = self.model.target_monitor(w)
                && target != win::slot_of(hwnd, &self.monitors)
            {
                let from = win::monitor_index(hwnd, &self.monitors);
                win::move_to(hwnd, &self.monitors[from], &self.monitors[target]);
                if let Some(w) = self.model.window_mut(hwnd) {
                    w.shown_at = now;
                }
            }
        }
        self.save();
        if !hide.is_empty() {
            unsafe { SetTimer(self.hwnd, VERIFY_TIMER, 700, None) };
        }
        if !self.model.processes_by_use(&self.config).0.is_empty() {
            self.schedule_freeze();
        }
    }

    /// Comprueba que lo ocultado sigue oculto (las apps elevadas o colgadas se resisten).
    fn verify(&mut self) {
        unsafe { KillTimer(self.hwnd, VERIFY_TIMER) };
        for w in &mut self.model.windows {
            // Sigue a la vista (app colgada o que se resiste): no se da por oculta.
            if w.hidden && win::visible(w.hwnd) {
                w.hidden = false;
            }
        }
        self.save();
    }

    fn focus(&mut self, monitor: usize) {
        win::focus(self.model.focus_target(monitor));
    }

    fn on_window(&mut self, event: u32, hwnd: isize, time: u32) {
        match event {
            EVENT_OBJECT_DESTROY => {
                if self.model.window(hwnd).is_some_and(|w| !win::exists(hwnd, w.pid)) {
                    self.model.remove(hwnd);
                    self.save();
                }
            }
            EVENT_SYSTEM_MOVESIZEEND => {
                if self.model.window(hwnd).is_some() && !self.check_monitors() {
                    self.model.adopt(hwnd, win::slot_of(hwnd, &self.monitors));
                    self.save();
                }
            }
            _ => {
                if let Some(w) = self.model.window(hwnd) {
                    // Un evento anterior a nuestra ocultación no significa que haya reaparecido.
                    if w.hidden && win::visible(hwnd) && (time.wrapping_sub(w.hidden_at) as i32) > 0 {
                        self.reappeared(hwnd);
                    }
                } else if self.manageable(hwnd) {
                    self.check_monitors();
                    let moving = if self.add(hwnd) { vec![hwnd] } else { vec![] };
                    self.sync(moving);
                }
                if event == EVENT_SYSTEM_FOREGROUND && self.model.window(hwnd).is_some_and(|w| !w.hidden) {
                    self.model.focused(hwnd);
                }
            }
        }
    }

    /// Una ventana oculta se ha mostrado sola.
    fn reappeared(&mut self, hwnd: isize) {
        let in_scene = self.model.scene.is_some();
        let slot = win::slot_of(hwnd, &self.monitors);
        let Some(w) = self.model.window_mut(hwnd) else { return };
        w.hidden = false;
        if !in_scene {
            // Se salta a su espacio.
            std::mem::take(&mut w.owned).into_iter().for_each(|o| win::show(o, true));
            match w.space.clone() {
                Space::Ws(id) => {
                    self.model.switch(id);
                }
                Space::Scene(_) => {
                    let space = Space::Ws(self.model.active[slot]);
                    self.model.window_mut(hwnd).unwrap().space = space;
                }
            }
            self.model.focused(hwnd);
        }
        // En una escena, `sync` la vuelve a ocultar.
        self.sync(vec![hwnd]);
    }

    /// Cambia a una sesión, o vuelve al escritorio normal con `None`.
    fn set_scene(&mut self, name: Option<&str>) {
        let scene = match name {
            Some(name) => match self.config.scenes.iter().find(|s| s.name == name) {
                Some(scene) => Some(scene.clone()),
                None => return self.notify(&format!("No existe la sesión «{name}»")),
            },
            None => None,
        };
        self.refresh();
        let active = self.model.scene.as_ref().map(|a| a.name.clone());
        if active.as_deref() == name {
            return;
        }
        let close = self
            .config
            .scenes
            .iter()
            .any(|s| s.close_on_exit && Some(&s.name) == active.as_ref());
        let closing = self.model.exit_scene(close);
        self.claim = None;
        if let Some(scene) = &scene {
            // Una sesión guardada reparte sus ventanas; las demás van a una sola pantalla.
            let monitor = scene.windows.is_empty().then(|| match scene.monitor {
                0 => win::cursor_slot(&self.monitors),
                n => usize::from(n - 1),
            });
            self.model.enter_scene(&scene.name, monitor);
        }
        // Un solo `sync`: al pasar de una sesión a otra no asoma nada de lo oculto.
        self.sync(vec![]);
        closing.into_iter().for_each(win::close);
        let slot = self
            .model
            .scene
            .as_ref()
            .and_then(|s| s.monitor)
            .unwrap_or_else(|| win::cursor_slot(&self.monitors));
        match scene {
            // Sin tocar el foco: así las apps recién abiertas pueden tomarlo.
            Some(scene) if !self.model.windows.iter().any(|w| w.space == Space::Scene(scene.name.clone())) => self.launch(&scene),
            _ => self.focus(slot),
        }
    }

    fn launch(&mut self, scene: &Scene) {
        let mut queue = VecDeque::new();
        let mut pending = Vec::new();
        // Las URLs ya están validadas: sin espacios, comillas ni guion inicial.
        let browser_args = |urls: &[String]| format!("{} --new-window {}", scene.browser_args, urls.join(" "));
        for w in &scene.windows {
            let args = if capture::is_browser(&w.exe) {
                browser_args(&w.urls)
            } else {
                w.args.clone()
            };
            queue.push_back((w.path.clone(), args));
            pending.push((w.exe.clone(), Some(w.clone())));
        }
        for app in &scene.apps {
            queue.push_back((app.path.clone(), app.args.clone()));
            pending.push((win::file_name(&app.path), None));
        }
        if !scene.urls.is_empty() {
            queue.push_back((scene.browser.clone(), browser_args(&scene.urls)));
            pending.push((win::file_name(&scene.browser), None));
        }
        let missing: Vec<String> = pending.iter().map(|p| p.0.clone()).collect();
        self.model.set_incomplete(&scene.name, !missing.is_empty());
        self.save();
        self.claim = Some(Claim {
            since: win::now(),
            session: scene.name.clone(),
            missing,
            pending,
            queue,
        });
        self.launch_next();
    }

    fn launch_next(&mut self) {
        unsafe { KillTimer(self.hwnd, LAUNCH_TIMER) };
        let Some(claim) = &mut self.claim else { return };
        let Some((file, args)) = claim.queue.pop_front() else { return };
        claim.since = win::now();
        if !claim.queue.is_empty() {
            unsafe { SetTimer(self.hwnd, LAUNCH_TIMER, LAUNCH_GAP_MS, None) };
        }
        unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        if !win::launch(&file, &args) {
            self.notify(&format!("No se pudo abrir {}", win::file_name(&file)));
        }
    }

    fn open_overlay(&mut self, args: &[&str]) {
        match std::env::current_exe().and_then(|e| std::process::Command::new(e).arg("overlay").args(args).spawn()) {
            // Permite que la interfaz tome el foco para escribir.
            Ok(child) => unsafe {
                AllowSetForegroundWindow(child.id());
            },
            Err(_) => self.notify("No se pudo abrir la interfaz"),
        }
    }

    /// Cambio pedido por el usuario. En modo dock, la sesión que se deja se guarda
    /// después, ya oculta.
    fn change_scene(&mut self, target: Option<&str>) {
        let leaving = self.model.autosave(&self.config, target);
        self.set_scene(target);
        // Si no se ha podido cambiar, sigue a la vista y no se toca.
        let current = self.model.scene.as_ref().map(|a| a.name.as_str());
        if let Some(name) = leaving.filter(|name| current != Some(name)) {
            let started = std::env::current_exe().and_then(|e| std::process::Command::new(e).args(["autosave", &name]).spawn());
            match started {
                Ok(saver) => self.savers.push(saver),
                Err(_) => self.notify(&format!("No se pudo guardar «{name}»")),
            }
        }
    }

    fn action(&mut self, action: Action) {
        match action {
            Action::Quit => unsafe { PostQuitMessage(0) },
            Action::Reload => self.reload(),
            Action::Overlay => self.open_overlay(&[]),
            Action::SaveSession => self.open_overlay(&["save"]),
            Action::Scene(name) => {
                let active = self.model.scene.as_ref().is_some_and(|a| a.name == name);
                self.change_scene((!active).then_some(&name));
            }
            Action::Open(name) => self.change_scene(Some(&name)),
            Action::Leave => self.change_scene(None),
            Action::Notice(text) => self.notify(&text),
            Action::Adopt(name) => {
                if self.config.scenes.iter().any(|s| s.name == name) {
                    self.refresh();
                    self.claim = None;
                    // Se acaba de guardar: lo guardado es lo que hay.
                    self.model.set_incomplete(&name, false);
                    self.model.adopt_into(&name);
                    self.sync(vec![]);
                }
            }
            Action::Rename(old, new) => {
                self.model.rename_scene(&old, &new);
                self.reload();
            }
            Action::Restore => {
                self.refresh();
                self.claim = None;
                let monitors = &self.monitors;
                self.model.gather(|hwnd| win::slot_of(hwnd, monitors));
                self.sync(vec![]);
            }
            // El resto cambia la disposición y está bloqueado durante una sesión.
            _ if self.model.scene.is_some() => {}
            Action::Switch(id) => {
                self.refresh();
                if let Some(monitor) = self.model.switch(id) {
                    self.sync(vec![]);
                    self.focus(monitor);
                }
            }
            Action::Send(id) => {
                let hwnd = win::foreground();
                self.refresh();
                let from = win::slot_of(hwnd, &self.monitors);
                if self.model.send(hwnd, id) {
                    self.sync(vec![hwnd]);
                    self.focus(from);
                }
            }
            Action::Assign(hwnd, id) => {
                self.refresh();
                if self.model.send(hwnd, id) {
                    self.sync(vec![hwnd]);
                }
            }
            Action::Move(direction) => {
                let foreground = win::foreground();
                self.refresh();
                let from = if self.model.window(foreground).is_some() {
                    win::slot_of(foreground, &self.monitors)
                } else {
                    win::cursor_slot(&self.monitors)
                };
                if let Some(to) = self.model.move_workspace(from, direction) {
                    let all = self.model.windows.iter().map(|w| w.hwnd).collect();
                    self.sync(all);
                    self.focus(to);
                }
            }
        }
    }

    fn reload(&mut self) {
        match config::load() {
            Ok(new) => {
                self.refresh();
                self.config = new;
                self.model.apply_config(&self.config);
                self.register_hotkeys();
                let all = self.model.windows.iter().map(|w| w.hwnd).collect();
                self.sync(all);
            }
            Err(e) => self.notify(&format!("Configuración no válida, se mantiene la anterior: {e}")),
        }
    }

    fn register_hotkeys(&mut self) {
        for id in 0..self.hotkeys.len() {
            unsafe { UnregisterHotKey(self.hwnd, id as i32) };
        }
        let mut busy = Vec::new();
        self.hotkeys = Vec::new();
        for b in self.config.bindings().unwrap_or_default() {
            let id = self.hotkeys.len() as i32;
            if unsafe { RegisterHotKey(self.hwnd, id, b.mods | MOD_NOREPEAT, b.key) } == 0 {
                busy.push(b.text);
            }
            self.hotkeys.push(b.action);
        }
        if !busy.is_empty() {
            self.notify(&format!("Atajos ocupados por otra aplicación: {}", busy.join(", ")));
        }
    }

    fn tray_data(&self) -> NOTIFYICONDATAW {
        let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = self.hwnd;
        data.uID = 1;
        data
    }

    fn add_tray(&self) {
        let mut data = self.tray_data();
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = WM_TRAY;
        data.hIcon = app_icon();
        copy(&mut data.szTip, "spacedd");
        unsafe { Shell_NotifyIconW(NIM_ADD, &data) };
    }

    fn notify(&self, text: &str) {
        let mut data = self.tray_data();
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_WARNING;
        copy(&mut data.szInfoTitle, "spacedd");
        copy(&mut data.szInfo, text);
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
    }

    fn menu(&mut self) {
        let mut actions = Vec::new();
        let chosen = unsafe {
            let menu = CreatePopupMenu();
            let mut item = |label: &str, checked: bool, action: Action| {
                actions.push(action);
                let label = wide(&label.replace('&', "&&"));
                AppendMenuW(
                    menu,
                    MF_STRING | if checked { MF_CHECKED } else { 0 },
                    actions.len(),
                    label.as_ptr(),
                );
            };
            for s in &self.config.scenes {
                let active = self.model.scene.as_ref().is_some_and(|a| a.name == s.name);
                item(&format!("Sesión: {}", s.name), active, Action::Scene(s.name.clone()));
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            item("Sesiones y ajustes…", false, Action::Overlay);
            item("Guardar sesión…", false, Action::SaveSession);
            item("Mostrar todas las ventanas", false, Action::Restore);
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            item("Salir", false, Action::Quit);

            let mut p = POINT { x: 0, y: 0 };
            GetCursorPos(&mut p);
            SetForegroundWindow(self.hwnd);
            let id = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, self.hwnd, null());
            DestroyMenu(menu);
            id as usize
        };
        if let Some(action) = chosen.checked_sub(1).and_then(|i| actions.get(i)) {
            self.action(action.clone());
        }
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Action(a) => self.action(a),
            Event::Hotkey(id) => {
                if let Some(a) = self.hotkeys.get(id).cloned() {
                    self.action(a);
                }
            }
            Event::Window { event, hwnd, time } => self.on_window(event, hwnd, time),
            Event::Menu => self.menu(),
            Event::Display => {
                self.check_monitors();
                self.sync(vec![]);
            }
            Event::TaskbarCreated => {
                self.add_tray();
                // El Explorador se ha reiniciado: los iconos vuelven a estar visibles.
                self.desktop = None;
                self.apply_desktop();
                self.save();
            }
            Event::Verify => self.verify(),
            Event::LaunchNext => self.launch_next(),
            Event::Freeze => self.freeze(),
        }
    }

    /// Recupera el estado anterior y lo concilia con las ventanas actuales.
    fn start(&mut self) {
        self.model = load_state().unwrap_or_default();
        // Se parte de cero: lo que quedara congelado de antes se despierta.
        thaw_all(&mut self.model);
        self.check_monitors();
        self.model.set_monitors(self.monitors.len());
        self.model.apply_config(&self.config);
        self.model
            .windows
            .retain(|w| win::exists(w.hwnd, w.pid) && (w.hidden || !win::out_of_reach(w.pid)));
        // Sin nada oculto (p. ej. tras un apagón) no tiene sentido arrancar dentro de una escena.
        if !self.model.windows.iter().any(|w| w.hidden) {
            self.model.scene = None;
        }
        for w in &mut self.model.windows {
            if w.hidden && win::visible(w.hwnd) {
                w.hidden = false;
                std::mem::take(&mut w.owned).into_iter().for_each(|o| win::show(o, true));
            }
        }
        for hwnd in win::list_windows() {
            self.add(hwnd);
        }
        self.sync(vec![]);
    }
}

/// El logo (icono número 1 del programa) al tamaño de la bandeja; sin él, el genérico.
fn app_icon() -> HICON {
    unsafe {
        let (width, height) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        let module = GetModuleHandleW(null());
        // El 1 es el identificador del recurso, no una dirección.
        let icon = LoadImageW(
            module,
            std::ptr::without_provenance(1),
            IMAGE_ICON,
            width,
            height,
            LR_DEFAULTCOLOR,
        );
        if icon.is_null() {
            LoadIconW(null_mut(), IDI_APPLICATION)
        } else {
            icon
        }
    }
}

fn copy(target: &mut [u16], text: &str) {
    let last = target.len() - 1;
    let mut n = 0;
    for (slot, c) in target[..last].iter_mut().zip(text.encode_utf16()) {
        *slot = c;
        n += 1;
    }
    target[n] = 0;
}

unsafe extern "system" fn win_event(_: HWINEVENTHOOK, event: u32, hwnd: HWND, object: i32, child: i32, _: u32, time: u32) {
    if hwnd.is_null() || object != OBJID_WINDOW || child != 0 {
        return;
    }
    // Los controles hijos aparecen constantemente y no interesan.
    if matches!(event, EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED) && unsafe { GetAncestor(hwnd, GA_ROOT) } != hwnd {
        return;
    }
    push(Event::Window {
        event,
        hwnd: hwnd as isize,
        time,
    });
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => push(Event::Hotkey(wparam)),
        WM_COPYDATA => {
            let data = unsafe { &*(lparam as *const COPYDATASTRUCT) };
            if data.dwData != MAGIC || data.lpData.is_null() || data.cbData > 4096 {
                return 0;
            }
            let bytes = unsafe { std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize) };
            let Some(action) = std::str::from_utf8(bytes).ok().and_then(config::parse_command) else {
                return 0;
            };
            push(Event::Action(action));
            return 1;
        }
        WM_TRAY => match lparam as u32 {
            WM_RBUTTONUP => push(Event::Menu),
            WM_LBUTTONDBLCLK => push(Event::Action(Action::Overlay)),
            _ => {}
        },
        WM_DISPLAYCHANGE => push(Event::Display),
        WM_SETTINGCHANGE if wparam == SPI_SETWORKAREA as usize => push(Event::Display),
        WM_TIMER if wparam == VERIFY_TIMER => push(Event::Verify),
        WM_TIMER if wparam == LAUNCH_TIMER => push(Event::LaunchNext),
        WM_TIMER if wparam == FREEZE_TIMER => push(Event::Freeze),
        // Al cerrar sesión no hay tiempo de volver al bucle.
        WM_ENDSESSION if wparam != 0 => restore_from_file(),
        WM_CLOSE => push(Event::Action(Action::Quit)),
        m if m == TASKBAR_CREATED.load(Relaxed) && m != 0 => push(Event::TaskbarCreated),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    0
}

/// Abrir spacedd otra vez muestra la interfaz de sesiones, sobre el que ya está en marcha.
fn show_running() -> Result<(), String> {
    // Si ya está abierta se trae al frente; abrirla otra vez la ocultaría.
    if win::take_focus() {
        return Ok(());
    }
    // La muestra este mismo proceso, que tiene permiso para tomar el foco.
    overlay::run(false)
}

pub fn run() -> Result<(), String> {
    let (class, mutex, taskbar) = (class_name(), wide(&win::instance(r"Local\spacedd")), wide("TaskbarCreated"));
    unsafe {
        CreateMutexW(null(), 0, mutex.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return show_running();
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
    }
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_from_file();
        default_hook(info);
    }));

    let hwnd = unsafe {
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(proc);
        wc.hInstance = GetModuleHandleW(null());
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        // Ventana normal pero nunca visible: así recibe los avisos de difusión del sistema.
        CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            wc.hInstance,
            null(),
        )
    };
    if hwnd.is_null() {
        return Err("no se pudo crear la ventana principal".into());
    }
    MAIN.store(hwnd as isize, Relaxed);
    TASKBAR_CREATED.store(unsafe { RegisterWindowMessageW(taskbar.as_ptr()) }, Relaxed);

    let (config, config_error) = match config::load() {
        Ok(c) => (c, None),
        Err(e) => (Config::default(), Some(e)),
    };
    let mut daemon = Daemon {
        hwnd,
        config,
        model: Model::default(),
        monitors: vec![],
        hotkeys: vec![],
        claim: None,
        saved: String::new(),
        desktop: None,
        savers: Vec::new(),
        freeze_pending: false,
        only: std::env::var("SPACEDD_ONLY").ok(),
    };
    daemon.add_tray();
    if let Some(e) = config_error {
        daemon.notify(&format!("Configuración no válida, se usa la predeterminada: {e}"));
    }
    unsafe {
        for (min, max) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_OBJECT_DESTROY, EVENT_OBJECT_SHOW),
            (EVENT_OBJECT_UNCLOAKED, EVENT_OBJECT_UNCLOAKED),
        ] {
            let hook = SetWinEventHook(
                min,
                max,
                null_mut(),
                Some(win_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            if hook.is_null() {
                return Err("no se pudieron vigilar las ventanas".into());
            }
        }
    }
    daemon.register_hotkeys();
    daemon.start();

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        while let Some(event) = QUEUE.with(|q| q.borrow_mut().pop_front()) {
            daemon.handle(event);
        }
    }

    show_all(&mut daemon.model);
    daemon.save();
    unsafe { Shell_NotifyIconW(NIM_DELETE, &daemon.tray_data()) };
    Ok(())
}
