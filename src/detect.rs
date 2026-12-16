//! Decides when to record: only while a game is in the foreground, with a grace period so
//! alt-tabbing to Discord or a browser doesn't throw the buffer away.

use std::time::{Duration, Instant};

pub const GRACE: Duration = Duration::from_secs(15);

/// "a.exe, B.exe" -> ["a.exe", "b.exe"]
pub fn split_list(s: &str) -> Vec<String> {
    s.split(',')
        .map(|x| x.trim().to_lowercase())
        .filter(|x| !x.is_empty())
        .collect()
}

/// A program you listed always counts. Ignored programs never do. Anything else counts if it covers its whole monitor.
pub fn is_game(exe: &str, fullscreen: bool, games: &[String], ignore: &[String]) -> bool {
    let e = exe.to_lowercase();
    if games.iter().any(|x| *x == e) {
        return true;
    }
    if ignore.iter().any(|x| *x == e) {
        return false;
    }
    fullscreen
}

pub struct Gate {
    pub active: bool,
    last_seen: Option<Instant>,
}

impl Gate {
    pub fn new() -> Self {
        Self { active: false, last_seen: None }
    }

    /// Feed the latest observation; returns whether recording should be on.
    pub fn update(&mut self, game_now: bool, now: Instant, grace: Duration) -> bool {
        if game_now {
            self.last_seen = Some(now);
            self.active = true;
        } else if self.active {
            match self.last_seen {
                Some(t) if now.duration_since(t) < grace => {}
                _ => self.active = false,
            }
        }
        self.active
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(s: &str) -> Vec<String> {
        split_list(s)
    }

    #[test]
    fn fullscreen_unknown_app_is_a_game() {
        assert!(is_game("Game.exe", true, &l(""), &l("explorer.exe")));
        assert!(!is_game("Game.exe", false, &l(""), &l("explorer.exe")));
    }

    #[test]
    fn ignore_list_and_game_list() {
        assert!(!is_game("explorer.exe", true, &l(""), &l("explorer.exe")));
        assert!(!is_game("Chrome.exe", true, &l(""), &l("chrome.exe")));
        assert!(is_game("fortniteclient-win64-shipping.exe", false, &l("FortniteClient-Win64-Shipping.exe"), &l("")));
        assert!(is_game("chrome.exe", false, &l("chrome.exe"), &l("chrome.exe")));
    }

    #[test]
    fn gate_has_grace_period() {
        let t0 = Instant::now();
        let mut g = Gate::new();
        assert!(!g.update(false, t0, GRACE));
        assert!(g.update(true, t0, GRACE));
        assert!(g.update(false, t0 + Duration::from_secs(10), GRACE), "alt-tab must not stop recording");
        assert!(!g.update(false, t0 + Duration::from_secs(16), GRACE));
        assert!(g.update(true, t0 + Duration::from_secs(20), GRACE));
    }
}
