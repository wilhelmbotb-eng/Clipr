//! The recording engine.
//!
//! One ffmpeg process captures the screen, encodes on the GPU and writes a ring of 2-second
//! MPEG-TS segments to disk. Clipr itself does no video work: saving a clip just joins the newest
//! segments and remuxes them to MP4 without re-encoding, which takes a fraction of a second.

use crate::{
    config::{Capture, Config, Encoder},
    sys,
};
use anyhow::{bail, Context, Result};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Instant, SystemTime},
};

pub const SEG_SECS: u32 = 2;

/// Segments joined into a clip: enough to cover `clip_secs`, plus the one still being written.
pub fn segments_needed(clip_secs: u32) -> u32 {
    clip_secs.div_ceil(SEG_SECS) + 1
}

/// Size of the ring on disk. A few spare segments so a clip never reads one that is being overwritten.
pub fn segment_wrap(clip_secs: u32) -> u32 {
    segments_needed(clip_secs) + 4
}

pub fn resolve_ffmpeg(cfg: &Config) -> PathBuf {
    if !cfg.ffmpeg_path.trim().is_empty() {
        return PathBuf::from(cfg.ffmpeg_path.trim());
    }
    let name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        let p = dir.join(name);
        if p.exists() {
            return p;
        }
    }
    PathBuf::from(name)
}

/// (track title, device name) for each enabled audio source, game audio first.
fn audio_sources(cfg: &Config) -> Vec<(&'static str, String)> {
    let mut v = Vec::new();
    if !cfg.game_audio.trim().is_empty() {
        v.push(("Game audio", cfg.game_audio.clone()));
    }
    if !cfg.mic.trim().is_empty() {
        v.push(("Microphone", cfg.mic.clone()));
    }
    v
}

fn push(a: &mut Vec<String>, xs: &[&str]) {
    a.extend(xs.iter().map(|s| s.to_string()));
}

/// ffmpeg input arguments: video input is always input 0, audio inputs follow.
pub fn input_args(cfg: &Config) -> Vec<String> {
    let mut a = input_args_video(cfg);
    a.extend(input_args_audio(cfg));
    a
}

/// Just the screen input (input 0).
pub fn input_args_video(cfg: &Config) -> Vec<String> {
    let mut a = Vec::new();
    match cfg.capture {
        Capture::Ddagrab => {
            push(&mut a, &["-f", "lavfi", "-i"]);
            a.push(format!(
                "ddagrab=output_idx={}:framerate={}:draw_mouse={}",
                cfg.monitor,
                cfg.fps,
                if cfg.cursor { 1 } else { 0 }
            ));
        }
        Capture::Gdigrab => {
            push(&mut a, &["-f", "gdigrab", "-framerate"]);
            a.push(cfg.fps.to_string());
            push(&mut a, &["-draw_mouse", if cfg.cursor { "1" } else { "0" }, "-i", "desktop"]);
        }
    }
    a
}

fn input_args_audio(cfg: &Config) -> Vec<String> {
    let mut a = Vec::new();
    for (_, dev) in audio_sources(cfg) {
        push(
            &mut a,
            &[
                "-thread_queue_size",
                "1024",
                "-use_wallclock_as_timestamps",
                "1",
                "-f",
                "dshow",
                "-audio_buffer_size",
                "50",
                "-i",
            ],
        );
        a.push(format!("audio={dev}"));
    }
    a
}

