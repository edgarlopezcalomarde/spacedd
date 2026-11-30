//! Lógica de espacios sin Win32. Se guarda tal cual en `state.toml`.

use crate::config::{Config, Mode};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const MAX_MONITORS: usize = 2;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Space {
    Ws(u32),
    Scene(String),
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Window {
    pub hwnd: isize,
    pub pid: u32,
    pub space: Space,
    /// Oculta por spacedd. Solo se vuelve a mostrar lo que ocultó spacedd.
    pub hidden: bool,
    /// Ventanas flotantes ocultadas junto con esta.
    #[serde(default)]
    pub owned: Vec<isize>,
    #[serde(skip)]
    pub hidden_at: u32,
    #[serde(skip)]
    pub shown_at: u32,
    #[serde(skip)]
    pub focus: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Slot {
    pub id: u32,
    /// Pantalla según la configuración y pantalla actual (cambia al mover el espacio).
    pub configured: u8,
    pub monitor: u8,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ActiveScene {
    pub name: String,
    /// `None`: cada ventana conserva su pantalla.
    pub monitor: Option<usize>,
}

/// Fondo que había antes de que una sesión pusiera el suyo.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Wallpaper {
    /// Carpeta de la presentación, si había una.
    pub slideshow: Option<String>,
    /// (pantalla, imagen); imagen vacía = color liso.
    pub images: Vec<(String, String)>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Model {
    pub monitors: usize,
    /// Espacio visible en cada pantalla.
    pub active: [u32; MAX_MONITORS],
    /// Sesiones cuyas ventanas no llegaron a abrirse todas: al guardarlas solas se
    /// conservan las que falten.
    pub incomplete: Vec<String>,
    /// Los iconos del escritorio los ha ocultado spacedd.
    pub icons_hidden: bool,
    /// Procesos congelados: (número, momento de arranque).
    pub frozen: Vec<(u32, i64)>,
    pub scene: Option<ActiveScene>,
    pub wallpaper_before: Option<Wallpaper>,
    pub spaces: Vec<Slot>,
    pub windows: Vec<Window>,
    #[serde(skip)]
    focus_count: u64,
}

impl Model {
    /// Sesión que hay que guardar al cambiar a `target` (modo dock).
    pub fn autosave(&self, config: &Config, target: Option<&str>) -> Option<String> {
        let name = &self.scene.as_ref()?.name;
        let scene = config.scenes.iter().find(|s| &s.name == name)?;
        // Las que cierran sus ventanas al salir no dejan nada que leer.
        if config.mode != Mode::Dock || scene.keep || scene.close_on_exit || target == Some(name.as_str()) {
            return None;
        }
        Some(name.clone())
    }

    pub fn set_incomplete(&mut self, name: &str, incomplete: bool) {
        self.incomplete.retain(|n| n != name);
        if incomplete {
            self.incomplete.push(name.into());
        }
    }

    pub fn apply_config(&mut self, config: &Config) {
        self.incomplete.retain(|n| config.scenes.iter().any(|s| &s.name == n));
        self.spaces = config
            .workspaces
            .iter()
            .map(|w| {
                // Un espacio movido conserva su pantalla salvo que se cambie en la configuración.
                let moved = self.spaces.iter().find(|s| s.id == w.id && s.configured == w.monitor);
                Slot {
                    id: w.id,
                    configured: w.monitor,
                    monitor: moved.map_or(w.monitor, |s| s.monitor),
                }
            })
            .collect();
        self.spaces.sort_by_key(|s| s.id);
        // Mover espacios puede haber dejado una pantalla vacía tras cambiar la configuración.
        if (1..=MAX_MONITORS as u8).any(|m| !self.spaces.iter().any(|s| s.monitor == m)) {
            self.spaces.iter_mut().for_each(|s| s.monitor = s.configured);
        }
        if self
            .scene
            .as_ref()
            .is_some_and(|a| !config.scenes.iter().any(|s| s.name == a.name))
        {
            self.scene = None;
        }
        self.normalize();
        let fallback = Space::Ws(self.active[0]);
        for w in &mut self.windows {
            let exists = match &w.space {
                Space::Ws(id) => self.spaces.iter().any(|s| s.id == *id),
                Space::Scene(name) => config.scenes.iter().any(|s| &s.name == name),
            };
            if !exists {
                w.space = fallback.clone();
            }
        }
    }

    pub fn set_monitors(&mut self, count: usize) {
        self.monitors = count.clamp(1, MAX_MONITORS);
        if let Some(scene) = &mut self.scene {
            scene.monitor = scene.monitor.map(|m| m.min(self.monitors - 1));
        }
        self.normalize();
    }

    /// Pantalla (índice desde 0) donde se ve un espacio con las pantallas conectadas.
    pub fn monitor_of(&self, id: u32) -> Option<usize> {
        let slot = self.spaces.iter().find(|s| s.id == id)?;
        Some(usize::from(slot.monitor).clamp(1, self.monitors.max(1)) - 1)
    }

    fn normalize(&mut self) {
        for m in 0..self.monitors.max(1) {
            if self.monitor_of(self.active[m]) != Some(m)
                && let Some(first) = self.spaces.iter().find(|s| self.monitor_of(s.id) == Some(m))
            {
                self.active[m] = first.id;
            }
        }
    }

    /// Procesos con ventanas, separados en (los que se pueden congelar, los que no). Solo se
    /// congela el que tiene todas sus ventanas en sesiones que no se ven y lo permiten.
    pub fn processes_by_use(&self, config: &Config) -> (HashSet<u32>, HashSet<u32>) {
        let (mut idle, mut busy) = (HashSet::new(), HashSet::new());
        for w in &self.windows {
            let sleeps = !self.should_show(w)
                && matches!(&w.space, Space::Scene(name)
                    if config.scenes.iter().any(|s| &s.name == name && !s.keep_running));
            if sleeps {
                idle.insert(w.pid);
            } else {
                busy.insert(w.pid);
            }
        }
        idle.retain(|pid| !busy.contains(pid));
        (idle, busy)
    }

    pub fn window(&self, hwnd: isize) -> Option<&Window> {
        self.windows.iter().find(|w| w.hwnd == hwnd)
    }

    pub fn window_mut(&mut self, hwnd: isize) -> Option<&mut Window> {
        self.windows.iter_mut().find(|w| w.hwnd == hwnd)
    }

    /// Registra una ventana nueva en el espacio que se está viendo.
    pub fn add(&mut self, hwnd: isize, pid: u32, monitor: usize) {
        if self.window(hwnd).is_some() {
            return;
        }
        let space = match &self.scene {
            Some(s) => Space::Scene(s.name.clone()),
            None => Space::Ws(self.active[monitor.min(self.monitors.max(1) - 1)]),
        };
        self.windows.push(Window {
            hwnd,
            pid,
            space,
            hidden: false,
            owned: vec![],
            hidden_at: 0,
            shown_at: 0,
            focus: 0,
        });
    }

    pub fn remove(&mut self, hwnd: isize) {
        self.windows.retain(|w| w.hwnd != hwnd);
    }

    pub fn should_show(&self, window: &Window) -> bool {
        match (&self.scene, &window.space) {
            (Some(a), Space::Scene(name)) => &a.name == name,
            (None, Space::Ws(id)) => self.monitor_of(*id).is_some_and(|m| self.active[m] == *id),
            _ => false,
        }
    }

    /// Pantalla a la que debe ir una ventana visible.
    pub fn target_monitor(&self, window: &Window) -> Option<usize> {
        match &window.space {
            Space::Ws(id) => self.monitor_of(*id),
            Space::Scene(_) => self.scene.as_ref().and_then(|s| s.monitor),
        }
    }

    /// Cambios pendientes: (ventana, `true` = mostrar).
    pub fn plan(&self) -> Vec<(isize, bool)> {
        self.windows
            .iter()
            .filter_map(|w| {
                let show = self.should_show(w);
                (show == w.hidden).then_some((w.hwnd, show))
            })
            .collect()
    }

    pub fn switch(&mut self, id: u32) -> Option<usize> {
        if self.scene.is_some() {
            return None;
        }
        let monitor = self.monitor_of(id)?;
        self.active[monitor] = id;
        Some(monitor)
    }

    pub fn send(&mut self, hwnd: isize, id: u32) -> bool {
        if self.scene.is_some() || self.monitor_of(id).is_none() {
            return false;
        }
        self.window_mut(hwnd).map(|w| w.space = Space::Ws(id)).is_some()
    }

    /// La ventana se ha arrastrado a otra pantalla: pasa al espacio visible allí.
    pub fn adopt(&mut self, hwnd: isize, monitor: usize) {
        if self.scene.is_some() || monitor >= self.monitors {
            return;
        }
        let Some(w) = self.window(hwnd) else { return };
        if !w.hidden && self.should_show(w) && self.target_monitor(w) != Some(monitor) {
            let space = Space::Ws(self.active[monitor]);
            self.window_mut(hwnd).unwrap().space = space;
        }
    }

    /// Mueve el espacio visible de `from` a la pantalla contigua. Devuelve la pantalla destino.
    pub fn move_workspace(&mut self, from: usize, direction: i32) -> Option<usize> {
        let to = from.checked_add_signed(direction as isize)?;
        if self.scene.is_some() || from >= self.monitors || to >= self.monitors {
            return None;
        }
        let (moving, displaced) = (self.active[from], self.active[to]);
        let has_other = self
            .spaces
            .iter()
            .any(|s| s.id != moving && self.monitor_of(s.id) == Some(from));
        for s in &mut self.spaces {
            if s.id == moving {
                s.monitor = to as u8 + 1;
            } else if s.id == displaced && !has_other {
                // La pantalla de origen se quedaría sin espacios: se intercambian.
                s.monitor = from as u8 + 1;
            }
        }
        self.active[to] = moving;
        self.normalize();
        Some(to)
    }

    pub fn enter_scene(&mut self, name: &str, monitor: Option<usize>) {
        let monitor = monitor.map(|m| m.min(self.monitors.max(1) - 1));
        self.scene = Some(ActiveScene {
            name: name.into(),
            monitor,
        });
    }

    /// Lo que se ve ahora pasa a formar la sesión `name`, que queda activa.
    pub fn adopt_into(&mut self, name: &str) {
        let visible: Vec<isize> = self.windows.iter().filter(|w| self.should_show(w)).map(|w| w.hwnd).collect();
        for hwnd in visible {
            if let Some(w) = self.window_mut(hwnd) {
                w.space = Space::Scene(name.into());
            }
        }
        self.enter_scene(name, None);
    }

    pub fn rename_scene(&mut self, old: &str, new: &str) {
        self.incomplete.iter_mut().filter(|n| *n == old).for_each(|n| *n = new.into());
        for w in &mut self.windows {
            if w.space == Space::Scene(old.into()) {
                w.space = Space::Scene(new.into());
            }
        }
        if let Some(scene) = self.scene.as_mut().filter(|s| s.name == old) {
            scene.name = new.into();
        }
    }

    /// Sale de la escena. Con `close`, sus ventanas pasan al escritorio normal (para que
    /// se vea si piden guardar) y se devuelven para cerrarlas.
    pub fn exit_scene(&mut self, close: bool) -> Vec<isize> {
        let Some(scene) = self.scene.take() else { return vec![] };
        if !close {
            return vec![];
        }
        let space = Space::Ws(self.active[scene.monitor.unwrap_or(0)]);
        let mut closing = vec![];
        for w in &mut self.windows {
            if w.space == Space::Scene(scene.name.clone()) {
                w.space = space.clone();
                closing.push(w.hwnd);
            }
        }
        closing
    }

    /// Emergencia: todo pasa al espacio visible de la pantalla en la que está.
    pub fn gather(&mut self, monitor_of_window: impl Fn(isize) -> usize) {
        self.scene = None;
        let last = self.monitors.max(1) - 1;
        for w in &mut self.windows {
            w.space = Space::Ws(self.active[monitor_of_window(w.hwnd).min(last)]);
        }
    }

    pub fn focused(&mut self, hwnd: isize) {
        self.focus_count = self.focus_count.max(self.windows.iter().map(|w| w.focus).max().unwrap_or(0)) + 1;
        let n = self.focus_count;
        if let Some(w) = self.window_mut(hwnd) {
            w.focus = n;
        }
    }

    /// Ventana visible usada más recientemente en una pantalla.
    pub fn focus_target(&self, monitor: usize) -> Option<isize> {
        self.windows
            .iter()
            .filter(|w| self.should_show(w) && self.target_monitor(w).is_none_or(|m| m == monitor))
            .max_by_key(|w| w.focus)
            .map(|w| w.hwnd)
    }
}

/// (izquierda, arriba, derecha, abajo)
pub type Rect = (i32, i32, i32, i32);

/// Lleva un rectángulo de un área de trabajo a otra manteniendo su posición relativa.
pub fn translate(r: Rect, from: Rect, to: Rect) -> Rect {
    let axis = |a: i32, b: i32, from: (i32, i32), to: (i32, i32)| {
        let (from_len, to_len) = ((from.1 - from.0).max(1), (to.1 - to.0).max(1));
        let scale = |v: i32| (i64::from(v) * i64::from(to_len) / i64::from(from_len)) as i32;
        let len = scale(b - a).clamp(1, to_len);
        let start = (to.0 + scale(a - from.0)).clamp(to.0, to.1.max(to.0 + len) - len);
        (start, start + len)
    };
    let x = axis(r.0, r.2, (from.0, from.2), (to.0, to.2));
    let y = axis(r.1, r.3, (from.1, from.3), (to.1, to.3));
    (x.0, y.0, x.1, y.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dos pantallas; ventana 10 en la primera (espacio 1) y 20 en la segunda (espacio 6).
    fn model() -> Model {
        let mut m = Model::default();
        m.set_monitors(2);
        m.apply_config(&Config::default());
        m.add(10, 1, 0);
        m.add(20, 2, 1);
        m
    }

    fn apply(m: &mut Model) {
        for (hwnd, show) in m.plan() {
            m.window_mut(hwnd).unwrap().hidden = !show;
        }
    }

    #[test]
    fn switching_one_monitor_leaves_the_other() {
        let mut m = model();
        assert_eq!(m.active, [1, 6]);
        assert_eq!(m.switch(2), Some(0));
        assert_eq!(m.plan(), vec![(10, false)]);
        apply(&mut m);
        m.switch(1);
        assert_eq!(m.plan(), vec![(10, true)]);
    }

    #[test]
    fn send_and_drag() {
        let mut m = model();
        assert!(m.send(10, 7));
        assert_eq!(m.plan(), vec![(10, false)]);
        assert!(!m.send(10, 99));
        m.adopt(20, 0);
        assert_eq!(m.window(20).unwrap().space, Space::Ws(1));
    }

    #[test]
    fn move_workspace_between_monitors() {
        let mut m = model();
        assert_eq!(m.move_workspace(0, -1), None);
        assert_eq!(m.move_workspace(0, 1), Some(1));
        assert_eq!(m.active, [2, 1]);
        assert_eq!(m.monitor_of(1), Some(1));
        assert_eq!(m.plan(), vec![(20, false)]);
        // Sobrevive a una recarga de la configuración.
        m.apply_config(&Config::default());
        assert_eq!(m.monitor_of(1), Some(1));
    }

    #[test]
    fn moving_the_only_workspace_swaps() {
        let mut config = Config::default();
        config.workspaces.retain(|w| w.id == 1 || w.id == 6);
        let mut m = Model::default();
        m.set_monitors(2);
        m.apply_config(&config);
        m.move_workspace(0, 1);
        assert_eq!(m.active, [6, 1]);
    }

    #[test]
    fn scene_hides_everything_and_restores_layout() {
        let mut m = model();
        m.enter_scene("reunion", Some(1));
        assert_eq!(m.plan(), vec![(10, false), (20, false)]);
        apply(&mut m);
        m.add(30, 3, 0);
        assert_eq!(m.window(30).unwrap().space, Space::Scene("reunion".into()));
        assert_eq!(m.switch(2), None, "bloqueado durante la escena");
        assert!(!m.send(30, 1));
        assert!(m.exit_scene(false).is_empty());
        assert_eq!(m.plan(), vec![(10, true), (20, true), (30, false)]);
    }

    #[test]
    fn scene_close_on_exit_keeps_windows_visible() {
        let mut m = model();
        m.enter_scene("reunion", Some(1));
        apply(&mut m);
        m.add(30, 3, 1);
        assert_eq!(m.exit_scene(true), vec![30]);
        assert!(m.should_show(m.window(30).unwrap()));
    }

    #[test]
    fn saving_the_current_space_and_renaming_it() {
        let mut m = model();
        m.switch(2);
        apply(&mut m);
        m.adopt_into("nueva");
        assert_eq!(m.window(20).unwrap().space, Space::Scene("nueva".into()));
        assert_eq!(m.window(10).unwrap().space, Space::Ws(1), "lo oculto no entra");
        assert!(m.plan().is_empty(), "guardar no mueve ni oculta nada");
        m.rename_scene("nueva", "demo");
        assert_eq!(m.scene.as_ref().unwrap().name, "demo");
        assert!(m.plan().is_empty());
    }

    #[test]
    fn unplug_and_replug_monitor() {
        let mut m = model();
        m.set_monitors(1);
        assert_eq!(m.plan(), vec![(20, false)]);
        apply(&mut m);
        m.switch(6);
        assert_eq!(m.plan(), vec![(10, false), (20, true)]);
        apply(&mut m);
        m.set_monitors(2);
        assert_eq!(m.active, [1, 6]);
        assert_eq!(m.plan(), vec![(10, true)]);
    }

    #[test]
    fn gather_shows_everything() {
        let mut m = model();
        m.switch(2);
        apply(&mut m);
        m.gather(|_| 0);
        assert_eq!(m.plan(), vec![(10, true)]);
        assert!(m.windows.iter().all(|w| m.should_show(w)));
    }

    #[test]
    fn autosave_only_when_leaving_a_complete_session() {
        let mut config = Config::default();
        let mut m = model();
        m.enter_scene("reunion", None);
        assert_eq!(m.autosave(&config, None), None, "en modo completo se guarda a mano");
        config.mode = Mode::Dock;
        let save = Some("reunion".to_string());
        assert_eq!(m.autosave(&config, None), save);
        assert_eq!(m.autosave(&config, Some("otra")), save);
        assert_eq!(m.autosave(&config, Some("reunion")), None);
        m.set_incomplete("reunion", true);
        assert_eq!(m.autosave(&config, None), save, "a medias también se guarda");
        m.rename_scene("reunion", "demo");
        assert_eq!(m.incomplete, ["demo"]);
        m.set_incomplete("demo", false);
        config.scenes[0].name = "demo".into();
        config.scenes[0].keep = true;
        assert_eq!(m.autosave(&config, None), None, "las plantillas no se tocan");
        config.scenes[0].keep = false;
        config.scenes[0].close_on_exit = true;
        assert_eq!(m.autosave(&config, None), None);
        m.exit_scene(false);
        assert_eq!(m.autosave(&config, Some("demo")), None);
    }

    #[test]
    fn only_hidden_sessions_that_allow_it_can_sleep() {
        let mut config = Config::default();
        config.scenes.push(config.scenes[0].clone());
        config.scenes[1].name = "viva".into();
        config.scenes[1].keep_running = true;
        let mut m = model();
        // Escritorio (1), sesión que se congela (2 y 3) y sesión que no (4).
        m.add(1, 100, 0);
        m.enter_scene("reunion", None);
        m.add(2, 200, 0);
        m.add(3, 300, 0);
        let (idle, _) = m.processes_by_use(&config);
        assert!(idle.is_empty(), "lo que se ve no se congela");
        m.enter_scene("viva", None);
        m.add(4, 400, 0);
        // El proceso 300 tiene además una ventana en esta sesión: está en uso.
        m.add(5, 300, 0);
        m.exit_scene(false);
        let (idle, busy) = m.processes_by_use(&config);
        assert_eq!(idle, HashSet::from([200]));
        assert!([100, 300, 400].iter().all(|pid| busy.contains(pid)));
    }

    #[test]
    fn state_round_trips() {
        let mut m = model();
        m.enter_scene("reunion", None);
        m.set_incomplete("demo", true);
        m.icons_hidden = true;
        m.frozen = vec![(42, 133_000_000_000_000_000)];
        let before = Wallpaper {
            slideshow: None,
            images: vec![("pantalla".into(), r"C:\a.jpg".into())],
        };
        m.wallpaper_before = Some(before.clone());
        let text = toml::to_string(&m).unwrap();
        let back: Model = toml::from_str(&text).unwrap();
        assert_eq!(back.windows.len(), 2);
        assert_eq!(back.windows[1].space, Space::Ws(6));
        assert_eq!(back.scene.unwrap().name, "reunion");
    }

    #[test]
    fn translate_keeps_window_inside_target() {
        let full = (0, 0, 1920, 1040);
        let right = (1920, 0, 3200, 984);
        assert_eq!(translate(full, full, right), right);
        let moved = translate((960, 520, 1920, 1040), full, right);
        assert_eq!(moved, (2560, 492, 3200, 984));
        let outside = translate((-500, -500, 100, 100), full, right);
        assert!(outside.0 >= 1920 && outside.1 >= 0);
    }
}
