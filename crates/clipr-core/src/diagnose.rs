//! "Test recording": records a few seconds for real, off to the side of the live recorder, and
//! reports what works and what does not. It never touches the live buffer, ffmpeg.log or progress.txt.
use crate::{
    config::{Capture, Config, Encoder},
    devices, library::parse_probe, recorder, status::Status, sys,
};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Step {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

fn step(name: &str, ok: bool, detail: impl Into<String>) -> Step {
    Step { name: name.into(), ok, detail: detail.into() }
}

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let p = std::env::temp_dir().join(format!("clipr-test-{}-{n}", std::process::id()));
        let _ = fs::create_dir_all(&p);
        Scratch(p)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Records `secs` seconds from `inputs` into `dir` using the real output settings.
/// Returns the longest duration found in the segments, or the last line of ffmpeg's complaint.
pub fn encode_probe(ffmpeg: &Path, cfg: &Config, inputs: &[String], hw: bool, enc: Encoder, dir: &Path, secs: u32) -> Result<f64, String> {
    let mut args: Vec<String> = ["-hide_banner", "-loglevel", "error", "-nostats", "-nostdin", "-y"].iter().map(|s| s.to_string()).collect();
    args.extend(inputs.iter().cloned());
    args.extend(["-t".to_string(), secs.to_string()]);
    args.extend(recorder::output_args(cfg, enc, hw, &[], dir));
    // -t is an output option, so it has to sit before the output file: move it after the mapping.
    let mut cmd = Command::new(ffmpeg);
    cmd.args(&args).stdin(Stdio::null());
    let out = sys::hide(&mut cmd).output().map_err(|e| format!("could not start ffmpeg: {e}"))?;
    let err = String::from_utf8_lossy(&out.stderr);
    let last = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string();
    let mut best = 0.0f64;
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            if e.metadata().map(|m| m.len()).unwrap_or(0) == 0 {
                continue;
            }
            let mut c = Command::new(ffmpeg);
            c.arg("-hide_banner").arg("-i").arg(e.path()).stdin(Stdio::null());
            if let Ok(o) = sys::hide(&mut c).output() {
                best = best.max(parse_probe(&String::from_utf8_lossy(&o.stderr)).0);
            }
        }
    }
    if best > 0.0 {
        Ok(best)
    } else if !last.is_empty() {
        Err(last)
    } else if out.status.success() {
        Err("ffmpeg ran but wrote no video".into())
    } else {
        Err(format!("ffmpeg exited with {}", out.status))
    }
}

pub fn run(cfg: &Config) -> Vec<Step> {
    let mut steps = Vec::new();
    let ffmpeg = recorder::resolve_ffmpeg(cfg);

    let mut v = Command::new(&ffmpeg);
    v.arg("-version").stdin(Stdio::null());
    let ver = sys::hide(&mut v).output().ok().filter(|o| o.status.success());
    match ver {
        Some(o) => {
            let l = String::from_utf8_lossy(&o.stdout).lines().next().unwrap_or("ffmpeg").to_string();
            steps.push(step("Video engine (ffmpeg)", true, l));
        }
        None => {
            steps.push(step("Video engine (ffmpeg)", false, format!("Could not run {}. Put ffmpeg.exe next to clipr.exe.", ffmpeg.display())));
            return steps;
        }
    }

    let enc = if cfg.encoder == Encoder::Auto { devices::detect_encoder(&ffmpeg) } else { cfg.encoder };
    steps.push(step("Encoder", true, enc.label()));

    let present = devices::list_audio_devices(&ffmpeg);
    for (what, dev) in [("Game audio", &cfg.game_audio), ("Microphone", &cfg.mic)] {
        if !dev.trim().is_empty() && !present.is_empty() && !present.contains(dev) {
            steps.push(step(what, false, format!("The saved device \"{dev}\" was not found, so Clipr records without it.")));
        }
    }

    // Same attempts the tray makes: configured capture, then GDI capture, then GDI + CPU.
    let mut plans: Vec<(Capture, Encoder, &str)> = vec![(cfg.capture, enc, "")];
    if cfg.capture == Capture::Ddagrab {
        plans.push((Capture::Gdigrab, enc, " (compatibility capture)"));
    }
    if enc != Encoder::Cpu {
        plans.push((Capture::Gdigrab, Encoder::Cpu, " (compatibility capture, CPU encoder)"));
    }
    let mut fails = Vec::new();
    let mut worked = false;
    for (cap, e, note) in plans {
        let mut c = cfg.clone();
        c.capture = cap;
        let scratch = Scratch::new();
        match encode_probe(&ffmpeg, &c, &recorder::input_args_video(&c), cap == Capture::Ddagrab, e, &scratch.0, 4) {
            Ok(d) => {
                steps.push(step("Screen capture and encoding", true, format!("Recorded {d:.1} s with {}{note}", e.label())));
                if !note.is_empty() {
                    steps.push(step("Recommendation", false, "The fast capture failed on this PC, so Clipr will run in compatibility mode. Updating your graphics driver may fix it."));
                }
                worked = true;
                break;
            }
            Err(msg) => fails.push(format!("{}{note}: {msg}", e.label())),
        }
    }
    if !worked {
        steps.push(step("Screen capture and encoding", false, fails.join("  |  ")));
    }

    match Status::read().filter(|s| s.state != "stopped") {
        Some(s) => {
            steps.push(step("Recorder (tray icon)", true, format!("{}: {}", s.state, s.message)));
            if s.hotkey.is_empty() {
                steps.push(step("Hotkey", false, "The recorder has not registered a hotkey yet."));
            } else if let Some(err) = s.hotkey_error {
                steps.push(step("Hotkey", false, format!("{} is not active: {err}", s.hotkey)));
            } else {
                steps.push(step("Hotkey", true, format!("{} is active", s.hotkey)));
            }
        }
        None => steps.push(step("Recorder (tray icon)", false, "The recorder is not running. Use Start recorder on the Home page.")),
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has_ffmpeg() -> bool {
        Command::new("ffmpeg").arg("-version").output().is_ok()
    }

    #[test]
    fn encode_probe_records_real_video() {
        if !has_ffmpeg() {
            return;
        }
        let s = Scratch::new();
        let cfg = Config::default();
        let inputs: Vec<String> = ["-f", "lavfi", "-i", "testsrc=size=320x180:rate=30"].iter().map(|x| x.to_string()).collect();
        let d = encode_probe(Path::new("ffmpeg"), &cfg, &inputs, false, Encoder::Cpu, &s.0, 3).unwrap();
        assert!(d > 1.0, "duration {d}");
    }

    #[test]
    fn encode_probe_reports_ffmpeg_errors() {
        if !has_ffmpeg() {
            return;
        }
        let s = Scratch::new();
        let cfg = Config::default();
        let inputs: Vec<String> = ["-f", "lavfi", "-i", "nosuchfilter=1"].iter().map(|x| x.to_string()).collect();
        let e = encode_probe(Path::new("ffmpeg"), &cfg, &inputs, false, Encoder::Cpu, &s.0, 2).unwrap_err();
        assert!(!e.is_empty());
    }

    #[test]
    fn missing_ffmpeg_stops_early() {
        let mut cfg = Config::default();
        cfg.ffmpeg_path = "/definitely/not/here/ffmpeg".into();
        let steps = run(&cfg);
        assert_eq!(steps.len(), 1);
        assert!(!steps[0].ok);
    }
}