/// Mapping, filters, encoder and the segment ring. `hw_frames` says the video input delivers
/// GPU (d3d11) frames, which only ddagrab does.
pub fn output_args(
    cfg: &Config,
    enc: Encoder,
    hw_frames: bool,
    audio_titles: &[&str],
    buf_dir: &Path,
) -> Vec<String> {
    let mut a = Vec::new();
    push(&mut a, &["-map", "0:v"]);
    for i in 0..audio_titles.len() {
        a.push("-map".into());
        a.push(format!("{}:a", i + 1));
    }

    // NVENC can eat d3d11 frames directly, so the picture never leaves the GPU.
    // Everything else (and any downscale) goes through a CPU copy.
    let direct = hw_frames && cfg.height == 0 && enc == Encoder::Nvenc;
    if !direct {
        let mut f: Vec<String> = Vec::new();
        if hw_frames {
            f.push("hwdownload".into());
            f.push("format=bgra".into());
        }
        if cfg.height > 0 {
            f.push(format!("scale=-2:{}", cfg.height));
        }
        f.push(format!("format={}", if enc == Encoder::Cpu { "yuv420p" } else { "nv12" }));
        a.push("-vf".into());
        a.push(f.join(","));
    }

    match enc {
        Encoder::Nvenc => push(&mut a, &["-c:v", "h264_nvenc", "-preset", "p4", "-rc", "vbr", "-forced-idr", "1"]),
        Encoder::Amf => push(&mut a, &["-c:v", "h264_amf", "-usage", "lowlatency", "-quality", "balanced", "-rc", "vbr_peak"]),
        Encoder::Qsv => push(&mut a, &["-c:v", "h264_qsv", "-preset", "veryfast"]),
        Encoder::Cpu | Encoder::Auto => push(&mut a, &["-c:v", "libx264", "-preset", "veryfast"]),
    }
    let b = cfg.bitrate_mbps.max(1);
    a.push("-b:v".into());
    a.push(format!("{b}M"));
    a.push("-maxrate".into());
    a.push(format!("{}M", b + b / 4 + 1));
    a.push("-bufsize".into());
    a.push(format!("{}M", b * 2));

    // A keyframe exactly every segment, so every segment starts cleanly and clips never begin mid-GOP.
    a.push("-g".into());
    a.push((cfg.fps * SEG_SECS).to_string());
    a.push("-force_key_frames".into());
    a.push(format!("expr:gte(t,n_forced*{SEG_SECS})"));

    if !audio_titles.is_empty() {
        push(&mut a, &["-c:a", "aac", "-b:a", "160k", "-ar", "48000"]);
        for (i, t) in audio_titles.iter().enumerate() {
            a.push(format!("-metadata:s:a:{i}"));
            a.push(format!("title={t}"));
        }
    }

    push(&mut a, &["-f", "segment", "-segment_format", "mpegts", "-segment_time"]);
    a.push(SEG_SECS.to_string());
    a.push("-segment_wrap".into());
    a.push(segment_wrap(cfg.clip_seconds).to_string());
    a.push(buf_dir.join("seg%03d.ts").to_string_lossy().into_owned());
    a
}

pub fn record_args(cfg: &Config, enc: Encoder) -> Vec<String> {
    let mut a = Vec::new();
    push(&mut a, &["-hide_banner", "-loglevel", "warning", "-nostats", "-y"]);
    // Live fps / bitrate / dropped frames for the dashboard, written every 2 s.
    push(&mut a, &["-stats_period", "2", "-progress"]);
    a.push(crate::status::progress_path().to_string_lossy().into_owned());
    a.extend(input_args(cfg));
    let sources = audio_sources(cfg);
    let titles: Vec<&str> = sources.iter().map(|(t, _)| *t).collect();
    a.extend(output_args(cfg, enc, cfg.capture == Capture::Ddagrab, &titles, cfg.buffer_path()));
    a
}

fn clear_segments(dir: &Path) {
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.starts_with("seg") && n.ends_with(".ts") {
                let _ = fs::remove_file(e.path());
            }
        }
    }
}

#[derive(serde::Serialize, Clone, Debug, Default, PartialEq)]
pub struct EncodeStats {
    pub fps: f32,
    pub bitrate_kbps: f32,
    pub dropped: u64,
    pub speed: f32,
    pub frames: u64,
}

/// Parses ffmpeg's `-progress` output and returns the most recent complete block.
pub fn parse_progress(text: &str) -> Option<EncodeStats> {
    let mut cur = EncodeStats::default();
    let mut last = None;
    for line in text.lines() {
        let Some((k, v)) = line.trim().split_once('=') else { continue };
        let v = v.trim();
        match k {
            "frame" => cur.frames = v.parse().unwrap_or(0),
            "fps" => cur.fps = v.parse().unwrap_or(0.0),
            "bitrate" => cur.bitrate_kbps = v.trim_end_matches("kbits/s").trim().parse().unwrap_or(0.0),
            "drop_frames" => cur.dropped = v.parse().unwrap_or(0),
            "speed" => cur.speed = v.trim_end_matches('x').trim().parse().unwrap_or(0.0),
            "progress" => {
                last = Some(cur.clone());
                cur = EncodeStats::default();
            }
            _ => {}
        }
    }
    last
}

pub fn read_progress() -> Option<EncodeStats> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = fs::File::open(crate::status::progress_path()).ok()?;
    let len = f.metadata().ok()?.len();
    if len > 4096 {
        f.seek(SeekFrom::Start(len - 4096)).ok()?;
    }
    let mut s = String::new();
    f.read_to_string(&mut s).ok().or_else(|| None)?;
    parse_progress(&s)
}

