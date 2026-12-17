#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use clipr_core::{
    config::{Config, Encoder},
    devices, editor,
    discord::{self, DiscordUser},
    library::{Clip, Filters, Library, Query, ScanReport, Storage},
    recorder::{self, EncodeStats, SegInfo},
    status::{self, Status},
    sys,
    telemetry::{Sampler, Telemetry},
    updater::{self, UpdateInfo},
};
use serde::Serialize;
use std::{
    path::PathBuf,
    process::Command,
    sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex},
    time::Duration,
};
use tauri::{Emitter, State};

struct AppState {
    lib: Mutex<Library>,
    sampler: Mutex<Sampler>,
    cancel_login: Arc<AtomicBool>,
}

type Res<T> = Result<T, String>;

fn e2s<E: std::fmt::Display>(e: E) -> String {
    format!("{e:#}")
}

fn lock<T>(m: &Mutex<T>) -> Res<std::sync::MutexGuard<'_, T>> {
    m.lock().map_err(|_| "internal lock error".to_string())
}

#[derive(Serialize)]
struct Snapshot {
    /// None when the tray recorder is not running.
    status: Option<Status>,
    telemetry: Telemetry,
    encode: Option<EncodeStats>,
    buffer: Vec<SegInfo>,
    clip_seconds: u32,
    fps: u32,
}

/// Everything the dashboard shows, in one call. Polled once a second while the dashboard is open.
#[tauri::command]
async fn snapshot(state: State<'_, AppState>) -> Res<Snapshot> {
    let cfg = Config::load();
    let mut sampler = lock(&state.sampler)?;
    let status = Status::read().filter(|s| s.state != "stopped" && sampler.pid_alive(s.tray_pid));
    let mut pids = Vec::new();
    if let Some(s) = &status {
        pids.push(s.tray_pid);
        pids.extend(s.ffmpeg_pid);
    }
    let telemetry = sampler.sample(&pids, cfg.output_path());
    let recording = status.as_ref().map_or(false, |s| s.state == "recording");
    Ok(Snapshot {
        encode: if recording { recorder::read_progress() } else { None },
        buffer: if recording { recorder::buffer_state(&cfg) } else { Vec::new() },
        status,
        telemetry,
        clip_seconds: cfg.clip_seconds,
        fps: cfg.fps,
    })
}

#[tauri::command]
async fn scan_library(state: State<'_, AppState>) -> Res<ScanReport> {
    let cfg = Config::load();
    let ffmpeg = recorder::resolve_ffmpeg(&cfg);
    lock(&state.lib)?.scan(cfg.output_path(), &ffmpeg).map_err(e2s)
}

#[tauri::command]
async fn list_clips(state: State<'_, AppState>, query: Query) -> Res<Vec<Clip>> {
    lock(&state.lib)?.list(&query).map_err(e2s)
}

#[tauri::command]
async fn filters(state: State<'_, AppState>) -> Res<Filters> {
    lock(&state.lib)?.filters().map_err(e2s)
}

#[tauri::command]
async fn storage(state: State<'_, AppState>) -> Res<Storage> {
    lock(&state.lib)?.storage().map_err(e2s)
}

#[tauri::command]
async fn set_favorite(state: State<'_, AppState>, id: i64, favorite: bool) -> Res<()> {
    lock(&state.lib)?.set_favorite(id, favorite).map_err(e2s)
}

#[tauri::command]
async fn set_tags(state: State<'_, AppState>, id: i64, tags: Vec<String>) -> Res<()> {
    lock(&state.lib)?.set_tags(id, &tags).map_err(e2s)
}

#[tauri::command]
async fn rename_clip(state: State<'_, AppState>, id: i64, name: String) -> Res<String> {
    lock(&state.lib)?.rename(id, &name).map(|p| p.to_string_lossy().into_owned()).map_err(e2s)
}

#[tauri::command]
async fn delete_clip(state: State<'_, AppState>, id: i64) -> Res<()> {
    lock(&state.lib)?.delete(id).map_err(e2s)
}

/// Copies the chosen clips into a folder the person picked.
#[tauri::command]
async fn export_clips(state: State<'_, AppState>, ids: Vec<i64>, dir: String) -> Res<usize> {
    lock(&state.lib)?.export(&ids, std::path::Path::new(&dir)).map_err(e2s)
}

