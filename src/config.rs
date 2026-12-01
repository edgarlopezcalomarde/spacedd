//! Configuración (`config.toml`), atajos y órdenes.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const MOD_ALT: u32 = 1;
const MOD_CONTROL: u32 = 2;
const MOD_SHIFT: u32 = 4;
const MOD_WIN: u32 = 8;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    #[serde(skip_serializing_if = "Mode::is_full")]
    pub mode: Mode,
    /// Transiciones de la interfaz, aunque Windows tenga las suyas desactivadas.
    #[serde(skip_serializing_if = "Clone::clone")]
    pub animations: bool,
    #[serde(skip_serializing_if = "DockSize::is_default")]
    pub dock_size: DockSize,
    pub hotkeys: Hotkeys,
    /// Sin uso desde que se quitaron los espacios numerados; se admite para no invalidar
    /// configuraciones que aún los tienen.
    #[serde(skip_serializing)]
    pub workspaces: Vec<toml::Value>,
    pub scenes: Vec<Scene>,
}

/// Cómo se presenta la interfaz de sesiones.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum DockSize {
    Mini,
    #[default]
    Pequeno,
    Mediano,
    Grande,
}

impl DockSize {
    /// Proporción respecto al diseño original.
    pub fn scale(self) -> f32 {
        match self {
            DockSize::Mini => 0.6,
            DockSize::Pequeno => 0.72,
            DockSize::Mediano => 0.86,
            DockSize::Grande => 1.0,
        }
    }

    fn is_default(&self) -> bool {
        *self == DockSize::default()
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Panel central con búsqueda y edición; se guarda a mano.
    #[default]
    Completo,
    /// Iconos a la derecha; cada sesión se guarda al salir de ella.
    Dock,
}

impl Mode {
    fn is_full(&self) -> bool {
        *self == Mode::Completo
    }
}

/// `#rrggbb` a componentes.
pub fn parse_color(text: &str) -> Option<[u8; 3]> {
    let hex = text
        .strip_prefix('#')
        .filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let part = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Scene {
    pub name: String,
    pub hotkey: String,
    /// 0 = pantalla donde está el ratón.
    pub monitor: u8,
    pub urls: Vec<String>,
    pub browser: String,
    pub browser_args: String,
    pub close_on_exit: bool,
    /// Color de su marca (`#rrggbb`); vacío = neutro.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub color: String,
    /// Vacío = inicial del nombre, `liso` = solo color, o el nombre de un icono.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// Ruta de una imagen que sustituye al icono.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub image: String,
    /// En modo dock no se guarda al salir: queda como plantilla.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub keep: bool,
    /// Fondo mientras está activa: ruta de una imagen o color `#rrggbb`; vacío = el de siempre.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub wallpaper: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hide_icons: bool,
    /// Sus programas siguen funcionando al salir; si no, se congelan.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub keep_running: bool,
    pub apps: Vec<App>,
    /// Ventanas capturadas con «Guardar sesión»: vuelven a su pantalla y posición.
    pub windows: Vec<SavedWindow>,
    /// Identidad estable mientras se edita, para detectar cambios de nombre.
    #[serde(skip)]
    pub key: u64,
}

impl Scene {
    /// Lo capturado sustituye a lo que se abriera antes.
    pub fn replace_windows(&mut self, windows: Vec<SavedWindow>) {
        self.windows = windows;
        self.apps.clear();
        self.urls.clear();
    }

    pub fn same_content(&self, other: &Scene) -> bool {
        (&self.windows, &self.apps, &self.urls) == (&other.windows, &other.apps, &other.urls)
    }

    pub fn copy_content(&mut self, other: &Scene) {
        self.windows.clone_from(&other.windows);
        self.apps.clone_from(&other.apps);
        self.urls.clone_from(&other.urls);
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default, deny_unknown_fields)]
pub struct SavedWindow {
    /// Ejecutable o `shell:AppsFolder\\<id>` para apps de la Store.
    pub path: String,
    /// Nombre del proceso de la ventana, para reconocerla al abrirse.
    pub exe: String,
    pub args: String,
    pub urls: Vec<String>,
    pub tabs: u32,
    pub monitor: u8,
    pub maximized: bool,
    /// Izquierda, arriba, derecha y abajo respecto al área de trabajo.
    pub rect: [i32; 4],
    /// Tamaño del área de trabajo cuando se guardó.
    pub area: [i32; 2],
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default, deny_unknown_fields)]
pub struct App {
    pub path: String,
    pub args: String,
}

/// Sin `deny_unknown_fields`: las configuraciones antiguas traen atajos de funciones que
/// ya no existen.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Hotkeys {
    pub restore: String,
    pub overlay: String,
    pub save: String,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            restore: "Ctrl+Alt+Shift+R".into(),
            overlay: "Alt+Shift+Space".into(),
            save: "Alt+Shift+S".into(),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mode: Mode::default(),
            animations: true,
            dock_size: DockSize::default(),
            hotkeys: Hotkeys::default(),
            workspaces: Vec::new(),
            scenes: vec![Scene {
                name: "reunion".into(),
                hotkey: "Alt+Shift+F1".into(),
                urls: vec!["https://www.google.com".into()],
                browser: "chrome.exe".into(),
                ..Scene::default()
            }],
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Entra en una sesión o, si ya está activa, sale de ella.
    Scene(String),
    Open(String),
    Leave,
    /// Pasa una ventana a una sesión, o al escritorio.
    Assign(isize, Option<String>),
    /// Pide a una ventana que se cierre.
    Close(isize),
    /// Aviso en la bandeja, de parte de otro proceso de spacedd.
    Notice(String),
    /// Las ventanas visibles pasan a ser las de la sesión.
    Adopt(String),
    Rename(String, String),
    Overlay,
    SaveSession,
    Restore,
    Reload,
    Quit,
}

