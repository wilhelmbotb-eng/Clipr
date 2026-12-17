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

/// Windows toast "Clip saved". The text travels in environment variables, never in the script,
/// so a clip name cannot inject anything. Best effort: failures are ignored.
pub fn notify(title: &str, body: &str) {
    #[cfg(windows)]
    {
        const SCRIPT: &str = r#"
$ErrorActionPreference='Stop'
[Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime] | Out-Null
[Windows.Data.Xml.Dom.XmlDocument,Windows.Data.Xml.Dom.XmlDocument,ContentType=WindowsRuntime] | Out-Null
$x=New-Object Windows.Data.Xml.Dom.XmlDocument
$t=[System.Security.SecurityElement]::Escape($env:CLIPR_TOAST_TITLE)
$b=[System.Security.SecurityElement]::Escape($env:CLIPR_TOAST_BODY)
$x.LoadXml("<toast duration='short'><visual><binding template='ToastGeneric'><text>$t</text><text>$b</text></binding></visual><audio silent='true'/></toast>")
$id='{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($id).Show([Windows.UI.Notifications.ToastNotification]::new($x))
"#;
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", SCRIPT])
            .env("CLIPR_TOAST_TITLE", title)
            .env("CLIPR_TOAST_BODY", body)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let _ = hide(&mut cmd).spawn();
    }
    #[cfg(not(windows))]
    let _ = (title, body);
}

/// Opens the desktop app (clipr-app next to us), or the built-in settings window if it isn't installed.
pub fn open_dashboard() -> Option<Child> {
    let exe = std::env::current_exe().ok()?;
    let app = exe.with_file_name(if cfg!(windows) { "clipr-app.exe" } else { "clipr-app" });
    if app.exists() {
        Command::new(app).spawn().ok()
    } else {
        Command::new(exe).arg("--settings").spawn().ok()
    }
}

/// Opens a web address in the default browser. (Not via `cmd /c start`: that treats `&` in URLs as a command separator.)
pub fn open_url(url: &str) {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("rundll32");
        cmd.args(["url.dll,FileProtocolHandler", url]);
        let _ = hide(&mut cmd).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("xdg-open").arg(url).spawn();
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
            if let Ok(mut exe) = std::env::current_exe() {
                if exe.file_stem().map_or(false, |s| s == "clipr-app") {
                    exe.set_file_name("clipr.exe");
                }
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

/// Foreground program as (exe name, covers its whole monitor). None if it can't be determined.
#[cfg(windows)]
pub fn foreground() -> Option<(String, bool)> {
    unsafe {
        use windows_sys::Win32::Foundation::{CloseHandle, RECT};
        use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
        use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId};

        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut r) == 0 {
            return None;
        }
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let full = GetMonitorInfoW(mon, &mut mi) != 0
            && r.left <= mi.rcMonitor.left
            && r.top <= mi.rcMonitor.top
            && r.right >= mi.rcMonitor.right
            && r.bottom >= mi.rcMonitor.bottom;

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        if ok == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let exe = path.rsplit('\\').next().unwrap_or("").to_lowercase();
        Some((exe, full))
    }
}

#[cfg(not(windows))]
pub fn foreground() -> Option<(String, bool)> {
    None
}
