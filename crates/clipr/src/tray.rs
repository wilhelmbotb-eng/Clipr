//! The always-running part: a tray icon, a global hotkey and a supervised ffmpeg child.
//! The event loop sleeps between events and wakes every 2 s to check the foreground app,
//! ffmpeg and the config file.

use clipr_core::{
    config::{Config, Encoder, Mode},
    detect::{self, Gate},
    devices,
    recorder::{self, Recorder},
    status::{self, Status},
    sys,
};
use anyhow::Result;
use global_hotkey::{hotkey::HotKey, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::{
    path::PathBuf,
    process::Child,
    str::FromStr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant, SystemTime},
};
use tao::{
    event::{Event, StartCause},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
};
use tray_icon::{
    menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem},
    Icon, TrayIcon, TrayIconBuilder,
};

enum UserEvent {
    Menu(MenuEvent),
    Hotkey(GlobalHotKeyEvent),
    Saved(Result<PathBuf, String>),
}

struct Ids {
    save: MenuId,
    folder: MenuId,
    settings: MenuId,
    pause: MenuId,
    quit: MenuId,
}

struct App {
    cfg: Config,
    manager: GlobalHotKeyManager,
    hotkey: Option<HotKey>,
    rec: Option<Recorder>,
    gave_up: bool,
    paused: bool,
    gate: Gate,
    stamp: Option<SystemTime>,
    tray: Option<TrayIcon>,
    ids: Option<Ids>,
    pause_item: Option<MenuItem>,
    proxy: EventLoopProxy<UserEvent>,
    detected: Option<Encoder>,
    saving: Arc<AtomicBool>,
    settings: Option<Child>,
    status: String,
    open_on_start: bool,
    game_exe: Option<String>,
    last_pub: Option<Status>,
    /// 0 = as configured, 1 = gdigrab capture, 2 = gdigrab + CPU encoder. Moves up when ffmpeg dies at once.
    fallback: u8,
    hotkey_error: Option<String>,
    last_saved: Option<String>,
    saved_count: u32,
    save_error: Option<String>,
}

/// The Clipr mark on a dark tile, so it reads on light and dark taskbars. 32x32 RGBA, generated from the logo.
fn make_icon(_accent: [u8; 3]) -> Icon {
    Icon::from_rgba(include_bytes!("../assets/tray.rgba").to_vec(), 32, 32).expect("icon")
}

/// Last line ffmpeg wrote before it stopped, for a readable error.
fn ffmpeg_tail() -> String {
    std::fs::read_to_string(Config::dir().join("ffmpeg.log"))
        .ok()
        .and_then(|t| t.lines().rev().find(|l| !l.trim().is_empty()).map(|l| l.trim().to_string()))
        .unwrap_or_else(|| "see ffmpeg.log in the Clipr settings folder".into())
}

impl App {
    fn ffmpeg(&self) -> PathBuf {
        recorder::resolve_ffmpeg(&self.cfg)
    }

    fn set_status(&mut self, s: impl Into<String>) {
        let s = s.into();
        if s == self.status {
            return;
        }
        self.status = s;
        sys::log(&format!("status: {}", self.status));
        // The built-in settings window reads this file to show live state.
        let _ = std::fs::write(Config::dir().join("status.txt"), &self.status);
        self.publish();
        if let Some(t) = &self.tray {
            let _ = t.set_tooltip(Some(format!("Clipr - {}", self.status)));
        }
    }

    /// Writes status.json for the desktop app whenever something it shows has changed.
    fn publish(&mut self) {
        let state = if self.rec.is_some() {
            "recording"
        } else if self.paused {
            "paused"
        } else if self.gave_up {
            "error"
        } else {
            "idle"
        };
        let game = if self.rec.is_some() || self.gate.active {
            self.game_exe.as_deref().map(detect::friendly_name)
        } else {
            None
        };
        let st = Status {
            state: state.into(),
            message: self.status.clone(),
            game,
            encoder: self.rec.as_ref().map(|r| r.encoder.label().to_string()),
            clip_seconds: self.cfg.clip_seconds,
            fps: self.cfg.fps,
            ffmpeg_pid: self.rec.as_ref().map(|r| r.pid()),
            tray_pid: std::process::id(),
            hotkey: self.cfg.hotkey.clone(),
            hotkey_error: self.hotkey_error.clone(),
            last_saved: self.last_saved.clone(),
            saved_count: self.saved_count,
            save_error: self.save_error.clone(),
        };
        if self.last_pub.as_ref() != Some(&st) {
            st.write();
            self.last_pub = Some(st);
        }
    }

