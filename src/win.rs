//! Envoltorios de Win32 sobre ventanas, pantallas, procesos y registro.

use crate::config::SavedWindow;
use crate::model::{self, MAX_MONITORS};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, POINT, RECT, UNICODE_STRING};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows_sys::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcess, GetCurrentThreadId, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::BOOL;

/// La interfaz propia: no pertenece a ningún espacio ni se guarda en sesiones.
pub const OVERLAY_TITLE: &str = "spacedd — Sesiones";

/// Nombre de un objeto de la instancia. Con `SPACEDD_DIR` (pruebas) es distinto, para
/// convivir con el spacedd de uso normal.
pub fn instance(base: &str) -> String {
    let test = std::env::var_os("SPACEDD_DIR").is_some();
    format!("{base}{}", if test { "-pruebas" } else { "" })
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn handle(hwnd: isize) -> HWND {
    hwnd as HWND
}

pub fn now() -> u32 {
    unsafe { GetTickCount() }
}

#[derive(Clone, PartialEq)]
pub struct Monitor {
    pub handle: isize,
    pub rect: model::Rect,
    pub work: model::Rect,
}

fn tuple(r: RECT) -> model::Rect {
    (r.left, r.top, r.right, r.bottom)
}

/// Pantallas ordenadas de izquierda a derecha.
pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        unsafe {
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(m, &mut info) != 0 {
                let out = &mut *(out as *mut Vec<Monitor>);
                out.push(Monitor {
                    handle: m as isize,
                    rect: tuple(info.rcMonitor),
                    work: tuple(info.rcWork),
                });
            }
        }
        1
    }
    let mut out: Vec<Monitor> = Vec::new();
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(each), &raw mut out as LPARAM) };
    out.sort_by_key(|m| (m.rect.0, m.rect.1));
    out
}

fn index_of(m: HMONITOR, monitors: &[Monitor]) -> usize {
    monitors.iter().position(|x| x.handle == m as isize).unwrap_or(0)
}

/// Índice real (en `monitors`) de la pantalla donde está la ventana.
pub fn monitor_index(hwnd: isize, monitors: &[Monitor]) -> usize {
    index_of(unsafe { MonitorFromWindow(handle(hwnd), MONITOR_DEFAULTTONEAREST) }, monitors)
}

// shortcut: una tercera pantalla cuenta como la segunda; ampliar `MAX_MONITORS` si hace falta.
pub fn slot_of(hwnd: isize, monitors: &[Monitor]) -> usize {
    monitor_index(hwnd, monitors).min(MAX_MONITORS - 1)
}

pub fn cursor_slot(monitors: &[Monitor]) -> usize {
    cursor_monitor(monitors).min(MAX_MONITORS - 1)
}

/// Índice real (en `monitors`) de la pantalla donde está el ratón.
pub fn cursor_monitor(monitors: &[Monitor]) -> usize {
    let mut p = POINT { x: 0, y: 0 };
    let m = unsafe {
        GetCursorPos(&mut p);
        MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST)
    };
    index_of(m, monitors)
}

pub fn title(hwnd: isize) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(handle(hwnd), buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn class(hwnd: isize) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(handle(hwnd), buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn pid(hwnd: isize) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(handle(hwnd), &mut pid) };
    pid
}

/// Ejecuta `f` con un identificador de consulta del proceso, si se puede abrir.
fn with_process<T>(pid: u32, f: impl FnOnce(HANDLE) -> Option<T>) -> Option<T> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let out = f(process);
        CloseHandle(process);
        out
    }
}

/// ¿Se ejecuta como administrador? `None` si no se deja consultar.
fn elevated(process: HANDLE) -> Option<bool> {
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut elevation: TOKEN_ELEVATION = std::mem::zeroed();
        let (size, mut len) = (size_of::<TOKEN_ELEVATION>() as u32, 0);
        let ok = GetTokenInformation(token, TokenElevation, (&raw mut elevation).cast(), size, &mut len) != 0;
        CloseHandle(token);
        ok.then_some(elevation.TokenIsElevated != 0)
    }
}