/// Cuts a clip to [start, end] seconds and saves the result next to it as a new clip.
#[tauri::command]
async fn trim_clip(state: State<'_, AppState>, id: i64, start: f64, end: f64, exact: bool) -> Res<String> {
    let src = lock(&state.lib)?.path(id).map_err(e2s)?;
    let cfg = Config::load();
    let ffmpeg = recorder::resolve_ffmpeg(&cfg);
    let mode = if exact { editor::TrimMode::Exact } else { editor::TrimMode::Instant };
    let out = tauri::async_runtime::spawn_blocking(move || editor::trim(&ffmpeg, &src, start, end, mode).map_err(e2s))
        .await
        .map_err(e2s)??;
    let _ = lock(&state.lib)?.scan(std::path::Path::new(&cfg.output_dir), &recorder::resolve_ffmpeg(&cfg));
    Ok(out.to_string_lossy().into_owned())
}

/// Makes a copy of a clip that fits Discord's upload limit (10 or 25 MB).
#[tauri::command]
async fn shrink_clip(state: State<'_, AppState>, id: i64, limit_mb: f64) -> Res<String> {
    if !(limit_mb >= 1.0 && limit_mb <= 500.0) {
        return Err("Pick a size between 1 and 500 MB".into());
    }
    let src = lock(&state.lib)?.path(id).map_err(e2s)?;
    let cfg = Config::load();
    let ffmpeg = recorder::resolve_ffmpeg(&cfg);
    let out = tauri::async_runtime::spawn_blocking(move || editor::shrink(&ffmpeg, &src, limit_mb).map_err(e2s))
        .await
        .map_err(e2s)??;
    let _ = lock(&state.lib)?.scan(std::path::Path::new(&cfg.output_dir), &recorder::resolve_ffmpeg(&cfg));
    Ok(out.to_string_lossy().into_owned())
}

/// Records a few seconds for real and reports what works. Takes the saved settings, not the live recorder's files.
#[tauri::command]
async fn run_test() -> Res<Vec<clipr_core::diagnose::Step>> {
    tauri::async_runtime::spawn_blocking(|| clipr_core::diagnose::run(&Config::load())).await.map_err(e2s)
}

#[tauri::command]
async fn reveal_clip(state: State<'_, AppState>, id: i64) -> Res<()> {
    let p: PathBuf = lock(&state.lib)?.path(id).map_err(e2s)?;
    #[cfg(windows)]
    {
        let _ = Command::new("explorer").arg(format!("/select,{}", p.display())).spawn();
    }
    #[cfg(not(windows))]
    {
        if let Some(dir) = p.parent() {
            sys::open_path(dir);
        }
    }
    Ok(())
}

#[tauri::command]
async fn get_config() -> Res<Config> {
    Ok(Config::load())
}

#[tauri::command]
async fn save_config(config: Config) -> Res<()> {
    let old = Config::load();
    config.save().map_err(e2s)?;
    if old.autostart != config.autostart {
        sys::set_autostart(config.autostart);
    }
    Ok(())
}

#[tauri::command]
async fn list_audio_devices() -> Res<Vec<String>> {
    let cfg = Config::load();
    Ok(devices::list_audio_devices(&recorder::resolve_ffmpeg(&cfg)))
}

#[tauri::command]
async fn detect_encoder() -> Res<Encoder> {
    let cfg = Config::load();
    Ok(devices::detect_encoder(&recorder::resolve_ffmpeg(&cfg)))
}

#[tauri::command]
async fn hotkey_valid(hotkey: String) -> bool {
    sys::hotkey_valid(&hotkey)
}

/// Asks the tray recorder to do something. Only the known commands are accepted.
#[tauri::command]
async fn send_command(name: String) -> Res<()> {
    match name.as_str() {
        "save" | "pause" => {
            status::send(&name);
            Ok(())
        }
        _ => Err("unknown command".into()),
    }
}

fn tray_running(sampler: &mut Sampler) -> bool {
    Status::read().map_or(false, |s| s.state != "stopped" && sampler.pid_alive(s.tray_pid))
}

fn start_tray() -> Res<()> {
    let exe = std::env::current_exe().map_err(e2s)?;
    let tray = exe.with_file_name(if cfg!(windows) { "clipr.exe" } else { "clipr" });
    if !tray.exists() {
        return Err("clipr.exe was not found next to this app".into());
    }
    Command::new(tray).arg("--tray").spawn().map(|_| ()).map_err(e2s)
}

#[tauri::command]
async fn launch_recorder(state: State<'_, AppState>) -> Res<()> {
    if tray_running(&mut *lock(&state.sampler)?) {
        return Ok(());
    }
    start_tray()
}

#[tauri::command]
async fn app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[tauri::command]
async fn discord_user() -> Option<DiscordUser> {
    discord::load()
}

