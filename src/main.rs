#![windows_subsystem = "windows"]

mod autosave;
mod capture;
mod config;
mod daemon;
mod desktop;
mod freeze;
mod model;
mod overlay;
mod theme;
mod win;

use config::Action;
use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};

const HELP: &str = "uso: spacedd                    inicia en segundo plano
     spacedd overlay            muestra u oculta las sesiones
     spacedd save               guarda lo abierto en la sesión actual
     spacedd open <sesión>      entra en una sesión
     spacedd session <sesión>   entra o sale de una sesión
     spacedd leave              vuelve al escritorio normal
     spacedd switch <n>         va al espacio n
     spacedd send <n>           envía la ventana activa al espacio n
     spacedd move left|right    mueve el espacio visible a la otra pantalla
     spacedd restore            muestra todas las ventanas
     spacedd reload | quit";

fn command(line: &str) -> Result<(), String> {
    // Solo las órdenes se enganchan a la terminal: si lo hiciera el daemon, cerrarla lo mataría.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    let action = config::parse_command(line).ok_or(HELP)?;
    if let Action::Scene(name) | Action::Open(name) = &action
        && !config::load()?.scenes.iter().any(|s| &s.name == name)
    {
        return Err(format!("no existe la sesión «{name}»"));
    }
    if daemon::send(line) {
        Ok(())
    } else if action == Action::Restore {
        daemon::restore_from_file();
        Ok(())
    } else {
        Err("spacedd no está en ejecución o no responde".into())
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        None => daemon::run().inspect_err(|e| {
            let (text, title) = (win::wide(e), win::wide("spacedd"));
            unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_ICONERROR) };
        }),
        Some("overlay") => overlay::run(args.get(1).is_some_and(|a| a == "save")),
        // Lo lanza el daemon al dejar una sesión en modo dock.
        Some("autosave") if args.len() == 2 => autosave::run(&args[1]),
        Some(_) => command(&args.join(" ")),
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