/// Windows no deja ocultar ni mover las ventanas de un proceso con más permisos que
/// spacedd (p. ej. el Administrador de tareas).
pub fn out_of_reach(pid: u32) -> bool {
    static AS_ADMIN: OnceLock<bool> = OnceLock::new();
    if *AS_ADMIN.get_or_init(|| elevated(unsafe { GetCurrentProcess() }) == Some(true)) {
        return false;
    }
    // Un proceso que no se deja ni consultar tampoco se deja manejar.
    with_process(pid, elevated).unwrap_or(true)
}

pub fn exe_path(pid: u32) -> String {
    with_process(pid, |process| {
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = unsafe { QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len) };
        (ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
    })
    .unwrap_or_default()
}

/// Nombre del ejecutable en minúsculas, o vacío si no se puede consultar.
pub fn exe_name(pid: u32) -> String {
    let path = exe_path(pid);
    if path.is_empty() { path } else { file_name(&path) }
}

/// Identificador con el que se abre una app empaquetada.
pub fn app_user_model_id(pid: u32) -> Option<String> {
    with_process(pid, |process| {
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        let code = unsafe { GetApplicationUserModelId(process, &mut len, buf.as_mut_ptr()) };
        (code == 0 && len > 1).then(|| String::from_utf16_lossy(&buf[..len as usize - 1]))
    })
}

pub fn command_line(pid: u32) -> String {
    with_process(pid, |process| {
        // `u64` para que la estructura `UNICODE_STRING` inicial quede alineada.
        let mut buf = vec![0u64; 8192];
        let mut len = 0;
        unsafe {
            let size = (buf.len() * 8) as u32;
            if NtQueryInformationProcess(
                process,
                ProcessCommandLineInformation,
                buf.as_mut_ptr().cast(),
                size,
                &mut len,
            ) < 0
            {
                return None;
            }
            let text = &*buf.as_ptr().cast::<UNICODE_STRING>();
            if text.Buffer.is_null() {
                return None;
            }
            Some(String::from_utf16_lossy(std::slice::from_raw_parts(
                text.Buffer,
                usize::from(text.Length / 2),
            )))
        }
    })
    .unwrap_or_default()
}

/// Proceso real de una app de la Store alojada en el marco `ApplicationFrameWindow`.
pub fn hosted_pid(hwnd: isize) -> Option<u32> {
    unsafe extern "system" fn each(child: HWND, out: LPARAM) -> BOOL {
        if class(child as isize) == "Windows.UI.Core.CoreWindow" {
            unsafe { *(out as *mut u32) = pid(child as isize) };
            return 0;
        }
        1
    }
    if class(hwnd) != "ApplicationFrameWindow" {
        return None;
    }
    let mut found = 0u32;
    unsafe { EnumChildWindows(handle(hwnd), Some(each), &raw mut found as LPARAM) };
    (found != 0).then_some(found)
}

/// `C:\x\Code.exe` o `code` → `code.exe`.
pub fn file_name(path: &str) -> String {
    let name = path
        .trim()
        .trim_matches('"')
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .to_lowercase();
    if name.contains('.') { name } else { format!("{name}.exe") }
}

pub fn visible(hwnd: isize) -> bool {
    unsafe { IsWindowVisible(handle(hwnd)) != 0 }
}

/// La ventana sigue existiendo y es del mismo proceso (los HWND se reutilizan).
pub fn exists(hwnd: isize, owner: u32) -> bool {
    unsafe { IsWindow(handle(hwnd)) != 0 && pid(hwnd) == owner }
}

/// ¿Es una ventana de aplicación que un espacio de trabajo debe gestionar?
pub fn manageable(hwnd: isize) -> bool {
    app_window(hwnd) && !out_of_reach(pid(hwnd))
}

/// ¿Ocupa algo en pantalla ahora mismo, sea del tipo que sea?
pub fn on_screen(hwnd: isize) -> bool {
    let h = handle(hwnd);
    unsafe {
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), size_of::<u32>() as u32);
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(h, &mut r);
        visible(hwnd) && cloaked == 0 && r.right > r.left && r.bottom > r.top
    }
}