/// Opens Discord in the browser and waits (up to 3 minutes) for the sign-in to finish.
#[tauri::command]
async fn discord_login(state: State<'_, AppState>) -> Res<DiscordUser> {
    let cfg = Config::load();
    let sb = discord::Supabase { url: cfg.supabase_url.trim().to_string(), anon_key: cfg.supabase_anon_key.trim().to_string() };
    if sb.url.is_empty() || sb.anon_key.is_empty() {
        return Err("Sign-in is not set up in this build yet".into());
    }
    let cancel = state.cancel_login.clone();
    tauri::async_runtime::spawn_blocking(move || discord::login(&sb, &|url| sys::open_url(url), &cancel).map_err(e2s))
        .await
        .map_err(e2s)?
}

#[tauri::command]
async fn discord_cancel(state: State<'_, AppState>) -> Res<()> {
    state.cancel_login.store(true, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
async fn discord_logout() -> Res<()> {
    discord::clear();
    Ok(())
}

fn update_repo(cfg: &Config) -> String {
    let r = cfg.update_repo.trim();
    if r.is_empty() { updater::DEFAULT_REPO.to_string() } else { r.to_string() }
}

#[tauri::command]
async fn check_update() -> Res<Option<UpdateInfo>> {
    let repo = update_repo(&Config::load());
    tauri::async_runtime::spawn_blocking(move || updater::check(updater::API_BASE, &repo, env!("CARGO_PKG_VERSION")).map_err(e2s))
        .await
        .map_err(e2s)?
}

/// Downloads the update, checks its signature, swaps the files in and restarts Clipr.
#[tauri::command]
async fn install_update(app: tauri::AppHandle, state: State<'_, AppState>, info: UpdateInfo) -> Res<()> {
    let dir = std::env::current_exe().map_err(e2s)?.parent().map(PathBuf::from).ok_or("cannot find the install folder")?;
    let zip = std::env::temp_dir().join(format!("clipr-update-{}.zip", info.version));
    let emitter = app.clone();
    let zip2 = zip.clone();
    tauri::async_runtime::spawn_blocking(move || -> Res<()> {
        let mut last = 101u64;
        let digest = updater::download(&info.asset_url, &zip2, &mut |done, total| {
            let pct = if total > 0 { done * 100 / total } else { 0 };
            if pct != last {
                last = pct;
                let _ = emitter.emit("update-progress", pct.min(99));
            }
        }, false)
        .map_err(e2s)?;
        let sig = updater::fetch_text(&info.sig_url, false).map_err(e2s)?;
        updater::verify(&digest, &sig, updater::PUBLIC_KEY).map_err(e2s)?;
        updater::install(&zip2, &dir).map_err(e2s)?;
        let _ = std::fs::remove_file(&zip2);
        Ok(())
    })
    .await
    .map_err(e2s)??;
    let _ = app.emit("update-progress", 100u32);

    // Hand over to the new version: stop the old recorder, start the new one, reopen the app.
    let tray_pid = Status::read().filter(|s| s.state != "stopped").map(|s| s.tray_pid);
    if let Some(pid) = tray_pid {
        status::send("quit");
        for _ in 0..40 {
            if !lock(&state.sampler)?.pid_alive(pid) {
                break;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }
    let exe = std::env::current_exe().map_err(e2s)?;
    let _ = start_tray();
    let _ = Command::new(exe).spawn();
    app.exit(0);
    Ok(())
}

fn main() {
    updater::cleanup_old();
    let lib = Library::open().expect("could not open the clip library");
    let mut sampler = Sampler::new();
    // Opening the app also starts the recorder if it isn't already running.
    if !tray_running(&mut sampler) {
        let _ = start_tray();
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        // Opening the app also makes sure the recorder is running; a second recorder exits at once.
        .setup(|_| {
            let _ = start_tray();
            Ok(())
        })
        .manage(AppState { lib: Mutex::new(lib), sampler: Mutex::new(sampler), cancel_login: Arc::new(AtomicBool::new(false)) })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            scan_library,
            list_clips,
            filters,
            storage,
            set_favorite,
            set_tags,
            rename_clip,
            delete_clip,
            reveal_clip,
            export_clips,
            trim_clip,
            shrink_clip,
            run_test,
            get_config,
            save_config,
            list_audio_devices,
            detect_encoder,
            hotkey_valid,
            send_command,
            launch_recorder,
            app_version,
            discord_user,
            discord_login,
            discord_cancel,
            discord_logout,
            check_update,
            install_update,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Clipr");
}
