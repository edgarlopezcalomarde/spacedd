//! Procesos para los ajustes: lo que gasta cada uno y cómo se agrupan en programas. Solo
//! se mide mientras se están mirando.

use crate::{freeze, model::Space, win};
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use windows::Win32::Graphics::Gdi::{BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, ReleaseDC};
use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY};
use windows::core::HSTRING;
use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2};
use windows_sys::Win32::System::Threading::GetProcessTimes;

/// Quienes lanzan programas: sus hijos no son parte de ellos.
const LAUNCHERS: [&str; 8] = [
    "explorer.exe",
    "svchost.exe",
    "services.exe",
    "wininit.exe",
    "winlogon.exe",
    "userinit.exe",
    "sihost.exe",
    "spacedd.exe",
];

/// Un proceso en el momento de medirlo.
#[derive(Clone, Default)]
pub struct Info {
    pub pid: u32,
    pub parent: u32,
    pub created: i64,
    /// Ejecutable en minúsculas.
    pub exe: String,
    /// Nombre para mostrar.
    pub name: String,
    /// De dónde sacar su icono.
    pub icon: String,
    /// Memoria propia, en bytes.
    pub memory: u64,
    /// Porcentaje de todo el procesador; `None` hasta tener dos medidas.
    pub cpu: Option<f32>,
    /// Parte de Windows: se ve, pero no se puede finalizar.
    pub system: bool,
}

/// Una ventana gestionada por spacedd.
#[derive(Clone)]
pub struct Window {
    pub hwnd: isize,
    pub pid: u32,
    pub space: Space,
    pub visible: bool,
    pub title: String,
}

/// Un programa: el proceso principal con los que dependen de él, y sus ventanas.
pub struct Program {
    /// Proceso principal.
    pub root: u32,
    /// Posiciones en la lista de procesos medidos.
    pub processes: Vec<usize>,
    pub windows: Vec<Window>,
}

/// Agrupa los procesos en programas. Los que no tienen ventanas se juntan por ejecutable.
pub fn programs(processes: &[Info], windows: &[Window]) -> Vec<Program> {
    let by_pid: HashMap<u32, usize> = processes.iter().enumerate().map(|(i, p)| (p.pid, i)).collect();
    let owners: HashSet<u32> = windows.iter().map(|w| w.pid).collect();
    let root = |start: usize| {
        let mut current = start;
        // El límite evita dar vueltas si los números de proceso se han reutilizado.
        for _ in 0..64 {
            let process = &processes[current];
            let Some(&up) = by_pid.get(&process.parent) else { break };
            let parent = &processes[up];
            // Un «padre» más reciente es otro proceso que ha heredado su número.
            if up == current || parent.created > process.created {
                break;
            }
            if parent.exe != process.exe {
                // Tampoco es parte de Windows lo que no es de Windows, lo haya lanzado quien lo haya lanzado.
                let foreign = parent.system && !process.system;
                if foreign || owners.contains(&process.pid) || LAUNCHERS.contains(&parent.exe.as_str()) {
                    break;
                }
            }
            current = up;
        }
        current
    };
    let mut trees: Vec<(usize, Vec<usize>)> = Vec::new();
    for i in 0..processes.len() {
        let top = root(i);
        match trees.iter_mut().find(|t| t.0 == top) {
            Some(tree) => tree.1.push(i),
            None => trees.push((top, vec![i])),
        }
    }
    let mut out: Vec<Program> = Vec::new();
    let mut background: HashMap<&str, usize> = HashMap::new();
    for (top, members) in trees {
        let owned: Vec<Window> = windows
            .iter()
            .filter(|w| members.iter().any(|&i| processes[i].pid == w.pid))
            .cloned()
            .collect();
        if owned.is_empty() {
            if let Some(&at) = background.get(processes[top].exe.as_str()) {
                out[at].processes.extend(members);
                continue;
            }
            background.insert(&processes[top].exe, out.len());
        }
        out.push(Program {
            root: processes[top].pid,
            processes: members,
            windows: owned,
        });
    }
    out
}