/// Ventana de una aplicación, se pueda manejar o no.
pub fn app_window(hwnd: isize) -> bool {
    let h = handle(hwnd);
    if !visible(hwnd) || pid(hwnd) == std::process::id() {
        return false;
    }
    let on_screen = unsafe {
        if GetAncestor(h, GA_ROOT) != h {
            return false;
        }
        let style = GetWindowLongPtrW(h, GWL_STYLE) as u32;
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let app = ex & WS_EX_APPWINDOW != 0;
        if style & WS_CHILD != 0
            || (!app && (ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0 || !GetWindow(h, GW_OWNER).is_null()))
        {
            return false;
        }
        // "Cloaked": otro escritorio virtual o app suspendida de la Store.
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), size_of::<u32>() as u32);
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(h, &mut r);
        cloaked == 0 && r.right > r.left && r.bottom > r.top
    };
    on_screen
        && !["", OVERLAY_TITLE].contains(&title(hwnd).as_str())
        && ![
            "Progman",
            "WorkerW",
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
            "Windows.UI.Core.CoreWindow",
        ]
        .contains(&class(hwnd).as_str())
}

pub fn list_windows() -> Vec<isize> {
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
        unsafe { (*(out as *mut Vec<isize>)).push(h as isize) };
        1
    }
    let mut out: Vec<isize> = Vec::new();
    unsafe { EnumWindows(Some(each), &raw mut out as LPARAM) };
    out
}

/// Ventanas visibles que dependen (directa o indirectamente) de `owner`.
pub fn owned_by(owner: isize) -> Vec<isize> {
    list_windows()
        .into_iter()
        .filter(|&w| {
            let mut current = handle(w);
            // El límite evita bucles si la cadena de propietarios está corrupta.
            visible(w)
                && (0..16).any(|_| {
                    current = unsafe { GetWindow(current, GW_OWNER) };
                    current == handle(owner)
                })
        })
        .collect()
}

/// Asíncrono para que una aplicación colgada no bloquee a spacedd.
pub fn show(hwnd: isize, visible: bool) {
    unsafe { ShowWindowAsync(handle(hwnd), if visible { SW_SHOWNA } else { SW_HIDE }) };
}

/// Pantalla, estado y posición de una ventana, relativos a su área de trabajo.
pub fn placement(hwnd: isize, monitors: &[Monitor]) -> SavedWindow {
    let index = monitor_index(hwnd, monitors);
    let Some(monitor) = monitors.get(index) else {
        return SavedWindow::default();
    };
    let h = handle(hwnd);
    let (left, top, right, bottom) = monitor.work;
    unsafe {
        let mut p: WINDOWPLACEMENT = std::mem::zeroed();
        p.length = size_of::<WINDOWPLACEMENT>() as u32;
        GetWindowPlacement(h, &mut p);
        let minimized = IsIconic(h) != 0;
        let maximized = IsZoomed(h) != 0 || (minimized && p.flags & WPF_RESTORETOMAXIMIZED != 0);
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(h, &mut r);
        if minimized || maximized {
            r = p.rcNormalPosition;
        }
        SavedWindow {
            monitor: index.min(MAX_MONITORS - 1) as u8 + 1,
            maximized,
            rect: [r.left - left, r.top - top, r.right - left, r.bottom - top],
            area: [right - left, bottom - top],
            ..SavedWindow::default()
        }
    }
}

/// Devuelve una ventana recién abierta a donde estaba al guardarla.
pub fn place(hwnd: isize, saved: &SavedWindow, monitors: &[Monitor]) {
    let index = usize::from(saved.monitor.max(1) - 1).min(monitors.len().saturating_sub(1));
    let Some(to) = monitors.get(index) else { return };
    let [l, t, r, b] = saved.rect;
    let (left, top, right, bottom) = model::translate((l, t, r, b), (0, 0, saved.area[0], saved.area[1]), to.work);
    let h = handle(hwnd);
    unsafe {
        if IsZoomed(h) != 0 || IsIconic(h) != 0 {
            ShowWindowAsync(h, SW_RESTORE);
        }
        SetWindowPos(
            h,
            null_mut(),
            left,
            top,
            right - left,
            bottom - top,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
        );
        if saved.maximized {
            ShowWindowAsync(h, SW_MAXIMIZE);
        }
    }
}