pub fn parse_command(text: &str) -> Option<Action> {
    let (cmd, rest) = text.trim().split_once(' ').unwrap_or((text.trim(), ""));
    let rest = rest.trim();
    Some(match cmd {
        "session" | "scene" if !rest.is_empty() => Action::Scene(rest.into()),
        "open" if !rest.is_empty() => Action::Open(rest.into()),
        "leave" if rest.is_empty() => Action::Leave,
        "assign" => {
            let (window, session) = rest.split_once(' ').unwrap_or((rest, ""));
            let session = Some(session.trim()).filter(|s| !s.is_empty());
            Action::Assign(window.parse().ok()?, session.map(Into::into))
        }
        "close" => Action::Close(rest.parse().ok()?),
        "notice" if !rest.is_empty() => Action::Notice(rest.into()),
        "adopt" if !rest.is_empty() => Action::Adopt(rest.into()),
        "rename" => {
            let (old, new) = rest.split_once('\t')?;
            Action::Rename(old.into(), new.into())
        }
        "save" if rest.is_empty() => Action::SaveSession,
        "restore" if rest.is_empty() => Action::Restore,
        "reload" if rest.is_empty() => Action::Reload,
        "quit" if rest.is_empty() => Action::Quit,
        _ => return None,
    })
}

/// Devuelve (modificadores, código de tecla virtual) para `RegisterHotKey`.
pub fn parse_hotkey(text: &str) -> Result<(u32, u32), String> {
    let mut mods = 0;
    let mut key = None;
    for part in text.split('+').map(|p| p.trim().to_ascii_uppercase()) {
        let m = match part.as_str() {
            "ALT" => MOD_ALT,
            "CTRL" | "CONTROL" => MOD_CONTROL,
            "SHIFT" => MOD_SHIFT,
            "WIN" => MOD_WIN,
            _ => 0,
        };
        if m != 0 {
            mods |= m;
        } else if key
            .replace(key_code(&part).ok_or_else(|| format!("tecla desconocida en «{text}»"))?)
            .is_some()
        {
            return Err(format!("«{text}» tiene más de una tecla"));
        }
    }
    match key {
        Some(k) if mods != 0 => Ok((mods, k)),
        _ => Err(format!("«{text}» necesita al menos un modificador y una tecla")),
    }
}

fn key_code(name: &str) -> Option<u32> {
    if let [c] = name.as_bytes() {
        return c.is_ascii_alphanumeric().then_some(u32::from(*c));
    }
    if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=24).contains(&n).then(|| 0x70 + n - 1);
    }
    Some(match name {
        "LEFT" => 0x25,
        "UP" => 0x26,
        "RIGHT" => 0x27,
        "DOWN" => 0x28,
        "SPACE" => 0x20,
        "TAB" => 0x09,
        "HOME" => 0x24,
        "END" => 0x23,
        "PAGEUP" => 0x21,
        "PAGEDOWN" => 0x22,
        "INSERT" => 0x2D,
        "DELETE" => 0x2E,
        _ => return None,
    })
}

