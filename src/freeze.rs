//! Congela (suspende) los programas de las sesiones que no se ven: no gastan procesador
//! hasta que se vuelve a ellas.
//!
//! shortcut: si spacedd muere sin avisar (p. ej. desde el Administrador de tareas), siguen
//! congelados hasta abrirlo otra vez o ejecutar `spacedd restore`. Un proceso vigilante lo
//! cubriría.

use crate::capture;
use std::collections::HashSet;
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SUSPEND_RESUME, PROCESS_TERMINATE, TerminateProcess,
};

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSuspendProcess(process: HANDLE) -> i32;
    fn NtResumeProcess(process: HANDLE) -> i32;
}

/// Nunca se congelan, tampoco los navegadores: partes de Windows (todo se pararía), spacedd
/// y apps que deben seguir atendiendo llamadas, mensajes, música o sincronizando.
const PROTECTED: [&str; 31] = [
    "spacedd.exe",
    "explorer.exe",
    "applicationframehost.exe",
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "searchhost.exe",
    "textinputhost.exe",
    "systemsettings.exe",
    "ctfmon.exe",
    "dwm.exe",
    "sihost.exe",
    "svchost.exe",
    "runtimebroker.exe",
    "taskmgr.exe",
    "firefox.exe",
    "ms-teams.exe",
    "teams.exe",
    "zoom.exe",
    "webex.exe",
    "ciscocollabhost.exe",
    "discord.exe",
    "slack.exe",
    "skype.exe",
    "whatsapp.exe",
    "telegram.exe",
    "outlook.exe",
    "olk.exe",
    "spotify.exe",
    "onedrive.exe",
    "dropbox.exe",
    "googledrivefs.exe",
];

pub struct Process {
    pub pid: u32,
    pub parent: u32,
    /// Momento en que arrancó: distingue procesos que reutilizan un número.
    pub created: i64,
    /// Nombre del ejecutable en minúsculas.
    pub name: String,
}

fn protected(name: &str) -> bool {
    PROTECTED.contains(&name) || capture::is_browser(name)
}

/// Qué congelar: cada programa de `idle` con todo lo que haya lanzado, salvo que algo de
/// ese árbol esté en uso (`busy`). Devuelve (proceso, momento de arranque).
pub fn select(processes: &[Process], idle: &HashSet<u32>, busy: &HashSet<u32>) -> Vec<(u32, i64)> {
    let mut out: Vec<(u32, i64)> = Vec::new();
    for root in processes.iter().filter(|p| idle.contains(&p.pid) && !protected(&p.name)) {
        let mut tree = vec![root];
        let mut next = 0;
        while next < tree.len() {
            let parent = tree[next];
            next += 1;
            for child in processes {
                // Un «hijo» más antiguo que el padre es de otro proceso que tuvo su número.
                let own = child.parent == parent.pid && child.created >= parent.created;
                if own && !tree.iter().any(|p| p.pid == child.pid) {
                    tree.push(child);
                }
            }
        }
        if tree.iter().any(|p| busy.contains(&p.pid)) {
            continue;
        }
        for process in tree.into_iter().filter(|p| !protected(&p.name)) {
            let entry = (process.pid, process.created);
            if !out.contains(&entry) {
                out.push(entry);
            }
        }
    }
    out
}

/// Ejecuta `f` sobre el proceso si sigue siendo el que arrancó en `created`.
pub fn with<T>(pid: u32, access: u32, f: impl FnOnce(HANDLE, i64) -> T) -> Option<T> {
    unsafe {
        let process = OpenProcess(access | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut times: [FILETIME; 4] = std::mem::zeroed();
        let [created, exit, kernel, user] = &mut times;
        let out = (GetProcessTimes(process, created, exit, kernel, user) != 0).then(|| {
            let at = (i64::from(created.dwHighDateTime) << 32) | i64::from(created.dwLowDateTime);
            f(process, at)
        });
        CloseHandle(process);
        out
    }
}

/// Los procesos del equipo que se dejan consultar.
pub fn processes() -> Vec<Process> {
    let mut out = Vec::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut entry);
        while more != 0 {
            let length = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
            if let Some(created) = with(entry.th32ProcessID, 0, |_, created| created) {
                out.push(Process {
                    pid: entry.th32ProcessID,
                    parent: entry.th32ParentProcessID,
                    created,
                    name: String::from_utf16_lossy(&entry.szExeFile[..length]).to_lowercase(),
                });
            }
            more = Process32NextW(snapshot, &mut entry);
        }
        CloseHandle(snapshot);
    }
    out
}

pub fn suspend(pid: u32, created: i64) -> bool {
    with(pid, PROCESS_SUSPEND_RESUME, |process, at| {
        at == created && unsafe { NtSuspendProcess(process) } >= 0
    })
    .unwrap_or(false)
}

/// Mata el proceso si sigue siendo el que arrancó en `created`. Pierde lo no guardado.
pub fn terminate(pid: u32, created: i64) -> bool {
    with(pid, PROCESS_TERMINATE, |process, at| {
        at == created && unsafe { TerminateProcess(process, 1) } != 0
    })
    .unwrap_or(false)
}

pub fn resume(pid: u32, created: i64) {
    with(pid, PROCESS_SUSPEND_RESUME, |process, at| {
        if at == created {
            unsafe { NtResumeProcess(process) };
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(pid: u32, parent: u32, created: i64, name: &str) -> Process {
        Process {
            pid,
            parent,
            created,
            name: name.into(),
        }
    }

    #[test]
    fn freezes_whole_idle_programs_only() {
        let all = [
            process(10, 1, 5, "editor.exe"),
            process(11, 10, 6, "helper.exe"),
            process(12, 11, 7, "onedrive.exe"),
            // Anterior al «padre»: reutiliza su número, no es hijo suyo.
            process(13, 10, 1, "other.exe"),
            process(20, 1, 5, "chrome.exe"),
            process(21, 20, 6, "chrome.exe"),
            process(30, 1, 5, "term.exe"),
            process(31, 30, 6, "game.exe"),
        ];
        let set = |pids: &[u32]| pids.iter().copied().collect::<HashSet<_>>();
        let idle = set(&[10, 20, 30]);
        let frozen = select(&all, &idle, &set(&[31]));
        // El editor con su ayudante; ni lo protegido, ni el navegador, ni un árbol en uso.
        assert_eq!(frozen, [(10, 5), (11, 6)]);
        assert!(select(&all, &set(&[]), &set(&[])).is_empty());
    }

    #[test]
    fn suspends_and_resumes_only_the_same_process() {
        let mut child = std::process::Command::new("cmd")
            .args(["/c", "ping -n 30 127.0.0.1 >nul"])
            .spawn()
            .unwrap();
        let me = processes().into_iter().find(|p| p.pid == child.id()).unwrap();
        assert!(!suspend(me.pid, me.created + 1), "otro proceso con el mismo número");
        assert!(suspend(me.pid, me.created));
        resume(me.pid, me.created);
        assert!(!terminate(me.pid, me.created + 1), "otro proceso con el mismo número");
        assert!(terminate(me.pid, me.created));
        child.wait().unwrap();
    }
}
