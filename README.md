# Clipr

Tiny instant-replay clipper for Windows, written in Rust. Think Medal, minus the weight.

**How it stays light:** Clipr itself does no video work. One ffmpeg process captures the screen
(DXGI desktop duplication), encodes on the GPU (NVENC / AMF / Quick Sync, x264 as fallback) and writes
a rolling ring of 2-second segments. Press the hotkey and Clipr joins the newest segments and remuxes
them to MP4 *without re-encoding*, so a clip appears in well under a second. The tray process sleeps
between events and wakes every 2 s to check on ffmpeg.

## Build

Easiest: push this folder to GitHub. The workflow in `.github/workflows/build.yml` builds on Windows,
bundles ffmpeg and gives you a `Clipr-win64` artifact (clipr.exe + ffmpeg.exe).

Locally: install Rust, run `cargo build --release`, then put `ffmpeg.exe` (a full build with NVENC/AMF,
e.g. gyan.dev "essentials") next to `target\release\clipr.exe`.

## Use

Run `clipr.exe`: the dashboard opens and a tray icon appears. By default it records only while a fullscreen/borderless game is in the foreground (15 s grace when you alt-tab); idle = ffmpeg off, zero GPU/disk use. Switch to "Always" in settings if you prefer. Default hotkey: **Alt+F10**.
Tray menu: save clip, open clips folder, settings, restart recorder, quit.
Clips land in `Videos\Clipr`.

Settings (tray > Settings) cover: hotkey, clip length (10-300 s), fps, resolution, bitrate, encoder,
monitor, cursor, game audio + mic as separate tracks, folders, accent colour, beep, start with Windows.
Everything lives in `%APPDATA%\Clipr\config.toml`; changes apply automatically. ffmpeg's output goes to
`%APPDATA%\Clipr\ffmpeg.log` if something misbehaves.

## Notes and limits

- Game audio goes through DirectShow. You need a loopback-style device such as "Stereo Mix" or
  "virtual-audio-capturer" (ffmpeg has no built-in WASAPI loopback). A native WASAPI loopback path is
  the obvious next improvement.
- Only NVENC at native resolution keeps frames fully on the GPU. AMD/Intel and downscaling take one CPU copy.
- The buffer is files on disk (~bitrate/8 MB/s of writes). Point "Buffer" at a RAM disk to avoid that.
- Capture works with borderless/windowed games; exclusive fullscreen may capture black.

## Status

Core logic (config, ffmpeg argument building, ring buffer, clip saving with two audio tracks,
device parsing, settings window) is tested on Linux. The Windows-only parts (tray icon, global hotkey,
job-object cleanup, ddagrab/NVENC/dshow capture) have **not** been run on Windows yet.

## Updates and releases

Clipr checks GitHub Releases for a newer version when it opens and installs it from the app (Settings > Updates).
Packages are signed: CI signs `Clipr-win64.zip` with the private key in the `UPDATE_SIGNING_KEY` secret and the app only
installs a package that verifies against the public key compiled into it (`crates/clipr-core/src/updater.rs`).

To publish: `git tag v0.2.1 && git push origin v0.2.1`. CI builds, signs and creates the release.
Updates only work if the releases are publicly downloadable.

## Sign in with Discord

Create an application at discord.com/developers, enable **Public Client** under OAuth2, add
`http://127.0.0.1:53682/callback` as a redirect, and paste the Application ID in Settings > Account.


## Simple by design (0.2.x)

- Clipr records continuously while it runs, so the hotkey works anywhere. Turn on "Only record while a game is open" in Settings to change that.
- Default hotkey: Ctrl+Shift+C. Change it in Settings by clicking the box and pressing the keys. The app shows whether Windows accepted it.
- If ffmpeg can't start with the fast capture method, Clipr falls back to a compatibility mode by itself.
- Sign in with Discord goes through Supabase. Enable the Discord provider in your Supabase project, add `http://127.0.0.1:53682/callback` under Authentication > URL Configuration > Redirect URLs, then put `supabase_url` and `supabase_anon_key` in `%APPDATA%\Clipr\config.toml` (or set the `CLIPR_SUPABASE_URL` variable and `CLIPR_SUPABASE_ANON_KEY` secret in the GitHub repo so builds include them).
