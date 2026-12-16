#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code, unused_imports))]

mod config;
mod detect;
mod devices;
mod recorder;
mod sys;
#[cfg(windows)]
mod tray;
mod ui;

use std::net::TcpListener;

fn main() {
    let settings_mode = std::env::args().any(|a| a == "--settings");
    if settings_mode {
        if let Err(e) = ui::run() {
            eprintln!("settings window failed: {e}");
        }
        return;
    }

    let tray_only = std::env::args().any(|a| a == "--tray");
    std::panic::set_hook(Box::new(|i| sys::log(&format!("PANIC: {i}"))));
    sys::log("starting");

    // Only one recorder at a time: the port is the lock. Held until the process exits.
    let _guard = match TcpListener::bind("127.0.0.1:47931") {
        Ok(l) => l,
        Err(_) => {
            sys::log("already running");
            if !tray_only {
                // Clipr lives in the tray; launching it again just opens the window.
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).arg("--settings").spawn();
                }
            }
            return;
        }
    };

    #[cfg(windows)]
    if let Err(e) = tray::run(!tray_only) {
        {
        sys::log(&format!("tray::run failed: {e:#}"));
        eprintln!("clipr failed: {e}");
    }
    }

    #[cfg(not(windows))]
    eprintln!("The recorder is Windows-only. Use `clipr --settings` to preview the settings window.");
}
