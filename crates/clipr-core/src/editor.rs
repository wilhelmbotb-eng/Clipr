//! Clip editing. Right now: trimming a clip to a start and end time.
use crate::{library::sidecar_path, sys};
use anyhow::{bail, Context, Result};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrimMode {
    /// Re-encodes, so the cut lands on the exact frame. Takes a few seconds.
    Exact,
    /// Copies the streams without re-encoding. Instant and lossless, but cuts at the nearest keyframe (up to 2 s off in Clipr clips).
    Instant,
}

/// First free `<stem> (trim).mp4`, `<stem> (trim 2).mp4`, ... next to the source.
pub fn trim_target(src: &Path) -> PathBuf {
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Clip".into());
    let dir = src.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut n = 1;
    loop {
        let name = if n == 1 { format!("{stem} (trim).mp4") } else { format!("{stem} (trim {n}).mp4") };
        let p = dir.join(name);
        if !p.exists() {
            return p;
        }
        n += 1;
    }
}

pub fn trim_args(src: &Path, dst: &Path, start: f64, end: f64, mode: TrimMode) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-loglevel", "error", "-nostdin", "-y"].iter().map(|s| s.to_string()).collect();
    a.extend(["-ss".into(), format!("{start:.3}"), "-to".into(), format!("{end:.3}"), "-i".into(), src.to_string_lossy().into_owned()]);
    // -map 0 keeps both audio tracks (game and microphone).
    a.extend(["-map".into(), "0".into()]);
    match mode {
        TrimMode::Exact => a.extend(
            ["-c:v", "libx264", "-preset", "veryfast", "-crf", "17", "-pix_fmt", "yuv420p", "-c:a", "copy"].iter().map(|s| s.to_string()),
        ),
        TrimMode::Instant => a.extend(["-c", "copy", "-avoid_negative_ts", "make_zero"].iter().map(|s| s.to_string())),
    }
    a.extend(["-movflags".into(), "+faststart".into(), dst.to_string_lossy().into_owned()]);
    a
}

/// Writes the trimmed clip next to the original and returns its path. The original is never touched.
pub fn trim(ffmpeg: &Path, src: &Path, start: f64, end: f64, mode: TrimMode) -> Result<PathBuf> {
    if !(start >= 0.0) || !(end > start) {
        bail!("The end has to come after the start");
    }
    if end - start < 0.2 {
        bail!("Pick at least a fraction of a second");
    }
    if !src.exists() {
        bail!("The clip file is missing");
    }
    let dst = trim_target(src);
    let mut cmd = Command::new(ffmpeg);
    cmd.args(trim_args(src, &dst, start, end, mode)).stdin(Stdio::null());
    let out = sys::hide(&mut cmd).output().context("could not start ffmpeg")?;
    if !out.status.success() || !dst.exists() {
        let _ = fs::remove_file(&dst);
        let msg = String::from_utf8_lossy(&out.stderr);
        bail!("ffmpeg could not trim the clip: {}", msg.lines().last().unwrap_or("unknown error"));
    }
    let sc = sidecar_path(src);
    if sc.exists() {
        let _ = fs::copy(&sc, sidecar_path(&dst));
    }
    Ok(dst)
}

/// Bitrate (kbit/s) that makes a `secs`-long clip fit in `limit_mb`, leaving room for audio and container overhead.
pub fn target_video_kbps(limit_mb: f64, secs: f64, audio_kbps: f64) -> i64 {
    let total = limit_mb * 8.0 * 1024.0 * 0.90 / secs.max(1.0);
    (total - audio_kbps).floor().max(100.0) as i64
}

/// First free `<stem> (discord).mp4` next to the source.
pub fn shrink_target(src: &Path) -> PathBuf {
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Clip".into());
    let dir = src.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut n = 1;
    loop {
        let name = if n == 1 { format!("{stem} (discord).mp4") } else { format!("{stem} (discord {n}).mp4") };
        let p = dir.join(name);
        if !p.exists() {
            return p;
        }
        n += 1;
    }
}

fn probe_secs(ffmpeg: &Path, p: &Path) -> f64 {
    let mut c = Command::new(ffmpeg);
    c.arg("-hide_banner").arg("-i").arg(p).stdin(Stdio::null());
    sys::hide(&mut c)
        .output()
        .map(|o| crate::library::parse_probe(&String::from_utf8_lossy(&o.stderr)).0)
        .unwrap_or(0.0)
}