    fn register_hotkey(&mut self) {
        if let Some(h) = self.hotkey.take() {
            let _ = self.manager.unregister(h);
        }
        self.hotkey_error = match HotKey::from_str(&self.cfg.hotkey) {
            Ok(h) => match self.manager.register(h) {
                Ok(()) => {
                    self.hotkey = Some(h);
                    sys::log(&format!("hotkey {} registered", self.cfg.hotkey));
                    None
                }
                Err(e) => {
                    sys::log(&format!("hotkey {} failed: {e}", self.cfg.hotkey));
                    Some(format!("{} is already used by another program. Pick a different hotkey.", self.cfg.hotkey))
                }
            },
            Err(_) => Some(format!("{} is not a valid hotkey.", self.cfg.hotkey)),
        };
        self.publish();
    }

    fn start_recorder(&mut self) {
        self.rec = None; // Drop stops ffmpeg
        self.gave_up = false;
        let ffmpeg = self.ffmpeg();
        let mut cfg = self.cfg.clone();
        let mut enc = match cfg.encoder {
            Encoder::Auto => *self.detected.get_or_insert_with(|| devices::detect_encoder(&ffmpeg)),
            e => e,
        };
        if self.fallback >= 1 {
            cfg.capture = clipr_core::config::Capture::Gdigrab;
        }
        if self.fallback >= 2 {
            enc = Encoder::Cpu;
        }
        // A saved audio device that no longer exists makes ffmpeg fail with "Invalid argument",
        // and no clip would ever be possible. Drop audio devices that are not there (or all of them on the last fallback).
        if self.fallback >= 3 {
            cfg.game_audio.clear();
            cfg.mic.clear();
        } else if !cfg.game_audio.is_empty() || !cfg.mic.is_empty() {
            let present = devices::list_audio_devices(&ffmpeg);
            if !present.is_empty() {
                if !present.contains(&cfg.game_audio) {
                    cfg.game_audio.clear();
                }
                if !present.contains(&cfg.mic) {
                    cfg.mic.clear();
                }
            }
        }
        match Recorder::start(&cfg, &ffmpeg, enc) {
            Ok(r) => {
                self.rec = Some(r);
                let note = if self.fallback > 0 { " [compatibility mode]" } else { "" };
                self.set_status(format!("recording last {}s ({}){note}", self.cfg.clip_seconds, enc.label()));
            }
            Err(e) => {
                self.gave_up = true;
                self.set_status(format!("{e}"));
            }
        }
    }

    /// Single place that decides whether ffmpeg should be running right now.
    fn update_recording(&mut self) {
        let want = !self.paused && (self.cfg.mode == Mode::Always || self.gate.active);
        if want {
            if self.rec.is_none() && !self.gave_up {
                self.start_recorder();
            }
        } else {
            if self.rec.is_some() {
                self.rec = None; // stops ffmpeg: no GPU, no disk while idle
            }
            if !self.gave_up {
                self.set_status(if self.paused { "paused" } else { "idle, waiting for a game" });
            }
        }
    }

