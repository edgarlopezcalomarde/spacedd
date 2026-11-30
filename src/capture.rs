//! Convierte lo que hay abierto en ventanas guardables: programa, argumentos,
//! posición, pestañas del navegador y carpetas del Explorador.

use crate::config::SavedWindow;
use crate::win;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::Win32::System::Com::{CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Shell::{IShellWindows, IWebBrowserApp, ShellWindows};
use windows::core::Interface;

/// Navegadores Chromium: comparten la interfaz que permite leer sus pestañas.
const BROWSERS: [&str; 5] = ["chrome.exe", "msedge.exe", "brave.exe", "vivaldi.exe", "opera.exe"];
/// Máximo que se espera a la barra de direcciones tras cambiar de pestaña, y cada cuánto se mira.
const TAB_SETTLE: Duration = Duration::from_millis(180);
const TAB_POLL: Duration = Duration::from_millis(10);

pub fn is_browser(exe: &str) -> bool {
    BROWSERS.contains(&exe)
}

#[derive(Clone)]
pub struct Live {
    pub title: String,
    pub window: SavedWindow,
}

#[derive(Default)]
pub struct Snapshot {
    pub windows: Vec<Live>,
    pub warnings: Vec<String>,
    /// Faltó leer algo: no debe sustituir a lo ya guardado.
    pub failed: bool,
}

/// Debe usarse desde un único hilo dedicado (COM multihilo).
pub struct Capturer {
    automation: Option<IUIAutomation>,
    only: Option<String>,
    /// Lista de pestañas ya localizada en cada ventana: buscarla es lo caro de cada revisión.
    strips: RefCell<HashMap<isize, IUIAutomationElement>>,
}

impl Capturer {
    pub fn new() -> Self {
        let automation = unsafe {
            // Si COM ya estaba iniciado, `CoCreateInstance` funciona igualmente.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()
        };
        Self {
            automation,
            only: std::env::var("SPACEDD_ONLY").ok(),
            strips: RefCell::default(),
        }
    }

    /// Ventanas visibles. Con `read_urls` recorre las pestañas para leer sus direcciones.
    pub fn snapshot(&self, read_urls: bool) -> Snapshot {
        let visible = win::list_windows().into_iter().filter(|&w| win::manageable(w));
        self.collect(visible, read_urls, false)
    }

    /// Lee, con sus pestañas, ventanas que están ocultas. Falla si alguna del navegador
    /// vuelve a mostrarse mientras tanto.
    pub fn hidden(&self, hwnds: &[isize]) -> Snapshot {
        let wanted = win::list_windows().into_iter().filter(|w| hwnds.contains(w));
        self.collect(wanted, true, true)
    }

    /// `windows` en el orden del sistema, de arriba abajo.
    fn collect(&self, windows: impl Iterator<Item = isize>, read_urls: bool, hidden: bool) -> Snapshot {
        let monitors = win::monitors();
        // Preguntar al Explorador cuesta: solo si hay alguna ventana suya.
        let mut folders = None;
        let mut out = Snapshot::default();
        // De abajo arriba: al reabrir, la de encima se lanza la última.
        for hwnd in windows.collect::<Vec<_>>().into_iter().rev() {
            let title = win::title(hwnd);
            if self.only.as_ref().is_some_and(|t| !title.contains(t)) {
                continue;
            }
            let pid = win::pid(hwnd);
            let exe = win::exe_name(pid);
            if exe.is_empty() || exe == "spacedd.exe" {
                continue;
            }
            // Las apps de la Store se alojan en un marco: el proceso real es el de su hijo.
            let app_pid = win::hosted_pid(hwnd).unwrap_or(pid);
            let path = match win::app_user_model_id(app_pid) {
                Some(id) => format!(r"shell:AppsFolder\{id}"),
                None => win::exe_path(app_pid),
            };
            if path.is_empty() {
                out.warnings
                    .push(format!("{exe}: no se puede saber cómo abrirlo (¿administrador?)"));
                continue;
            }
            let packaged = path.starts_with("shell:");
            let mut window = SavedWindow {
                path,
                exe: exe.clone(),
                ..win::placement(hwnd, &monitors)
            };
            if is_browser(&exe) {
                if is_private(&title) {
                    out.warnings.push("Las ventanas de incógnito no se guardan.".into());
                    continue;
                }
                match self.tabs(hwnd, read_urls, hidden) {
                    Some((count, urls)) => {
                        window.tabs = count;
                        window.urls = urls;
                    }
                    None => {
                        out.failed = true;
                        out.warnings.push(format!("No se pudieron leer las pestañas de «{title}»."));
                    }
                }
            } else if exe == "explorer.exe" {
                let folders = folders.get_or_insert_with(explorer_folders);
                let open: Vec<_> = folders.iter().filter(|f| f.0 == hwnd).collect();
                for (_, folder) in &open {
                    let window = SavedWindow {
                        args: format!("\"{folder}\""),
                        ..window.clone()
                    };
                    out.windows.push(Live {
                        title: title.clone(),
                        window,
                    });
                }
                if !open.is_empty() {
                    continue;
                }
            } else if !packaged {
                window.args = args_of(&win::command_line(app_pid));
            }
            out.windows.push(Live { title, window });
        }
        out
    }

    /// (número de pestañas, direcciones). Las direcciones solo si `read_urls`. Con
    /// `hidden`, la ventana debe seguir oculta y no puede quedarse con el teclado.
    fn tabs(&self, hwnd: isize, read_urls: bool, hidden: bool) -> Option<(u32, Vec<String>)> {
        let automation = self.automation.as_ref()?;
        unsafe {
            let window = || automation.ElementFromHandle(windows::Win32::Foundation::HWND(hwnd as _)).ok();
            let property = |id, value: VARIANT| automation.CreatePropertyCondition(id, &value).ok();
            let item = property(UIA_ControlTypePropertyId, VARIANT::from(UIA_TabItemControlTypeId.0))?;
            let items = |strip: &IUIAutomationElement| strip.FindAll(TreeScope_Descendants, &item).ok();
            // Una lista recordada que falla o se queda sin pestañas ya no sirve.
            let known = self.strips.borrow().get(&hwnd).and_then(items);
            let found = match known.filter(|f| f.Length().is_ok_and(|n| n > 0)) {
                Some(found) => found,
                None => {
                    // La primera lista de pestañas del árbol es la del navegador, no la de la página.
                    let strip = window()?
                        .FindFirst(
                            TreeScope_Descendants,
                            &property(UIA_ControlTypePropertyId, VARIANT::from(UIA_TabControlTypeId.0))?,
                        )
                        .ok()?;
                    let found = items(&strip)?;
                    self.strips.borrow_mut().insert(hwnd, strip);
                    found
                }
            };
            let count = found.Length().ok()?;
            if !read_urls {
                return Some((count.max(0) as u32, vec![]));
            }
            let address = window()?
                .FindFirst(
                    TreeScope_Descendants,
                    &property(UIA_ClassNamePropertyId, VARIANT::from("OmniboxViewViews"))?,
                )
                .ok()?;
            let value: IUIAutomationValuePattern = address.GetCurrentPatternAs(UIA_ValuePatternId).ok()?;
            let tabs: Vec<IUIAutomationSelectionItemPattern> = (0..count)
                .filter_map(|i| found.GetElement(i).ok()?.GetCurrentPatternAs(UIA_SelectionItemPatternId).ok())
                .collect();
            let original = tabs.iter().position(|t| t.CurrentIsSelected().is_ok_and(|s| s.as_bool()));
            let read = || value.CurrentValue().ok().map(|text| text.to_string());
            // La elegida ya está a la vista: se lee sin cambiar ni esperar.
            let first = read()?;
            let mut shown = first.clone();
            let mut urls = Vec::new();
            let mut failed = tabs.len() != count as usize;
            for (i, tab) in tabs.iter().enumerate() {
                // Quien la ha vuelto a mostrar puede estar usándola.
                if hidden && win::visible(hwnd) {
                    failed = true;
                    break;
                }
                let front = win::foreground();
                let text = if original == Some(i) {
                    Some(first.clone())
                } else if tab.Select().is_ok() {
                    settled(&shown, read).inspect(|text| shown.clone_from(text))
                } else {
                    None
                };
                if hidden && front != hwnd && win::foreground() == hwnd {
                    win::force_focus(front);
                }
                match text {
                    Some(text) => urls.extend(normalize_url(&text)),
                    None => failed = true,
                }
            }
            if let Some(i) = original {
                let _ = tabs[i].Select();
            }
            (!failed).then_some((count.max(0) as u32, urls))
        }
    }
}

/// Dirección de la pestaña recién elegida, en cuanto la barra deja de mostrar `previous`
/// y repite la nueva en dos lecturas. Si está vacía o no cambia (dos pestañas iguales),
/// se espera todo `TAB_SETTLE`.
fn settled(previous: &str, mut read: impl FnMut() -> Option<String>) -> Option<String> {
    let deadline = Instant::now() + TAB_SETTLE;
    let mut last = None;
    loop {
        std::thread::sleep(TAB_POLL);
        let text = read()?;
        let changed = !text.is_empty() && text != previous && last.as_ref() == Some(&text);
        if changed || Instant::now() >= deadline {
            return Some(text);
        }
        last = Some(text);
    }
}

fn is_private(title: &str) -> bool {
    ["Incógnito", "Incognito", "InPrivate", "(Privado)"]
        .iter()
        .any(|mark| title.contains(mark))
}

/// (ventana, carpeta) de cada pestaña abierta del Explorador.
fn explorer_folders() -> Vec<(isize, String)> {
    let mut out = Vec::new();
    unsafe {
        let Ok(shell) = CoCreateInstance::<_, IShellWindows>(&ShellWindows, None, CLSCTX_ALL) else {
            return out;
        };
        for i in 0..shell.Count().unwrap_or(0) {
            let Ok(item) = shell.Item(&VARIANT::from(i)) else { continue };
            let Ok(browser) = item.cast::<IWebBrowserApp>() else {
                continue;
            };
            let (Ok(hwnd), Ok(url)) = (browser.HWND(), browser.LocationURL()) else {
                continue;
            };
            if let Some(path) = file_url_to_path(&url.to_string()) {
                out.push((hwnd.0, path));
            }
        }
    }
    out
}

fn file_url_to_path(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file:")?.strip_prefix("//")?;
    let mut bytes = Vec::new();
    let mut input = rest.bytes();
    while let Some(b) = input.next() {
        if b == b'%' {
            let hex = [input.next()?, input.next()?];
            bytes.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            bytes.push(b);
        }
    }
    let decoded = String::from_utf8(bytes).ok()?.replace('/', "\\");
    // `file:///C:/x` es una unidad local; `file://servidor/x`, un recurso de red.
    Some(match decoded.strip_prefix('\\') {
        Some(local) => local.into(),
        None => format!(r"\\{decoded}"),
    })
}

/// La barra de direcciones oculta el esquema y puede estar vacía en páginas nuevas.
fn normalize_url(text: &str) -> Option<String> {
    let text = text.trim().replace(' ', "%20").replace('"', "%22");
    if text.is_empty() || text.starts_with('-') || text.chars().any(char::is_whitespace) {
        return None;
    }
    let has_scheme = text.contains("://")
        || ["about:", "data:", "chrome:", "edge:", "brave:", "file:", "view-source:"]
            .iter()
            .any(|s| text.starts_with(s));
    if has_scheme {
        return Some(text);
    }
    let host = text.split(['/', '?', '#']).next().unwrap_or("");
    let name = host.split(':').next().unwrap_or("");
    if name == "localhost" || name.parse::<std::net::Ipv4Addr>().is_ok() {
        Some(format!("http://{text}"))
    } else {
        name.contains('.').then(|| format!("https://{text}"))
    }
}

/// Argumentos de una línea de órdenes, sin el ejecutable.
fn args_of(line: &str) -> String {
    let line = line.trim_start();
    let end = if let Some(quoted) = line.strip_prefix('"') {
        quoted.find('"').map(|i| i + 2)
    } else {
        // Sin comillas, la ruta puede llevar espacios: se corta tras `.exe`.
        let lower = line.to_ascii_lowercase();
        lower
            .match_indices(".exe")
            .map(|(i, _)| i + 4)
            .find(|&i| lower[i..].chars().next().is_none_or(|c| c == ' '))
    };
    let end = end.or_else(|| line.find(' ')).unwrap_or(line.len());
    line[end..].trim().into()
}

/// ¿Coincide lo abierto con lo guardado? Compara programas, posiciones y número de pestañas.
pub fn up_to_date(saved: &[SavedWindow], live: &[Live]) -> bool {
    const SLACK: i32 = 24;
    let mut unused: Vec<&SavedWindow> = live.iter().map(|l| &l.window).collect();
    saved.len() == unused.len()
        && saved.iter().all(|s| {
            let found = unused.iter().position(|w| {
                w.exe == s.exe
                    && w.monitor == s.monitor
                    && w.maximized == s.maximized
                    && w.tabs == s.tabs
                    && (s.maximized || w.rect.iter().zip(s.rect).all(|(a, b)| (a - b).abs() <= SLACK))
            });
            found.map(|i| unused.swap_remove(i)).is_some()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(
            normalize_url("iana.org/domains?x=1").as_deref(),
            Some("https://iana.org/domains?x=1")
        );
        assert_eq!(normalize_url("localhost:3000/a").as_deref(), Some("http://localhost:3000/a"));
        assert_eq!(normalize_url("http://x.test/a b").as_deref(), Some("http://x.test/a%20b"));
        assert_eq!(normalize_url("about:blank").as_deref(), Some("about:blank"));
        for nothing in ["", "buscar", "--flag.exe"] {
            assert_eq!(normalize_url(nothing), None, "{nothing}");
        }
    }

    #[test]
    fn waits_for_the_address() {
        let run = |values: &[&str]| {
            let mut reads = 0;
            let start = Instant::now();
            let text = settled("a", || {
                reads += 1;
                Some(values[(reads - 1).min(values.len() - 1)].to_string())
            });
            (text.unwrap(), start.elapsed() >= TAB_SETTLE)
        };
        // Un valor de paso no vale: tiene que repetirse.
        assert_eq!(run(&["a", "medio", "b", "b"]), ("b".into(), false));
        assert_eq!(run(&["a"]), ("a".into(), true));
        assert_eq!(run(&[""]), (String::new(), true));
        assert_eq!(settled("a", || None), None);
    }

    #[test]
    fn command_lines() {
        assert_eq!(args_of(r#""C:\Program Files\A\a.exe" --x "y z""#), r#"--x "y z""#);
        assert_eq!(args_of(r"C:\Program Files\A\a.EXE file.txt"), "file.txt");
        assert_eq!(args_of("a.exe"), "");
        assert_eq!(args_of("tool -v"), "-v");
    }

    #[test]
    fn explorer_urls() {
        assert_eq!(
            file_url_to_path("file:///C:/Mis%20cosas/a%C3%B1o").as_deref(),
            Some(r"C:\Mis cosas\año")
        );
        assert_eq!(file_url_to_path("file://srv/share").as_deref(), Some(r"\\srv\share"));
        assert_eq!(file_url_to_path(""), None);
    }

    /// Medición manual con ventanas de prueba abiertas:
    /// `$env:SPACEDD_ONLY='spacedd-test'; cargo test --release timing -- --ignored --nocapture`
    #[test]
    #[ignore = "necesita ventanas de prueba abiertas"]
    fn timing() {
        let capturer = Capturer::new();
        assert!(capturer.only.is_some(), "define SPACEDD_ONLY para no tocar otras ventanas");
        capturer.snapshot(false);
        let start = std::time::Instant::now();
        for _ in 0..20 {
            capturer.snapshot(false);
        }
        println!("revisión: {:?}", start.elapsed() / 20);
        let start = std::time::Instant::now();
        let snapshot = capturer.snapshot(true);
        println!("guardado: {:?}", start.elapsed());
        for live in &snapshot.windows {
            println!("pestañas: {}", live.window.tabs);
            live.window.urls.iter().for_each(|url| println!("url {url}"));
        }
        assert!(!snapshot.windows.is_empty() && !snapshot.failed, "{:?}", snapshot.warnings);
    }

    #[test]
    fn detects_changes() {
        let a = SavedWindow {
            exe: "a.exe".into(),
            monitor: 1,
            rect: [0, 0, 800, 600],
            tabs: 2,
            ..SavedWindow::default()
        };
        let live = |w: &SavedWindow| Live {
            title: String::new(),
            window: w.clone(),
        };
        let near = SavedWindow {
            rect: [10, 0, 800, 600],
            ..a.clone()
        };
        assert!(up_to_date(std::slice::from_ref(&a), &[live(&near)]));
        let more_tabs = SavedWindow { tabs: 3, ..a.clone() };
        assert!(!up_to_date(std::slice::from_ref(&a), &[live(&more_tabs)]));
        assert!(!up_to_date(std::slice::from_ref(&a), &[live(&a), live(&a)]));
    }
}
