#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code, unused_imports))]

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
    std::panic::set_hook(Box::new(|i| clipr_core::sys::log(&format!("PANIC: {i}"))));
    clipr_core::sys::log("starting");
    clipr_core::updater::cleanup_old();

    // Only one recorder at a time: the port is the lock. Held until the process exits.
    let _guard = match TcpListener::bind("127.0.0.1:47931") {
        Ok(l) => l,
        Err(_) => {
            clipr_core::sys::log("already running");
            if !tray_only {
                // Clipr lives in the tray; launching it again just opens the window.
                let _ = clipr_core::sys::open_dashboard();
            }
            return;
        }
    };

    // Start with Windows by default, so the hotkey works without opening anything. Re-registering every
    // launch also repairs the entry after the app moves or updates. The migrated settings are saved once.
    {
        let cfg = clipr_core::config::Config::load();
        if cfg.autostart {
            clipr_core::sys::set_autostart(true);
        }
        let _ = cfg.save();
    }

    #[cfg(windows)]
    if let Err(e) = tray::run(!tray_only) {
        {
        clipr_core::sys::log(&format!("tray::run failed: {e:#}"));
        eprintln!("clipr failed: {e}");
    }
    }

    #[cfg(not(windows))]
    eprintln!("The recorder is Windows-only. Use `clipr --settings` to preview the settings window.");
}
