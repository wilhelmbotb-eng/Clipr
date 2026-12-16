//! Asks ffmpeg what the machine can do: which GPU encoder works, which audio devices exist.

use crate::{config::Encoder, sys};
use std::path::Path;
use std::process::{Command, Stdio};

/// Parses the stderr of `ffmpeg -list_devices true -f dshow -i dummy` and returns audio device names.
/// Handles both the new format (`"name" (audio)`) and the old one (section headers).
pub fn parse_dshow_audio(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut in_audio_section = false;
    for line in text.lines() {
        let l = line.trim();
        if l.contains("DirectShow audio devices") {
            in_audio_section = true;
            continue;
        }
        if l.contains("DirectShow video devices") {
            in_audio_section = false;
            continue;
        }
        if l.contains("Alternative name") {
            continue;
        }
        let Some(start) = l.find('"') else { continue };
        let rest = &l[start + 1..];
        let Some(end) = rest.find('"') else { continue };
        let name = &rest[..end];
        let is_audio = if l.ends_with("(audio)") {
            true
        } else if l.ends_with("(video)") || l.ends_with("(none)") {
            false
        } else {
            in_audio_section
        };
        if is_audio && !name.is_empty() && !out.iter().any(|n| n == name) {
            out.push(name.to_string());
        }
    }
    out
}

pub fn list_audio_devices(ffmpeg: &Path) -> Vec<String> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"])
        .stdin(Stdio::null());
    match sys::hide(&mut cmd).output() {
        Ok(o) => parse_dshow_audio(&String::from_utf8_lossy(&o.stderr)),
        Err(_) => Vec::new(),
    }
}

/// Tries to encode a tiny test clip with the given ffmpeg encoder. Succeeds only if the hardware exists.
fn encoder_works(ffmpeg: &Path, name: &str) -> bool {
    let mut cmd = Command::new(ffmpeg);
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=256x256:r=30:d=0.3",
        "-pix_fmt",
        "yuv420p",
        "-c:v",
        name,
        "-f",
        "null",
        "-",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    sys::hide(&mut cmd)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn detect_encoder(ffmpeg: &Path) -> Encoder {
    for (enc, name) in [
        (Encoder::Nvenc, "h264_nvenc"),
        (Encoder::Amf, "h264_amf"),
        (Encoder::Qsv, "h264_qsv"),
    ] {
        if encoder_works(ffmpeg, name) {
            return enc;
        }
    }
    Encoder::Cpu
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_new_format() {
        let s = r#"[dshow @ 000001] "Integrated Camera" (video)
[dshow @ 000001]   Alternative name "@device_pnp_x"
[dshow @ 000001] "Microphone (Realtek(R) Audio)" (audio)
[dshow @ 000001]   Alternative name "@device_cm_{33D9}\wave_{AB}"
[dshow @ 000001] "virtual-audio-capturer" (audio)
dummy: Immediate exit requested"#;
        assert_eq!(
            parse_dshow_audio(s),
            vec!["Microphone (Realtek(R) Audio)", "virtual-audio-capturer"]
        );
    }

    #[test]
    fn parses_old_format() {
        let s = r#"[dshow @ 1] DirectShow video devices (some may be both video and audio devices)
[dshow @ 1]  "USB Camera"
[dshow @ 1]     Alternative name "@device_pnp"
[dshow @ 1] DirectShow audio devices
[dshow @ 1]  "Stereo Mix (Realtek)"
[dshow @ 1]     Alternative name "@device_cm"
"#;
        assert_eq!(parse_dshow_audio(s), vec!["Stereo Mix (Realtek)"]);
    }
}