/// Re-encodes a clip so it is at most `limit_mb` megabytes (Discord allows 10 MB free, more with Nitro),
/// mixing all audio tracks into one. Tries lower bitrates until it fits. The original is never touched.
pub fn shrink(ffmpeg: &Path, src: &Path, limit_mb: f64) -> Result<PathBuf> {
    if !src.exists() {
        bail!("The clip file is missing");
    }
    let secs = probe_secs(ffmpeg, src);
    if secs <= 0.0 {
        bail!("Could not read the clip");
    }
    let dst = shrink_target(src);
    let limit_bytes = (limit_mb * 1024.0 * 1024.0) as u64;
    let audio_kbps = 96.0;
    let mut kbps = target_video_kbps(limit_mb, secs, audio_kbps);
    for _ in 0..4 {
        let scale = if kbps < 1500 { "scale=-2:'min(720,ih)'," } else { "" };
        let vf = format!("{scale}format=yuv420p");
        let mut cmd = Command::new(ffmpeg);
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"])
            .arg(src)
            .args(["-map", "0:v:0", "-map", "0:a?", "-vf"])
            .arg(&vf)
            .args(["-c:v", "libx264", "-preset", "veryfast", "-b:v"])
            .arg(format!("{kbps}k"))
            .args(["-maxrate"])
            .arg(format!("{}k", kbps * 11 / 10))
            .args(["-bufsize"])
            .arg(format!("{}k", kbps * 2))
            .args(["-c:a", "aac", "-b:a", "96k", "-ac", "2", "-movflags", "+faststart"])
            .arg(&dst)
            .stdin(Stdio::null());
        // Several audio tracks become one.
        if audio_tracks(ffmpeg, src) > 1 {
            cmd = Command::new(ffmpeg);
            cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"])
                .arg(src)
                .args(["-filter_complex"])
                .arg(format!("[0:v:0]{vf}[v];[0:a]amix=inputs={}:duration=longest:normalize=0[a]", audio_tracks(ffmpeg, src)))
                .args(["-map", "[v]", "-map", "[a]", "-c:v", "libx264", "-preset", "veryfast", "-b:v"])
                .arg(format!("{kbps}k"))
                .args(["-maxrate"])
                .arg(format!("{}k", kbps * 11 / 10))
                .args(["-bufsize"])
                .arg(format!("{}k", kbps * 2))
                .args(["-c:a", "aac", "-b:a", "96k", "-ac", "2", "-movflags", "+faststart"])
                .arg(&dst)
                .stdin(Stdio::null());
        }
        let out = sys::hide(&mut cmd).output().context("could not start ffmpeg")?;
        if !out.status.success() || !dst.exists() {
            let _ = fs::remove_file(&dst);
            let last = String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("unknown error").to_string();
            bail!("ffmpeg could not shrink the clip: {last}");
        }
        let size = fs::metadata(&dst).map(|m| m.len()).unwrap_or(0);
        if size <= limit_bytes {
            let sc = sidecar_path(src);
            if sc.exists() {
                let _ = fs::copy(&sc, sidecar_path(&dst));
            }
            return Ok(dst);
        }
        kbps = kbps * limit_bytes as i64 * 85 / (size as i64 * 100);
        if kbps < 80 {
            break;
        }
    }
    let _ = fs::remove_file(&dst);
    bail!("This clip is too long to fit in {limit_mb} MB. Trim it first.")
}