pub fn move_to(hwnd: isize, from: &Monitor, to: &Monitor) {
    let h = handle(hwnd);
    unsafe {
        let mut p: WINDOWPLACEMENT = std::mem::zeroed();
        p.length = size_of::<WINDOWPLACEMENT>() as u32;
        if GetWindowPlacement(h, &mut p) == 0 {
            return;
        }
        let translate = |r: RECT| model::translate(tuple(r), from.work, to.work);
        let set = |(l, t, r, b): model::Rect| {
            SetWindowPos(
                h,
                null_mut(),
                l,
                t,
                r - l,
                b - t,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            );
        };
        if IsIconic(h) != 0 {
            let (left, top, right, bottom) = translate(p.rcNormalPosition);
            p.rcNormalPosition = RECT {
                left,
                top,
                right,
                bottom,
            };
            p.showCmd = SW_SHOWMINNOACTIVE as u32;
            p.flags |= WPF_ASYNCWINDOWPLACEMENT;
            SetWindowPlacement(h, &p);
        } else if IsZoomed(h) != 0 {
            ShowWindowAsync(h, SW_RESTORE);
            set(translate(p.rcNormalPosition));
            ShowWindowAsync(h, SW_MAXIMIZE);
        } else {
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(h, &mut r);
            set(translate(r));
        }
    }
}

pub fn foreground() -> isize {
    unsafe { GetForegroundWindow() as isize }
}

/// Da el foco a la ventana, o al escritorio para que no lo conserve una ventana oculta.
pub fn focus(hwnd: Option<isize>) {
    unsafe { SetForegroundWindow(hwnd.map_or_else(|| GetShellWindow(), handle)) };
}

/// Pone el foco en la interfaz propia, también cuando lo tiene otra app (p. ej. el
/// navegador tras recorrer sus pestañas).
/// `false` si no está abierta.
pub fn take_focus() -> bool {
    let title = wide(OVERLAY_TITLE);
    let own = unsafe { FindWindowW(null(), title.as_ptr()) };
    if !own.is_null() {
        force_focus(own as isize);
    }
    !own.is_null()
}

/// Da el foco aunque lo tenga otra app: Windows exige compartir un instante su entrada.
pub fn force_focus(hwnd: isize) {
    let target = handle(hwnd);
    unsafe {
        let front = GetForegroundWindow();
        if target == front {
            return;
        }
        let (me, other) = (GetCurrentThreadId(), GetWindowThreadProcessId(front, null_mut()));
        let attached = AttachThreadInput(me, other, 1) != 0;
        SetForegroundWindow(target);
        if attached {
            AttachThreadInput(me, other, 0);
        }
    }
}

pub fn close(hwnd: isize) {
    unsafe { PostMessageW(handle(hwnd), WM_CLOSE, 0, 0) };
}

pub fn launch(file: &str, args: &str) -> bool {
    let (verb, file, args) = (wide("open"), wide(file), wide(args));
    let result = unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), file.as_ptr(), args.as_ptr(), null(), SW_SHOWNORMAL) };
    result as isize > 32
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub fn autostart() -> bool {
    let (key, name) = (wide(RUN_KEY), wide("spacedd"));
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            null_mut(),
        ) == 0
    }
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    let (key, name) = (wide(RUN_KEY), wide("spacedd"));
    let code = if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let value = wide(&format!("\"{}\"", exe.display()));
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            )
        }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) }
    };
    if code == 0 {
        Ok(())
    } else {
        Err(format!("error del registro {code}"))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn knows_what_it_cannot_handle() {
        assert!(!super::out_of_reach(std::process::id()));
        // El proceso del sistema (4) no se deja, salvo que las pruebas corran como administrador.
        let admin = super::elevated(unsafe { super::GetCurrentProcess() }) == Some(true);
        assert_eq!(super::out_of_reach(4), !admin);
    }

    #[test]
    fn file_name() {
        assert_eq!(super::file_name(r#""C:\Apps\Code.exe""#), "code.exe");
        assert_eq!(super::file_name("chrome"), "chrome.exe");
    }
}
