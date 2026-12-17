use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Encoder {
    /// Probe the GPU at startup: NVENC, then AMF, then Quick Sync, then CPU.
    #[default]
    Auto,
    Nvenc,
    Amf,
    Qsv,
    Cpu,
}

impl Encoder {
    pub const ALL: [Encoder; 5] = [
        Encoder::Auto,
        Encoder::Nvenc,
        Encoder::Amf,
        Encoder::Qsv,
        Encoder::Cpu,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Encoder::Auto => "Auto-detect",
            Encoder::Nvenc => "NVIDIA NVENC",
            Encoder::Amf => "AMD AMF",
            Encoder::Qsv => "Intel Quick Sync",
            Encoder::Cpu => "CPU (x264)",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Capture {
    /// DXGI desktop duplication, frames stay on the GPU. Fastest.
    #[default]
    Ddagrab,
    /// Old GDI capture. Slow, but works everywhere.
    Gdigrab,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Record only while a game is in the foreground. Idle otherwise: no GPU, no disk.
    #[default]
    Games,
    /// Always keep the replay buffer running.
    Always,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Config {
    pub mode: Mode,
    /// Comma-separated exe names that always count as a game (for windowed games).
    pub game_exes: String,
    /// Comma-separated exe names that never count, even when fullscreen.
    pub ignore_exes: String,
    /// Global hotkey that saves the clip, e.g. "Alt+F10".
    pub hotkey: String,
    /// How many seconds each saved clip contains.
    pub clip_seconds: u32,
    pub fps: u32,
    pub bitrate_mbps: u32,
    /// Output height in pixels, 0 = native resolution.
    pub height: u32,
    pub encoder: Encoder,
    pub capture: Capture,
    /// Which monitor to capture (0 = primary). Only used by ddagrab.
    pub monitor: u32,
    pub cursor: bool,
    /// DirectShow audio device name for game/desktop audio ("" = off).
    pub game_audio: String,
    /// DirectShow audio device name for the microphone ("" = off).
    pub mic: String,
    pub output_dir: String,
    pub buffer_dir: String,
    /// Path to ffmpeg. Empty = ffmpeg.exe next to clipr.exe, then PATH.
    pub ffmpeg_path: String,
    pub accent: [u8; 3],
    pub play_sound: bool,
    pub autostart: bool,
    /// Discord application (client) ID used for "Sign in with Discord".
    pub discord_client_id: String,
    pub auto_update_check: bool,
    /// GitHub "owner/repo" that publishes releases. Empty = the official one.
    pub update_repo: String,
}

impl Default for Config {
    fn default() -> Self {
        let videos = directories::UserDirs::new()
            .and_then(|d| d.video_dir().map(|p| p.to_path_buf()))
            .unwrap_or_else(std::env::temp_dir);
        Self {
            mode: Mode::Games,
            game_exes: String::new(),
            ignore_exes: "explorer.exe, chrome.exe, msedge.exe, firefox.exe, vlc.exe, clipr.exe, applicationframehost.exe, searchhost.exe, shellexperiencehost.exe".into(),
            hotkey: "Alt+F10".into(),
            clip_seconds: 30,
            fps: 60,
            bitrate_mbps: 20,
            height: 0,
            encoder: Encoder::Auto,
            capture: Capture::Ddagrab,
            monitor: 0,
            cursor: true,
            game_audio: String::new(),
            mic: String::new(),
            output_dir: videos.join("Clipr").to_string_lossy().into_owned(),
            buffer_dir: std::env::temp_dir()
                .join("clipr-buffer")
                .to_string_lossy()
                .into_owned(),
            ffmpeg_path: String::new(),
            accent: [255, 196, 0],
            play_sound: true,
            autostart: false,
            discord_client_id: String::new(),
            auto_update_check: true,
            update_repo: String::new(),
        }
    }
}

impl Config {
    pub fn dir() -> PathBuf {
        directories::BaseDirs::new()
            .map(|b| b.config_dir().join("Clipr"))
            .unwrap_or_else(|| PathBuf::from("."))
    }

    pub fn path() -> PathBuf {
        Self::dir().join("config.toml")
    }

    pub fn mtime() -> Option<SystemTime> {
        fs::metadata(Self::path()).and_then(|m| m.modified()).ok()
    }

    /// Reads the config; falls back to defaults if missing or broken.
    pub fn load() -> Self {
        fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// Like `load`, but writes the defaults to disk on first run so the file can be edited by hand.
    pub fn load_or_create() -> Self {
        let cfg = Self::load();
        if !Self::path().exists() {
            let _ = cfg.save();
        }
        cfg
    }

    pub fn save(&self) -> Result<()> {
        fs::create_dir_all(Self::dir())?;
        fs::write(Self::path(), toml::to_string_pretty(self)?)?;
        Ok(())
    }

    /// True if going from `old` to `self` requires restarting the capture process.
    /// Theme, sound, autostart and hotkey changes don't.
    pub fn recording_differs(&self, old: &Config) -> bool {
        let mut a = self.clone();
        a.accent = old.accent;
        a.play_sound = old.play_sound;
        a.autostart = old.autostart;
        a.discord_client_id = old.discord_client_id.clone();
        a.auto_update_check = old.auto_update_check;
        a.update_repo = old.update_repo.clone();
        a.hotkey = old.hotkey.clone();
        a.mode = old.mode;
        a.game_exes = old.game_exes.clone();
        a.ignore_exes = old.ignore_exes.clone();
        a != *old
    }

    pub fn output_path(&self) -> &Path {
        Path::new(&self.output_dir)
    }

    pub fn buffer_path(&self) -> &Path {
        Path::new(&self.buffer_dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let c = Config::default();
        let s = toml::to_string_pretty(&c).unwrap();
        let back: Config = toml::from_str(&s).unwrap();
        assert_eq!(c, back);
    }

    #[test]
    fn partial_file_uses_defaults() {
        let c: Config = toml::from_str("clip_seconds = 45\nencoder = \"nvenc\"").unwrap();
        assert_eq!(c.clip_seconds, 45);
        assert_eq!(c.encoder, Encoder::Nvenc);
        assert_eq!(c.fps, 60);
    }

    #[test]
    fn theme_change_does_not_restart_recorder() {
        let a = Config::default();
        let mut b = a.clone();
        b.accent = [1, 2, 3];
        b.hotkey = "Ctrl+K".into();
        assert!(!b.recording_differs(&a));
        b.fps = 30;
        assert!(b.recording_differs(&a));
    }
}