fn audio_tracks(ffmpeg: &Path, src: &Path) -> usize {
    let mut c = Command::new(ffmpeg);
    c.arg("-hide_banner").arg("-i").arg(src).stdin(Stdio::null());
    sys::hide(&mut c)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stderr).lines().filter(|l| l.contains("Stream #") && l.contains("Audio:")).count())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::parse_probe;

    struct TmpDir(PathBuf);
    impl TmpDir {
        fn new() -> Self {
            let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
            let p = std::env::temp_dir().join(format!("clipr-test-{}-{n}", std::process::id()));
            fs::create_dir_all(&p).unwrap();
            TmpDir(p)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TmpDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn has_ffmpeg() -> bool {
        Command::new("ffmpeg").arg("-version").output().is_ok()
    }

    fn duration(p: &Path) -> f64 {
        let o = Command::new("ffmpeg").arg("-hide_banner").arg("-i").arg(p).output().unwrap();
        parse_probe(&String::from_utf8_lossy(&o.stderr)).0
    }

    fn make_clip(dir: &Path) -> PathBuf {
        let p = dir.join("Source.mp4");
        // 10 s, keyframe every 2 s like the recorder, two audio tracks.
        let s = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=320x180:rate=30:duration=10",
                "-f", "lavfi", "-i", "sine=frequency=440:duration=10", "-f", "lavfi", "-i", "sine=frequency=880:duration=10",
                "-map", "0", "-map", "1", "-map", "2", "-c:v", "libx264", "-g", "60", "-force_key_frames", "expr:gte(t,n_forced*2)", "-c:a", "aac"])
            .arg(&p)
            .status()
            .unwrap();
        assert!(s.success());
        p
    }

    #[test]
    fn targets_do_not_collide() {
        let d = TmpDir::new();
        let src = d.path().join("A.mp4");
        assert_eq!(trim_target(&src), d.path().join("A (trim).mp4"));
        fs::write(d.path().join("A (trim).mp4"), b"x").unwrap();
        assert_eq!(trim_target(&src), d.path().join("A (trim 2).mp4"));
    }

    #[test]
    fn rejects_bad_ranges() {
        let f = Path::new("ffmpeg");
        assert!(trim(f, Path::new("x.mp4"), 5.0, 3.0, TrimMode::Exact).is_err());
        assert!(trim(f, Path::new("x.mp4"), 1.0, 1.05, TrimMode::Exact).is_err());
        assert!(trim(f, Path::new("missing.mp4"), 1.0, 3.0, TrimMode::Exact).is_err());
    }

    #[test]
    fn exact_trim_is_frame_accurate_and_keeps_audio_tracks() {
        if !has_ffmpeg() {
            return;
        }
        let d = TmpDir::new();
        let src = make_clip(d.path());
        fs::write(sidecar_path(&src), r#"{"game":"Fortnite"}"#).unwrap();
        let out = trim(Path::new("ffmpeg"), &src, 3.0, 6.5, TrimMode::Exact).unwrap();
        let dur = duration(&out);
        assert!((dur - 3.5).abs() < 0.2, "got {dur}");
        let info = Command::new("ffmpeg").arg("-hide_banner").arg("-i").arg(&out).output().unwrap();
        let text = String::from_utf8_lossy(&info.stderr).to_string();
        assert_eq!(text.matches("Audio:").count(), 2, "{text}");
        assert!(sidecar_path(&out).exists(), "game name should follow the trimmed clip");
        assert!(src.exists());
    }

    #[test]
    fn instant_trim_copies_streams() {
        if !has_ffmpeg() {
            return;
        }
        let d = TmpDir::new();
        let src = make_clip(d.path());
        let out = trim(Path::new("ffmpeg"), &src, 2.0, 6.0, TrimMode::Instant).unwrap();
        let dur = duration(&out);
        assert!((3.0..=5.0).contains(&dur), "got {dur}");
    }

    #[test]
    fn bitrate_math() {
        // 10 MB over 30 s is about 2.4 Mbit/s in total.
        let k = target_video_kbps(10.0, 30.0, 96.0);
        assert!((2300..2500).contains(&k), "{k}");
        assert_eq!(target_video_kbps(10.0, 100000.0, 96.0), 100);
    }

    #[test]
    fn shrink_fits_the_limit_and_mixes_audio() {
        if !has_ffmpeg() {
            return;
        }
        let d = TmpDir::new();
        let src = make_clip(d.path());
        let out = shrink(Path::new("ffmpeg"), &src, 0.5).unwrap();
        assert!(fs::metadata(&out).unwrap().len() <= 512 * 1024);
        assert_eq!(out.file_name().unwrap().to_string_lossy(), "Source (discord).mp4");
        assert!((duration(&out) - 10.0).abs() < 0.6);
        assert_eq!(audio_tracks(Path::new("ffmpeg"), &out), 1);
        assert!(src.exists());
        // second run does not overwrite
        let out2 = shrink(Path::new("ffmpeg"), &src, 0.5).unwrap();
        assert_ne!(out, out2);
    }
}