pub struct Binding {
    pub mods: u32,
    pub key: u32,
    pub text: String,
    pub action: Action,
}

impl Config {
    /// Todos los atajos activos; un campo vacío desactiva el atajo.
    pub fn bindings(&self) -> Result<Vec<Binding>, String> {
        let h = &self.hotkeys;
        let mut wanted = Vec::new();
        wanted.extend([
            (h.restore.clone(), Action::Restore),
            (h.overlay.clone(), Action::Overlay),
            (h.save.clone(), Action::SaveSession),
        ]);
        wanted.extend(self.scenes.iter().map(|s| (s.hotkey.clone(), Action::Scene(s.name.clone()))));

        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for (text, action) in wanted {
            if text.trim().is_empty() {
                continue;
            }
            let (mods, key) = parse_hotkey(&text)?;
            if !seen.insert((mods, key)) {
                return Err(format!("el atajo «{text}» está repetido"));
            }
            out.push(Binding { mods, key, text, action });
        }
        Ok(out)
    }

    pub fn validate(&self) -> Result<(), String> {
        let mut names = HashSet::new();
        for s in &self.scenes {
            if s.name.is_empty() || s.name != s.name.trim() || s.name.contains(char::is_control) || !names.insert(&s.name) {
                return Err(format!(
                    "nombre de sesión vacío, repetido o con espacios sobrantes: «{}»",
                    s.name
                ));
            }
            if !s.color.is_empty() && parse_color(&s.color).is_none() {
                return Err(format!("sesión {}: color no válido «{}»", s.name, s.color));
            }
            if s.wallpaper.starts_with('#') && parse_color(&s.wallpaper).is_none() {
                return Err(format!("sesión {}: color de fondo no válido «{}»", s.name, s.wallpaper));
            }
            if s.monitor > 2 {
                return Err(format!("sesión {}: la pantalla debe ser 0, 1 o 2", s.name));
            }
            // Las URLs van en la línea de órdenes del navegador: no pueden colar argumentos.
            let bad = |u: &&String| u.is_empty() || u.starts_with('-') || u.contains(|c: char| c.is_whitespace() || c == '"');
            if let Some(url) = s.urls.iter().chain(s.windows.iter().flat_map(|w| &w.urls)).find(bad) {
                return Err(format!("sesión {}: dirección no válida «{url}»", s.name));
            }
            if !s.urls.is_empty() && s.browser.trim().is_empty() {
                return Err(format!("sesión {}: indica el navegador", s.name));
            }
            if s.apps.iter().any(|a| a.path.trim().is_empty()) {
                return Err(format!("sesión {}: hay una app sin ruta", s.name));
            }
            if s.windows
                .iter()
                .any(|w| w.path.trim().is_empty() || !(1..=2).contains(&w.monitor))
            {
                return Err(format!("sesión {}: hay una ventana guardada incompleta", s.name));
            }
        }
        self.bindings().map(|_| ())
    }
}

/// `%APPDATA%\spacedd`, o `SPACEDD_DIR` para pruebas.
pub fn dir() -> PathBuf {
    std::env::var_os("SPACEDD_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("spacedd"))
}

fn path() -> PathBuf {
    dir().join("config.toml")
}

pub fn write_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    write_atomic_bytes(path, content.as_bytes())
}

pub fn write_atomic_bytes(path: &Path, content: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Por proceso: la interfaz y el guardado automático pueden escribir a la vez.
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&tmp, content)?;
    std::fs::rename(tmp, path)
}

/// Lee la configuración; si no existe, crea la predeterminada.
pub fn load() -> Result<Config, String> {
    match std::fs::read_to_string(path()) {
        Ok(text) => {
            let config: Config = toml::from_str(&text).map_err(|e| e.to_string())?;
            config.validate()?;
            Ok(config)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let config = Config::default();
            save(&config)?;
            Ok(config)
        }
        Err(e) => Err(e.to_string()),
    }
}

