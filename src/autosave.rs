//! Guarda la sesión que se acaba de dejar, en un proceso aparte y sin interfaz: sus
//! ventanas ya están ocultas, así que el cambio es inmediato y no se ve pasar nada.

use crate::capture::Capturer;
use crate::config::{SavedWindow, Scene};
use crate::model::{Model, Space};
use crate::win::{self, wide};
use crate::{config, daemon};
use windows_sys::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};

/// Ventanas de una sesión que no está a la vista. `None` si se ha vuelto a ella.
fn left_behind(model: &Model, name: &str) -> Option<Vec<(isize, u32)>> {
    if model.scene.as_ref().is_some_and(|a| a.name == name) {
        return None;
    }
    let space = Space::Scene(name.into());
    let windows = model.windows.iter().filter(|w| w.space == space);
    Some(windows.map(|w| (w.hwnd, w.pid)).collect())
}

/// Lo leído, más lo guardado que no llegó a abrirse: de cada programa quedan al menos
/// tantas ventanas como había.
fn keep_missing(saved: &[SavedWindow], mut read: Vec<SavedWindow>) -> Vec<SavedWindow> {
    let mut unmatched: Vec<String> = read.iter().map(|w| w.exe.clone()).collect();
    for old in saved {
        match unmatched.iter().position(|exe| *exe == old.exe) {
            Some(i) => {
                unmatched.swap_remove(i);
            }
            None => read.push(old.clone()),
        }
    }
    read
}

/// ¿Se puede dar por vacía una sesión sin ventanas? Solo si estuvo abierta entera: las
/// has cerrado tú. Una hecha a mano (apps y direcciones) se deja como está.
fn closed_by_user(model: &Model, scene: &Scene) -> bool {
    let name = &scene.name;
    model.live.contains(name) && !model.incomplete.contains(name) && !scene.windows.is_empty()
}

pub fn run(name: &str) -> Result<(), String> {
    let mutex = wide(&win::instance(r"Local\spacedd-autosave"));
    unsafe {
        // Sin esto, las posiciones saldrían escaladas.
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Uno cada vez: dos recorriendo las mismas pestañas las leerían cruzadas. El
        // sistema lo suelta al terminar el proceso.
        WaitForSingleObject(CreateMutexW(std::ptr::null(), 0, mutex.as_ptr()), 60_000);
    }
    let current = || left_behind(&daemon::load_state().unwrap_or_default(), name);
    let Some(mut windows) = current() else { return Ok(()) };
    windows.retain(|&(hwnd, pid)| win::exists(hwnd, pid));
    let hwnds: Vec<isize> = windows.iter().map(|w| w.0).collect();
    let snapshot = Capturer::new().hidden(&hwnds);
    // Si se ha vuelto a ella mientras tanto, ya se guardará al salir otra vez.
    if current().is_none() {
        return Ok(());
    }
    if snapshot.failed {
        let warnings = snapshot.warnings.join(" ");
        daemon::send(&format!("notice «{name}» no se ha guardado. {warnings}"));
        return Err(warnings);
    }
    // Se lee justo antes de escribir, para no pisar cambios hechos mientras tanto.
    let mut config = config::load()?;
    let Some(scene) = config.scenes.iter_mut().find(|s| s.name == name) else {
        return Ok(());
    };
    let state = daemon::load_state().unwrap_or_default();
    // Si no se ha podido leer ninguna, se conserva lo guardado salvo que ya no existan.
    if snapshot.windows.is_empty() && !(hwnds.is_empty() && closed_by_user(&state, scene)) {
        return Ok(());
    }
    let mut windows: Vec<SavedWindow> = snapshot.windows.into_iter().map(|l| l.window).collect();
    if state.incomplete.iter().any(|n| n == name) {
        // Una sesión hecha a mano (apps y direcciones) se deja como está.
        if scene.windows.is_empty() && !(scene.apps.is_empty() && scene.urls.is_empty()) {
            return Ok(());
        }
        windows = keep_missing(&scene.windows, windows);
    }
    scene.replace_windows(windows);
    config::save(&config)?;
    daemon::send("reload");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_what_did_not_open() {
        let window = |exe: &str, x: i32| SavedWindow {
            exe: exe.into(),
            rect: [x, 0, 0, 0],
            ..SavedWindow::default()
        };
        let saved = [window("term", 1), window("term", 2), window("web", 3)];
        let merged = keep_missing(&saved, vec![window("term", 9), window("notas", 4)]);
        let places: Vec<i32> = merged.iter().map(|w| w.rect[0]).collect();
        // Lo leído manda; de lo guardado se añaden la segunda terminal y el navegador.
        assert_eq!(places, [9, 4, 2, 3]);
        assert_eq!(keep_missing(&[], vec![window("web", 1)]).len(), 1);
    }

    #[test]
    fn empties_only_what_you_closed() {
        let mut scene = Scene {
            name: "a".into(),
            windows: vec![SavedWindow::default()],
            ..Scene::default()
        };
        let mut model = Model::default();
        assert!(!closed_by_user(&model, &scene), "tras reiniciar el equipo se conserva");
        model.live.push("a".into());
        assert!(closed_by_user(&model, &scene));
        model.set_incomplete("a", true);
        assert!(!closed_by_user(&model, &scene), "algo no llegó a abrirse");
        model.set_incomplete("a", false);
        scene.windows.clear();
        assert!(!closed_by_user(&model, &scene), "una hecha a mano no se toca");
    }

    #[test]
    fn only_saves_what_was_left() {
        let mut model = Model::default();
        model.set_monitors(1);
        model.enter_scene("a", None);
        model.add(1, 10);
        assert_eq!(left_behind(&model, "a"), None);
        model.enter_scene("b", None);
        model.add(2, 20);
        assert_eq!(left_behind(&model, "a"), Some(vec![(1, 10)]));
    }
}
