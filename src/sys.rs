//! Small platform shims so the rest of the code stays portable.

use std::path::Path;
use std::process::{Child, Command};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Stops a console window from flashing up when we spawn ffmpeg.
pub fn hide(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// Short confirmation beep after a clip is saved.
pub fn beep() {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(0x40); // MB_ICONASTERISK
    }
}

pub fn open_path(p: &Path) {
    #[cfg(windows)]
    {
        let _ = Command::new("explorer").arg(p).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("xdg-open").arg(p).spawn();
    }
}

pub fn set_autostart(on: bool) {
    #[cfg(windows)]
    {
        const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        let mut cmd = Command::new("reg");
        if on {
            if let Ok(exe) = std::env::current_exe() {
                cmd.args(["add", KEY, "/v", "Clipr", "/t", "REG_SZ", "/d"])
                    .arg(format!("\"{}\" --tray", exe.display()))
                    .arg("/f");
            } else {
                return;
            }
        } else {
            cmd.args(["delete", KEY, "/v", "Clipr", "/f"]);
        }
        let _ = hide(&mut cmd).output();
    }
    #[cfg(not(windows))]
    {
        let _ = on;
    }
}

pub fn hotkey_valid(s: &str) -> bool {
    #[cfg(windows)]
    {
        use std::str::FromStr;
        global_hotkey::hotkey::HotKey::from_str(s).is_ok()
    }
    #[cfg(not(windows))]
    {
        !s.trim().is_empty()
    }
}

/// Ties a child process to ours: if Clipr dies or is killed, Windows kills ffmpeg too,
/// so an orphaned encoder can never keep eating the GPU.
pub fn assign_to_job(child: &Child) {
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        use std::os::windows::io::AsRawHandle;
        use std::sync::OnceLock;
        use windows_sys::Win32::System::JobObjects::*;

        static JOB: OnceLock<usize> = OnceLock::new();
        let job = *JOB.get_or_init(|| unsafe {
            let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if h.is_null() {
                return 0;
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                h,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            h as usize
        });
        if job != 0 {
            unsafe {
                AssignProcessToJobObject(job as *mut c_void, child.as_raw_handle() as *mut c_void);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = child;
    }
}

/// Appends a line to %APPDATA%\Clipr\clipr.log. The release build has no console, so this is how we see errors.
pub fn log(msg: &str) {
    use std::io::Write;
    let dir = crate::config::Config::dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("clipr.log")) {
        let _ = writeln!(f, "{} {}", chrono::Local::now().format("%H:%M:%S"), msg);
    }
}
