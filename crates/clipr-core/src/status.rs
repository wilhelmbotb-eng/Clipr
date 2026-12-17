//! How the tray recorder and the desktop app talk to each other: a status file one way,
//! tiny "command" files the other way. No sockets, no background threads, nothing to keep alive.

use crate::config::Config;
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Status {
    /// recording | idle | paused | error | stopped
    pub state: String,
    pub message: String,
    /// Display name of the current game, if any.
    pub game: Option<String>,
    pub encoder: Option<String>,
    pub clip_seconds: u32,
    pub fps: u32,
    pub ffmpeg_pid: Option<u32>,
    pub tray_pid: u32,
    /// The hotkey the tray is listening for, and why it is not active if it is not.
    pub hotkey: String,
    pub hotkey_error: Option<String>,
    /// Name of the clip saved most recently, and how many were saved this session.
    pub last_saved: Option<String>,
    pub saved_count: u32,
    pub save_error: Option<String>,
}

impl Status {
    pub fn path() -> PathBuf {
        Config::dir().join("status.json")
    }

    pub fn write(&self) {
        let _ = fs::create_dir_all(Config::dir());
        if let Ok(s) = serde_json::to_string(self) {
            let _ = fs::write(Self::path(), s);
        }
    }

    pub fn read() -> Option<Status> {
        serde_json::from_str(&fs::read_to_string(Self::path()).ok()?).ok()
    }
}

pub fn progress_path() -> PathBuf {
    Config::dir().join("progress.txt")
}

fn cmd_path(name: &str) -> PathBuf {
    Config::dir().join(format!("cmd-{name}"))
}

/// Asks the tray recorder to do something ("save", "pause"). It checks once a second.
pub fn send(name: &str) {
    let _ = fs::create_dir_all(Config::dir());
    let _ = fs::write(cmd_path(name), b"");
}

/// Tray side: returns true once if the command was sent.
pub fn take(name: &str) -> bool {
    fs::remove_file(cmd_path(name)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_consumed_once() {
        send("unit-test-cmd");
        assert!(take("unit-test-cmd"));
        assert!(!take("unit-test-cmd"));
    }
}
