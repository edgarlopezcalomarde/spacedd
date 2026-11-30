//! Fondo de pantalla e iconos del escritorio.

use crate::model::Wallpaper;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows::Win32::UI::Shell::{
    DSS_SLIDESHOW, DesktopWallpaper, IDesktopWallpaper, IShellItem, IShellItemArray, SHCreateItemFromParsingName,
    SHCreateShellItemArrayFromShellItem, SIGDN_FILESYSPATH,
};
use windows::core::{HSTRING, PCWSTR, PWSTR, Result};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, IsWindowVisible, SW_HIDE, SW_SHOWNA, ShowWindowAsync};

fn api() -> Result<IDesktopWallpaper> {
    unsafe {
        // El daemon ya lo tiene iniciado; la orden `restore` sin daemon, no.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)
    }
}

/// Copia un texto devuelto por COM y libera el original.
fn take(text: PWSTR) -> String {
    unsafe {
        let copy = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0 as _));
        copy
    }
}

/// Lo que hay puesto ahora, para poder devolverlo.
pub fn current() -> Result<Wallpaper> {
    let api = api()?;
    unsafe {
        let mut wallpaper = Wallpaper::default();
        if api.GetStatus()?.0 & DSS_SLIDESHOW.0 != 0 {
            let folder = api.GetSlideshow()?.GetItemAt(0)?;
            wallpaper.slideshow = Some(take(folder.GetDisplayName(SIGDN_FILESYSPATH)?));
        }
        for i in 0..api.GetMonitorDevicePathCount()? {
            let monitor = take(api.GetMonitorDevicePathAt(i)?);
            // Las pantallas desconectadas siguen en la lista y no responden.
            if let Ok(image) = api.GetWallpaper(&HSTRING::from(&monitor)) {
                wallpaper.images.push((monitor, take(image)));
            }
        }
        Ok(wallpaper)
    }
}

/// Imagen de un solo color y del tamaño dado, para usarla de fondo como cualquier otra.
/// Basta un bit por punto, y se reutiliza si ya existe.
pub fn solid(folder: &Path, [r, g, b]: [u8; 3], (width, height): (u32, u32)) -> std::io::Result<PathBuf> {
    let path = folder.join(format!("color-{r:02x}{g:02x}{b:02x}-{width}x{height}.bmp"));
    if !path.is_file() {
        // Cada fila ocupa múltiplos de 4 bytes; los puntos empiezan en el byte 62.
        let pixels = width.div_ceil(32) * 4 * height;
        let mut file = b"BM".to_vec();
        for value in [62 + pixels, 0, 62, 40, width, height] {
            file.extend(value.to_le_bytes());
        }
        // Un plano, un bit.
        file.extend([1, 0, 1, 0]);
        for value in [0, pixels, 0, 0, 2, 0] {
            file.extend(value.to_le_bytes());
        }
        file.extend([b, g, r, 0, b, g, r, 0]);
        file.resize((62 + pixels) as usize, 0);
        crate::config::write_atomic_bytes(&path, &file)?;
    }
    Ok(path)
}

/// Pone una imagen en todas las pantallas.
pub fn set(path: &str) -> Result<()> {
    if !std::path::Path::new(path).is_file() {
        return Err(windows::core::Error::from_hresult(windows::Win32::Foundation::E_INVALIDARG));
    }
    let api = api()?;
    unsafe {
        // Falla si ya estaba activado; no importa.
        let _ = api.Enable(true);
        api.SetWallpaper(PCWSTR::null(), &HSTRING::from(path))
    }
}

/// Qué poner para devolver el fondo: (pantalla, o vacío para todas; imagen). Con la misma
/// en todas se pone de una vez: pantalla a pantalla, Windows deja apuntada una copia
/// interna en vez del archivo original.
fn steps(images: &[(String, String)]) -> Vec<(&str, &str)> {
    let mut out: Vec<(&str, &str)> = images
        .iter()
        .filter(|i| !i.1.is_empty())
        .map(|i| (i.0.as_str(), i.1.as_str()))
        .collect();
    match out.first() {
        Some(&(_, first)) if out.iter().all(|i| i.1 == first) => vec![("", first)],
        _ => {
            // «Todas» primero, para que cada pantalla la sustituya después.
            out.sort_by_key(|i| !i.0.is_empty());
            out
        }
    }
}

pub fn restore(before: &Wallpaper) -> Result<()> {
    let api = api()?;
    unsafe {
        if let Some(folder) = &before.slideshow {
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(folder), None)?;
            let items: IShellItemArray = SHCreateShellItemArrayFromShellItem(&item)?;
            return api.SetSlideshow(&items);
        }
        for (monitor, image) in steps(&before.images) {
            let id = HSTRING::from(monitor);
            let target = if monitor.is_empty() {
                PCWSTR::null()
            } else {
                PCWSTR(id.as_ptr())
            };
            api.SetWallpaper(target, &HSTRING::from(image))?;
        }
        // Sin imagen: había un color liso.
        if before.images.iter().all(|i| i.1.is_empty()) {
            api.Enable(false)?;
        }
        Ok(())
    }
}

/// La lista de iconos del escritorio, dentro de `Progman` o de un `WorkerW`.
fn icon_list() -> Option<windows_sys::Win32::Foundation::HWND> {
    let (view, list) = (crate::win::wide("SHELLDLL_DefView"), crate::win::wide("SysListView32"));
    crate::win::list_windows().into_iter().find_map(|top| unsafe {
        let shell = FindWindowExW(crate::win::handle(top), null_mut(), view.as_ptr(), null());
        let icons = FindWindowExW(shell, null_mut(), list.as_ptr(), null());
        (!shell.is_null() && !icons.is_null()).then_some(icons)
    })
}

pub fn icons_visible() -> bool {
    icon_list().is_some_and(|list| unsafe { IsWindowVisible(list) != 0 })
}

/// Oculta o muestra los iconos sin cambiar el ajuste de Windows.
pub fn show_icons(visible: bool) {
    if let Some(list) = icon_list() {
        unsafe { ShowWindowAsync(list, if visible { SW_SHOWNA } else { SW_HIDE }) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_steps() {
        let images = |list: &[(&str, &str)]| -> Vec<(String, String)> { list.iter().map(|i| (i.0.into(), i.1.into())).collect() };
        let same = images(&[("a", "x.jpg"), ("", "x.jpg"), ("b", "")]);
        assert_eq!(steps(&same), [("", "x.jpg")]);
        let different = images(&[("a", "x.jpg"), ("", "y.jpg"), ("b", "z.jpg")]);
        assert_eq!(steps(&different), [("", "y.jpg"), ("a", "x.jpg"), ("b", "z.jpg")]);
        assert!(steps(&images(&[("a", "")])).is_empty());
    }
}
