//! Guarda la sesión que se acaba de dejar, en un proceso aparte y sin interfaz: sus
//! ventanas ya están ocultas, así que el cambio es inmediato y no se ve pasar nada.

use crate::capture::Capturer;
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
    // Sin ventanas se conserva lo que hubiera guardado.
    if snapshot.windows.is_empty() {
        return Ok(());
    }
    // Se lee justo antes de escribir, para no pisar cambios hechos mientras tanto.
    let mut config = config::load()?;
    let Some(scene) = config.scenes.iter_mut().find(|s| s.name == name) else {
        return Ok(());
    };
    scene.replace_windows(snapshot.windows.into_iter().map(|l| l.window).collect());
    config::save(&config)?;
    daemon::send("reload");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_saves_what_was_left() {
        let mut model = Model::default();
        model.set_monitors(1);
        model.enter_scene("a", None);
        model.add(1, 10, 0);
        assert_eq!(left_behind(&model, "a"), None);
        model.enter_scene("b", None);
        model.add(2, 20, 0);
        assert_eq!(left_behind(&model, "a"), Some(vec![(1, 10)]));
    }
}