#[derive(serde::Serialize, Clone, Debug)]
pub struct SegInfo {
    pub age_ms: u64,
    pub bytes: u64,
}

/// What is in the rolling buffer right now, oldest first. Drives the dashboard's buffer ribbon.
pub fn buffer_state(cfg: &Config) -> Vec<SegInfo> {
    let now = SystemTime::now();
    let mut v: Vec<(SystemTime, u64)> = fs::read_dir(cfg.buffer_path())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.starts_with("seg") && n.ends_with(".ts")
        })
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            (m.len() > 0).then(|| (m.modified().ok().unwrap_or(SystemTime::UNIX_EPOCH), m.len()))
        })
        .collect();
    v.sort_by_key(|s| s.0);
    v.into_iter()
        .map(|(t, b)| SegInfo { age_ms: now.duration_since(t).unwrap_or_default().as_millis() as u64, bytes: b })
        .collect()
}

pub struct Recorder {
    child: Child,
    pub encoder: Encoder,
    pub started: Instant,
}

impl Recorder {
    pub fn start(cfg: &Config, ffmpeg: &Path, enc: Encoder) -> Result<Self> {
        let buf = cfg.buffer_path();
        fs::create_dir_all(buf).context("cannot create the buffer folder")?;
        clear_segments(buf);

        let args = record_args(cfg, enc);
        fs::create_dir_all(Config::dir())?;
        let log = fs::File::create(Config::dir().join("ffmpeg.log")).ok();
        if let Some(mut l) = log.as_ref().and_then(|f| f.try_clone().ok()) {
            let _ = writeln!(l, "{} {}\n", ffmpeg.display(), args.join(" "));
        }

        let mut cmd = Command::new(ffmpeg);
        cmd.args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log.map(Stdio::from).unwrap_or_else(Stdio::null));
        let child = sys::hide(&mut cmd)
            .spawn()
            .with_context(|| format!("could not start {} - put ffmpeg.exe next to clipr.exe", ffmpeg.display()))?;
        sys::assign_to_job(&child);
        Ok(Self { child, encoder: enc, started: Instant::now() })
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Joins the newest segments and remuxes them to an MP4. No re-encoding, so it is near-instant.
pub fn save_clip(cfg: &Config, ffmpeg: &Path, game: Option<&str>) -> Result<PathBuf> {
    let dir = cfg.buffer_path();
    let mut segs: Vec<(SystemTime, PathBuf)> = fs::read_dir(dir)
        .context("buffer folder missing")?
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.starts_with("seg") && n.ends_with(".ts")
        })
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            (m.len() > 0).then(|| (m.modified().ok().unwrap_or(SystemTime::UNIX_EPOCH), e.path()))
        })
        .collect();
    segs.sort_by_key(|s| s.0);
    let need = segments_needed(cfg.clip_seconds) as usize;
    let take = segs.split_off(segs.len().saturating_sub(need));
    if take.is_empty() {
        bail!("nothing recorded yet");
    }

    // MPEG-TS can be concatenated byte for byte; timestamps stay continuous across segments.
    let joined = dir.join("join.tmp.ts");
    {
        let mut out = fs::File::create(&joined)?;
        for (_, p) in &take {
            out.write_all(&fs::read(p)?)?;
        }
    }

    fs::create_dir_all(cfg.output_path()).context("cannot create the clips folder")?;
    let out = cfg
        .output_path()
        .join(format!("Clip {}.mp4", chrono::Local::now().format("%Y-%m-%d %H-%M-%S")));
    // The game name goes next to the clip first, so the library never sees a clip without it.
    crate::library::write_sidecar(&out, game);
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(&joined)
        .args(["-map", "0", "-c", "copy", "-avoid_negative_ts", "make_zero", "-movflags", "+faststart"])
        .arg(&out)
        .stdin(Stdio::null());
    let res = sys::hide(&mut cmd).output();
    let _ = fs::remove_file(&joined);
    let res = res.context("could not run ffmpeg")?;
    if !res.status.success() {
        let _ = fs::remove_file(crate::library::sidecar_path(&out));
        bail!("remux failed: {}", String::from_utf8_lossy(&res.stderr).trim());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_progress_blocks() {
        let t = "frame=100\nfps=59.90\nbitrate=19876.5kbits/s\ndrop_frames=2\nspeed=1.00x\nprogress=continue\nframe=220\nfps=60.00\nbitrate=N/A\ndrop_frames=3\nspeed=0.99x\nprogress=continue\nframe=3";
        let s = parse_progress(t).unwrap();
        assert_eq!(s.frames, 220);
        assert_eq!(s.dropped, 3);
        assert!((s.fps - 60.0).abs() < 0.01 && (s.speed - 0.99).abs() < 0.01);
        assert_eq!(parse_progress("frame=1"), None);
    }

    #[test]
    fn segment_math() {
        assert_eq!(segments_needed(30), 16);
        assert_eq!(segments_needed(31), 17);
        assert!(segment_wrap(30) > segments_needed(30));
    }

    #[test]
    fn nvenc_stays_on_gpu() {
        let cfg = Config::default();
        let a = output_args(&cfg, Encoder::Nvenc, true, &[], Path::new("buf"));
        assert!(a.iter().any(|x| x == "h264_nvenc"));
        assert!(!a.iter().any(|x| x == "-vf"), "native NVENC must not download frames");
    }

    #[test]
    fn other_encoders_download_frames() {
        let cfg = Config::default();
        let a = output_args(&cfg, Encoder::Amf, true, &[], Path::new("buf"));
        let vf = a.iter().position(|x| x == "-vf").unwrap();
        assert!(a[vf + 1].starts_with("hwdownload,format=bgra"));
    }

    #[test]
    fn downscale_and_audio_tracks() {
        let mut cfg = Config::default();
        cfg.height = 1080;
        let a = output_args(&cfg, Encoder::Cpu, false, &["Game audio", "Microphone"], Path::new("buf"));
        let vf = a.iter().position(|x| x == "-vf").unwrap();
        assert_eq!(a[vf + 1], "scale=-2:1080,format=yuv420p");
        assert_eq!(a.iter().filter(|x| matches!(x.as_str(), "1:a" | "2:a")).count(), 2);
    }

    /// Real end-to-end check of the ring buffer + clip saving, using synthetic video/audio.
    #[test]
    fn rolling_buffer_saves_clip() {
        if Command::new("ffmpeg").arg("-version").output().is_err() {
            eprintln!("ffmpeg not installed, skipping");
            return;
        }
        let tmp = std::env::temp_dir().join(format!("clipr-test-{}", std::process::id()));
        let buf = tmp.join("buf");
        fs::create_dir_all(&buf).unwrap();
        let mut cfg = Config::default();
        cfg.clip_seconds = 4;
        cfg.fps = 30;
        cfg.encoder = Encoder::Cpu;
        cfg.buffer_dir = buf.to_string_lossy().into_owned();
        cfg.output_dir = tmp.join("out").to_string_lossy().into_owned();

        let mut args: Vec<String> = Vec::new();
        push(&mut args, &["-hide_banner", "-loglevel", "error", "-y"]);
        push(&mut args, &["-re", "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30"]);
        push(&mut args, &["-re", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"]);
        push(&mut args, &["-re", "-f", "lavfi", "-i", "sine=frequency=880:sample_rate=48000"]);
        args.extend(output_args(&cfg, Encoder::Cpu, false, &["Game audio", "Microphone"], &buf));
        let mut child = Command::new("ffmpeg").args(&args).stdin(Stdio::null()).spawn().unwrap();

        std::thread::sleep(std::time::Duration::from_secs(11));
        let clip = save_clip(&cfg, Path::new("ffmpeg"), Some("Test Game"));
        let _ = child.kill();
        let _ = child.wait();
        let clip = clip.expect("save_clip failed");

        let info = Command::new("ffmpeg").arg("-i").arg(&clip).output().unwrap();
        let text = String::from_utf8_lossy(&info.stderr).into_owned();
        let dur = text
            .lines()
            .find_map(|l| l.trim().strip_prefix("Duration: "))
            .map(|d| {
                let t: Vec<f64> = d[..11].split(':').map(|x| x.parse().unwrap()).collect();
                t[0] * 3600.0 + t[1] * 60.0 + t[2]
            })
            .expect("no duration");
        eprintln!("clip duration {dur:.2}s\n{text}");
        assert!((3.5..=7.5).contains(&dur), "unexpected clip length {dur}");
        assert_eq!(text.matches("Audio:").count(), 2, "expected two audio tracks");
        let _ = fs::remove_dir_all(&tmp);
    }
}
