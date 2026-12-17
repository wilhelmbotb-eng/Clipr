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

/// Games Clipr recognises out of the box, even when windowed: (exe name, display name).
pub const KNOWN: &[(&str, &str)] = &[
    ("fortniteclient-win64-shipping.exe", "Fortnite"),
    ("valorant-win64-shipping.exe", "Valorant"),
    ("cs2.exe", "Counter-Strike 2"),
    ("minecraft.windows.exe", "Minecraft"),
    ("r5apex.exe", "Apex Legends"),
    ("r5apex_dx12.exe", "Apex Legends"),
    ("rocketleague.exe", "Rocket League"),
    ("overwatch.exe", "Overwatch 2"),
    ("cod.exe", "Call of Duty"),
    ("modernwarfare.exe", "Call of Duty"),
    ("league of legends.exe", "League of Legends"),
    ("robloxplayerbeta.exe", "Roblox"),
];

/// "fortniteclient-win64-shipping.exe" -> "Fortnite"; unknown programs get a tidied-up exe name.
pub fn friendly_name(exe: &str) -> String {
    let e = exe.to_lowercase();
    if let Some((_, name)) = KNOWN.iter().find(|(x, _)| *x == e) {
        return (*name).to_string();
    }
    let stem = e.strip_suffix(".exe").unwrap_or(&e).replace(['_', '-'], " ");
    let mut out = String::new();
    for (i, w) in stem.split_whitespace().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let mut c = w.chars();
        if let Some(f) = c.next() {
            out.extend(f.to_uppercase());
            out.push_str(c.as_str());
        }
    }
    out
}

/// Known games and programs you listed always count. Ignored programs never do. Anything else counts if it covers its whole monitor.
pub fn is_game(exe: &str, fullscreen: bool, games: &[String], ignore: &[String]) -> bool {
    let e = exe.to_lowercase();
    if games.iter().any(|x| *x == e) || KNOWN.iter().any(|(x, _)| *x == e) {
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
    fn known_games_are_recognised_and_named() {
        assert!(is_game("RobloxPlayerBeta.exe", false, &l(""), &l("")));
        assert_eq!(friendly_name("FortniteClient-Win64-Shipping.exe"), "Fortnite");
        assert_eq!(friendly_name("some_cool-game.exe"), "Some Cool Game");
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