    fn init(&mut self) {
        let menu = Menu::new();
        let save = MenuItem::new("Save clip now", true, None);
        let folder = MenuItem::new("Open clips folder", true, None);
        let settings = MenuItem::new("Open Clipr", true, None);
        let pause = MenuItem::new("Pause recording", true, None);
        let quit = MenuItem::new("Quit Clipr", true, None);
        let _ = menu.append_items(&[
            &save,
            &folder,
            &settings,
            &pause,
            &PredefinedMenuItem::separator(),
            &quit,
        ]);
        self.ids = Some(Ids {
            save: save.id().clone(),
            folder: folder.id().clone(),
            settings: settings.id().clone(),
            pause: pause.id().clone(),
            quit: quit.id().clone(),
        });
        self.pause_item = Some(pause);
        self.tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Clipr - starting")
            .with_icon(make_icon(self.cfg.accent))
            .build()
            .map_err(|e| sys::log(&format!("tray icon failed: {e}")))
            .ok();
        sys::log("init done");
        self.register_hotkey();
        // Probe the GPU encoder once now, so starting a game never waits on it.
        if self.cfg.encoder == Encoder::Auto {
            let ffmpeg = self.ffmpeg();
            self.detected = Some(devices::detect_encoder(&ffmpeg));
        }
        self.observe_foreground();
        self.update_recording();
        self.publish();
        if self.open_on_start {
            self.open_settings();
        }
    }

    fn observe_foreground(&mut self) {
        let games = detect::split_list(&self.cfg.game_exes);
        let ignore = detect::split_list(&self.cfg.ignore_exes);
        let fg = sys::foreground();
        let game_now = fg
            .as_ref()
            .map(|(exe, full)| detect::is_game(exe, *full, &games, &ignore))
            .unwrap_or(false);
        if game_now {
            self.game_exe = fg.map(|(exe, _)| exe);
        }
        self.gate.update(game_now, Instant::now(), detect::GRACE);
        if !self.gate.active {
            self.game_exe = None;
        }
    }

    fn tick(&mut self) {
        // Commands from the desktop app.
        if status::take("save") {
            self.save_clip();
        }
        if status::take("pause") {
            self.toggle_pause();
        }
        if status::take("quit") {
            // Sent by the updater: a new version is about to take over.
            self.shutdown();
            std::process::exit(0);
        }

        // Pick up changes made in the settings window.
        let stamp = Config::mtime();
        if stamp != self.stamp {
            self.stamp = stamp;
            let new = Config::load();
            let restart = new.recording_differs(&self.cfg);
            let hotkey = new.hotkey != self.cfg.hotkey;
            let accent = new.accent != self.cfg.accent;
            self.cfg = new;
            if accent {
                if let Some(t) = &self.tray {
                    let _ = t.set_icon(Some(make_icon(self.cfg.accent)));
                }
            }
            if hotkey {
                self.register_hotkey();
            }
            if restart {
                self.detected = None;
                self.gave_up = false;
                self.fallback = 0;
                if self.rec.is_some() {
                    self.start_recorder();
                }
            }
        }

        self.observe_foreground();

        // Supervise ffmpeg. If it dies within seconds of starting, the settings are bad: don't loop.
        let mut died_fast = None;
        if let Some(r) = self.rec.as_mut() {
            if !r.is_alive() {
                died_fast = Some(r.started.elapsed() < Duration::from_secs(8));
            }
        }
        match died_fast {
            Some(true) if self.fallback < 3 => {
                // Probably the capture method or encoder does not work on this PC: try the safer one.
                self.fallback += 1;
                sys::log(&format!("ffmpeg died at once, retrying with fallback {}: {}", self.fallback, ffmpeg_tail()));
                self.start_recorder();
            }
            Some(true) => {
                self.rec = None;
                self.gave_up = true;
                self.set_status(format!("Recording could not start: {}", ffmpeg_tail()));
            }
            Some(false) => self.start_recorder(),
            None => {}
        }

        self.update_recording();
        self.publish();
    }

    fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        if let Some(p) = &self.pause_item {
            p.set_text(if self.paused { "Resume recording" } else { "Pause recording" });
        }
        self.gave_up = false;
        self.update_recording();
    }

    fn save_clip(&mut self) {
        if self.rec.is_none() {
            self.save_error = Some(if self.paused { "Recording is paused. Resume it first.".into() } else { "Not recording yet, so there is nothing to save.".into() });
            self.publish();
            return;
        }
        self.save_error = None;
        if self.saving.swap(true, Ordering::SeqCst) {
            return;
        }
        let cfg = self.cfg.clone();
        let ffmpeg = self.ffmpeg();
        let proxy = self.proxy.clone();
        let flag = self.saving.clone();
        let game = self.game_exe.as_deref().map(detect::friendly_name);
        std::thread::spawn(move || {
            let res = recorder::save_clip(&cfg, &ffmpeg, game.as_deref()).map_err(|e| format!("{e:#}"));
            flag.store(false, Ordering::SeqCst);
            let _ = proxy.send_event(UserEvent::Saved(res));
        });
    }

    fn open_settings(&mut self) {
        if let Some(c) = self.settings.as_mut() {
            if matches!(c.try_wait(), Ok(None)) {
                return; // already open
            }
        }
        self.settings = sys::open_dashboard();
    }

    /// Returns true when the app should quit.
    fn on_menu(&mut self, e: MenuEvent) -> bool {
        let Some(ids) = self.ids.as_ref() else { return false };
        if e.id == ids.save {
            self.save_clip();
        } else if e.id == ids.folder {
            let _ = std::fs::create_dir_all(self.cfg.output_path());
            sys::open_path(self.cfg.output_path());
        } else if e.id == ids.settings {
            self.open_settings();
        } else if e.id == ids.pause {
            self.toggle_pause();
        } else if e.id == ids.quit {
            return true;
        }
        false
    }

    fn shutdown(&mut self) {
        self.rec = None;
        if let Some(h) = self.hotkey.take() {
            let _ = self.manager.unregister(h);
        }
        let _ = std::fs::write(Config::dir().join("status.txt"), "Clipr is not running");
        Status { state: "stopped".into(), message: "Clipr is not running".into(), tray_pid: std::process::id(), ..Default::default() }.write();
        self.tray = None; // removes the icon immediately
    }
}

pub fn run(open_settings_on_start: bool) -> Result<()> {
    let cfg = Config::load_or_create();
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    {
        let p = proxy.clone();
        MenuEvent::set_event_handler(Some(move |e| {
            let _ = p.send_event(UserEvent::Menu(e));
        }));
    }
    {
        let p = proxy.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |e| {
            let _ = p.send_event(UserEvent::Hotkey(e));
        }));
    }

    let mut app = App {
        stamp: Config::mtime(),
        cfg,
        manager: GlobalHotKeyManager::new()?,
        hotkey: None,
        rec: None,
        gave_up: false,
        paused: false,
        gate: Gate::new(),
        tray: None,
        ids: None,
        pause_item: None,
        proxy,
        detected: None,
        saving: Arc::new(AtomicBool::new(false)),
        settings: None,
        status: String::new(),
        open_on_start: open_settings_on_start,
        game_exe: None,
        last_pub: None,
        fallback: 0,
        hotkey_error: None,
        last_saved: None,
        saved_count: 0,
        save_error: None,
    };

    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_secs(1));
        match event {
            Event::NewEvents(StartCause::Init) => app.init(),
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) => app.tick(),
            Event::UserEvent(UserEvent::Menu(e)) => {
                if app.on_menu(e) {
                    app.shutdown();
                    *flow = ControlFlow::Exit;
                }
            }
            Event::UserEvent(UserEvent::Hotkey(e)) => {
                if e.state == HotKeyState::Pressed && app.hotkey.map(|h| h.id()) == Some(e.id) {
                    app.save_clip();
                }
            }
            Event::UserEvent(UserEvent::Saved(res)) => match res {
                Ok(path) => {
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    if app.cfg.play_sound {
                        sys::beep();
                        sys::notify("Clip saved", &name);
                    }
                    app.last_saved = Some(name.clone());
                    app.saved_count += 1;
                    app.save_error = None;
                    app.set_status(format!("saved {name}"));
                    app.publish();
                }
                Err(e) => {
                    app.save_error = Some(e.clone());
                    app.set_status(format!("save failed: {e}"));
                    app.publish();
                }
            },
            _ => {}
        }
    });
}