/// Mide los procesos. Guarda lo anterior para calcular el uso de procesador.
#[derive(Default)]
pub struct Sampler {
    /// (proceso, arranque) → tiempo de procesador gastado.
    spent: HashMap<(u32, i64), u64>,
    at: Option<Instant>,
    names: HashMap<String, String>,
}

impl Sampler {
    pub fn sample(&mut self) -> Vec<Info> {
        let windows = std::env::var("WINDIR")
            .unwrap_or_else(|_| r"C:\Windows".into())
            .to_lowercase();
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
        // En unidades de 100 ns, como los tiempos de Windows.
        let elapsed = self.at.map(|at| at.elapsed().as_secs_f32() * 1e7);
        let mut spent = HashMap::new();
        let mut out = Vec::new();
        for process in freeze::processes() {
            if process.name == "spacedd.exe" {
                continue;
            }
            let Some((memory, time)) = freeze::with(process.pid, 0, |handle, created| {
                (created == process.created).then(|| unsafe {
                    let mut counters: PROCESS_MEMORY_COUNTERS_EX2 = std::mem::zeroed();
                    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
                    // En versiones antiguas de Windows no existe la memoria propia en uso.
                    let ok = K32GetProcessMemoryInfo(handle, (&raw mut counters).cast(), size) != 0;
                    let memory = if ok { counters.PrivateWorkingSetSize as u64 } else { 0 };
                    let mut times = std::mem::zeroed::<[windows_sys::Win32::Foundation::FILETIME; 4]>();
                    let [a, b, kernel, user] = &mut times;
                    GetProcessTimes(handle, a, b, kernel, user);
                    let ticks = |t: &windows_sys::Win32::Foundation::FILETIME| {
                        (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
                    };
                    (memory, ticks(kernel) + ticks(user))
                })
            })
            .flatten() else {
                continue;
            };
            let id = (process.pid, process.created);
            let cpu = self
                .spent
                .get(&id)
                .zip(elapsed)
                .map(|(&before, elapsed)| (time.saturating_sub(before) as f32 / elapsed / cores * 100.0).min(100.0));
            spent.insert(id, time);
            let path = win::exe_path(process.pid);
            let icon = win::app_user_model_id(process.pid).map_or_else(|| path.clone(), |id| format!(r"shell:AppsFolder\{id}"));
            let name = self
                .names
                .entry(path.clone())
                .or_insert_with(|| description(&path).unwrap_or_else(|| stem(&process.name)))
                .clone();
            let system = path.is_empty() || path.to_lowercase().starts_with(&windows);
            out.push(Info {
                pid: process.pid,
                parent: process.parent,
                created: process.created,
                exe: process.name,
                name,
                icon,
                memory,
                cpu,
                system,
            });
        }
        self.spent = spent;
        self.at = Some(Instant::now());
        out
    }
}

/// «code.exe» → «Code».
fn stem(exe: &str) -> String {
    let name = exe.trim_end_matches(".exe");
    let mut chars = name.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// El nombre que el ejecutable declara de sí mismo.
fn description(path: &str) -> Option<String> {
    let file = win::wide(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(file.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return None;
        }
        // `u32` para que la tabla de idiomas quede alineada.
        let mut data = vec![0u32; (size as usize).div_ceil(4)];
        if GetFileVersionInfoW(file.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let query = |key: &str| {
            let (mut value, mut length) = (std::ptr::null_mut(), 0u32);
            let key = win::wide(key);
            let found = VerQueryValueW(data.as_ptr().cast(), key.as_ptr(), &mut value, &mut length) != 0;
            (found && length > 0).then_some((value.cast::<u16>(), length as usize))
        };
        let (language, length) = query(r"\VarFileInfo\Translation")?;
        if length < 4 {
            return None;
        }
        let key = format!(r"\StringFileInfo\{:04x}{:04x}\FileDescription", *language, *language.add(1));
        let (text, length) = query(&key)?;
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        let text = text.trim_end_matches('\0').trim();
        (!text.is_empty()).then(|| text.to_owned())
    }
}

/// Icono de un programa (ruta o `shell:AppsFolder\…`) en RGBA premultiplicado, de `side`
/// píxeles de lado. Necesita COM iniciado en el hilo.
pub fn icon(path: &str, side: i32) -> Option<Vec<u8>> {
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let size = windows::Win32::Foundation::SIZE { cx: side, cy: side };
        let bitmap = item.GetImage(size, SIIGBF_ICONONLY).ok()?;
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side,
            // Negativa: la primera fila es la de arriba.
            biHeight: -side,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let mut info = BITMAPINFO {
            bmiHeader: header,
            ..Default::default()
        };
        let mut pixels = vec![0u8; (side * side * 4) as usize];
        let screen = GetDC(None);
        let rows = GetDIBits(
            screen,
            bitmap,
            0,
            side as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, screen);
        let _ = DeleteObject(bitmap.into());
        if rows != side {
            return None;
        }
        let opaque = pixels.chunks_exact(4).all(|p| p[3] == 0);
        for p in pixels.chunks_exact_mut(4) {
            p.swap(0, 2);
            // Los iconos antiguos no traen transparencia.
            if opaque {
                p[3] = 255;
            }
        }
        Some(pixels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(pid: u32, parent: u32, created: i64, exe: &str) -> Info {
        Info {
            pid,
            parent,
            created,
            exe: exe.into(),
            ..Info::default()
        }
    }

    fn window(pid: u32) -> Window {
        Window {
            hwnd: pid as isize,
            pid,
            space: Space::Desktop,
            visible: true,
            title: String::new(),
        }
    }

    #[test]
    fn groups_helpers_with_their_program() {
        let all = [
            process(1, 0, 1, "explorer.exe"),
            process(10, 1, 2, "code.exe"),
            process(11, 10, 3, "code.exe"),
            process(12, 11, 4, "node.exe"),
            // Abierto desde el editor, pero con ventana propia: es otro programa.
            process(20, 10, 5, "chrome.exe"),
            process(21, 20, 6, "chrome.exe"),
            // Sin ventanas y lanzados por el escritorio: se juntan por ejecutable.
            process(30, 1, 7, "sync.exe"),
            process(31, 1, 8, "sync.exe"),
            // Anterior a su «padre»: ese número es ya de otro.
            process(40, 20, 1, "old.exe"),
            // Lanzado por una parte de Windows: no queda dentro de ella.
            Info {
                system: true,
                ..process(50, 0, 1, "host.exe")
            },
            process(51, 50, 9, "tool.exe"),
        ];
        let mut found: Vec<(u32, Vec<u32>)> = programs(&all, &[window(10), window(20), window(1)])
            .into_iter()
            .map(|p| {
                let mut pids: Vec<u32> = p.processes.iter().map(|&i| all[i].pid).collect();
                pids.sort_unstable();
                (p.root, pids)
            })
            .collect();
        found.sort_unstable();
        assert_eq!(
            found,
            [
                (1, vec![1]),
                (10, vec![10, 11, 12]),
                (20, vec![20, 21]),
                (30, vec![30, 31]),
                (40, vec![40]),
                (50, vec![50]),
                (51, vec![51]),
            ]
        );
    }

    #[test]
    fn measures_this_computer() {
        let mut sampler = Sampler::default();
        assert!(sampler.sample().iter().all(|p| p.cpu.is_none()));
        let second = sampler.sample();
        let me = second.iter().find(|p| p.pid == std::process::id()).unwrap();
        assert!(me.memory > 0 && me.cpu.is_some() && !me.system && !me.name.is_empty());
    }

    #[test]
    fn reads_the_icon_of_a_program() {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
        let windows = std::env::var("WINDIR").unwrap();
        let pixels = icon(&format!(r"{windows}\explorer.exe"), 32).unwrap();
        assert!(pixels.chunks_exact(4).any(|p| p[3] > 0));
        assert!(icon("no-existe.exe", 32).is_none());
    }
}