pub fn save(config: &Config) -> Result<(), String> {
    config.validate()?;
    let text = toml::to_string_pretty(config).map_err(|e| e.to_string())?;
    write_atomic(&path(), &text).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_valid_and_round_trips() {
        let c = Config::default();
        c.validate().unwrap();
        let text = toml::to_string_pretty(&c).unwrap();
        assert_eq!(toml::from_str::<Config>(&text).unwrap(), c);
    }

    #[test]
    fn session_appearance_and_mode() {
        assert_eq!(parse_color("#4cc2a0"), Some([0x4c, 0xc2, 0xa0]));
        for bad in ["", "4cc2a0", "#4cc2a", "#+1+1+1", "#ñññ"] {
            assert_eq!(parse_color(bad), None, "{bad}");
        }
        let mut c = Config::default();
        // Sin usar lo nuevo, el archivo no cambia.
        let plain = toml::to_string_pretty(&c).unwrap();
        for key in [
            "mode =",
            "animations =",
            "dock_size =",
            "color =",
            "icon =",
            "image =",
            "keep =",
            "wallpaper =",
            "hide_icons =",
            "keep_running =",
        ] {
            assert!(!plain.contains(key), "{key}");
        }
        assert!(c.animations);
        c.animations = false;
        assert_eq!(c.dock_size, DockSize::Pequeno);
        c.dock_size = DockSize::Mini;
        c.mode = Mode::Dock;
        c.scenes[0].color = "#112233".into();
        c.scenes[0].keep = true;
        c.scenes[0].wallpaper = r"C:\fondos\a.jpg".into();
        c.scenes[0].hide_icons = true;
        c.scenes[0].keep_running = true;
        c.validate().unwrap();
        assert_eq!(toml::from_str::<Config>(&toml::to_string_pretty(&c).unwrap()).unwrap(), c);
        c.scenes[0].color = "rojo".into();
        assert!(c.validate().is_err());
        c.scenes[0].color.clear();
        c.scenes[0].wallpaper = "#1f3a5f".into();
        c.validate().unwrap();
        c.scenes[0].wallpaper = "#1f3".into();
        assert!(c.validate().is_err());
        assert_eq!(parse_command("notice a b"), Some(Action::Notice("a b".into())));
    }

    #[test]
    fn accepts_settings_of_removed_features() {
        let old = "[hotkeys]\nwidget = \"Alt+Shift+W\"\nswitch = \"Alt\"\nsend = \"Alt+Shift\"\n\
                   [[workspaces]]\nid = 1\nname = \"1\"\nmonitor = 1\n";
        let old: Config = toml::from_str(old).unwrap();
        old.validate().unwrap();
        assert!(old.bindings().unwrap().iter().all(|b| !b.text.starts_with("Alt+1")));
        let text = toml::to_string_pretty(&old).unwrap();
        for gone in ["widget", "switch", "workspaces"] {
            assert!(!text.contains(gone), "{gone}");
        }
        for command in ["widget", "switch 1", "send 2", "move left"] {
            assert_eq!(parse_command(command), None, "{command}");
        }
    }

    #[test]
    fn hotkeys() {
        assert_eq!(parse_hotkey("Alt+1"), Ok((MOD_ALT, 0x31)));
        assert_eq!(
            parse_hotkey("ctrl + alt+shift+r"),
            Ok((MOD_ALT | MOD_CONTROL | MOD_SHIFT, 0x52))
        );
        assert_eq!(parse_hotkey("Alt+Shift+F1"), Ok((MOD_ALT | MOD_SHIFT, 0x70)));
        for bad in ["A", "Alt", "Alt+A+B", "Alt+F25", "Alt+nada"] {
            assert!(parse_hotkey(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn rejects_dangerous_or_broken_config() {
        let mut c = Config::default();
        c.scenes[0].urls = vec!["--load-extension=x".into()];
        assert!(c.validate().is_err());
        let mut c = Config::default();
        c.scenes[0].hotkey = "Alt+Shift+Space".into();
        assert!(c.validate().is_err(), "atajo repetido");
        let mut c = Config::default();
        c.scenes[0].windows = vec![SavedWindow {
            path: "chrome.exe".into(),
            monitor: 1,
            urls: vec!["a b".into()],
            ..SavedWindow::default()
        }];
        assert!(c.validate().is_err());
    }

    #[test]
    fn commands() {
        assert_eq!(
            parse_command("scene demo cliente"),
            Some(Action::Scene("demo cliente".into()))
        );
        assert_eq!(parse_command("quit now"), None);
        assert_eq!(parse_command("assign 12"), Some(Action::Assign(12, None)));
        assert_eq!(
            parse_command("assign 12 mi sesión"),
            Some(Action::Assign(12, Some("mi sesión".into())))
        );
        assert_eq!(parse_command("assign x"), None);
        assert_eq!(parse_command("close 12"), Some(Action::Close(12)));
        assert_eq!(parse_command("close x"), None);
        assert_eq!(
            parse_command("rename a b\tc d"),
            Some(Action::Rename("a b".into(), "c d".into()))
        );
    }
}
