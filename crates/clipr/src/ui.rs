//! The settings window. It runs as a separate short-lived process (`clipr.exe --settings`),
//! so the always-on tray process never has to hold any GUI state in memory.

use clipr_core::{
    config::{Capture, Config, Encoder, Mode},
    devices, recorder, sys,
};
use anyhow::anyhow;
use eframe::egui::{self, Color32, RichText, Stroke};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct Probe {
    audio: Option<Vec<String>>,
    encoder: Option<Encoder>,
    busy: bool,
}

struct SettingsApp {
    cfg: Config,
    saved: Config,
    ffmpeg: PathBuf,
    probe: Arc<Mutex<Probe>>,
    audio: Vec<String>,
    detected: Option<Encoder>,
    themed: [u8; 3],
    status: String,
    clips: Vec<PathBuf>,
    live: String,
}

pub fn run() -> anyhow::Result<()> {
    let cfg = Config::load_or_create();
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Clipr settings")
            .with_inner_size([540.0, 700.0])
            .with_min_inner_size([480.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Clipr",
        opts,
        Box::new(move |cc| {
            apply_theme(&cc.egui_ctx, cfg.accent);
            let mut app = SettingsApp {
                ffmpeg: recorder::resolve_ffmpeg(&cfg),
                saved: cfg.clone(),
                themed: cfg.accent,
                cfg,
                probe: Arc::default(),
                audio: Vec::new(),
                detected: None,
                status: String::new(),
                clips: Vec::new(),
                live: String::new(),
            };
            app.refresh_clips();
            app.refresh_audio(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow!("{e}"))
}

fn accent_color(a: [u8; 3]) -> Color32 {
    Color32::from_rgb(a[0], a[1], a[2])
}

fn apply_theme(ctx: &egui::Context, accent: [u8; 3]) {
    let a = accent_color(accent);
    let mut v = egui::Visuals::dark();
    v.panel_fill = Color32::from_rgb(14, 14, 16);
    v.window_fill = Color32::from_rgb(20, 20, 23);
    v.extreme_bg_color = Color32::from_rgb(9, 9, 11);
    v.widgets.noninteractive.bg_fill = Color32::from_rgb(22, 22, 26);
    v.widgets.inactive.bg_fill = Color32::from_rgb(30, 30, 35);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(30, 30, 35);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, a);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(40, 40, 46);
    v.widgets.active.bg_fill = a.gamma_multiply(0.55);
    v.widgets.active.weak_bg_fill = a.gamma_multiply(0.55);
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, a);
    v.selection.bg_fill = a.gamma_multiply(0.55);
    v.selection.stroke = Stroke::new(1.0_f32, a);
    v.hyperlink_color = a;
    ctx.set_visuals(v);
}

impl SettingsApp {
    fn refresh_audio(&mut self, ctx: &egui::Context) {
        let probe = self.probe.clone();
        let ffmpeg = self.ffmpeg.clone();
        let ctx = ctx.clone();
        probe.lock().unwrap().busy = true;
        std::thread::spawn(move || {
            let list = devices::list_audio_devices(&ffmpeg);
            let mut p = probe.lock().unwrap();
            p.audio = Some(list);
            p.busy = false;
            ctx.request_repaint();
        });
    }

    fn detect_encoder(&mut self, ctx: &egui::Context) {
        let probe = self.probe.clone();
        let ffmpeg = self.ffmpeg.clone();
        let ctx = ctx.clone();
        probe.lock().unwrap().busy = true;
        std::thread::spawn(move || {
            let e = devices::detect_encoder(&ffmpeg);
            let mut p = probe.lock().unwrap();
            p.encoder = Some(e);
            p.busy = false;
            ctx.request_repaint();
        });
    }

    fn refresh_clips(&mut self) {
        let mut v: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(self.cfg.output_path())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().map_or(false, |x| x == "mp4"))
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .collect();
        v.sort_by(|a, b| b.0.cmp(&a.0));
        self.clips = v.into_iter().take(6).map(|x| x.1).collect();
    }

    fn save(&mut self) {
        if !sys::hotkey_valid(&self.cfg.hotkey) {
            self.status = "Fix the hotkey first.".into();
            return;
        }
        match self.cfg.save() {
            Ok(()) => {
                if self.saved.autostart != self.cfg.autostart {
                    sys::set_autostart(self.cfg.autostart);
                }
                self.saved = self.cfg.clone();
                self.status = "Saved. The recorder applies it automatically.".into();
            }
            Err(e) => self.status = format!("Save failed: {e}"),
        }
    }
}

fn section(ui: &mut egui::Ui, accent: Color32, title: &str) {
    ui.add_space(14.0);
    ui.label(RichText::new(title).color(accent).strong().size(12.0));
    ui.add_space(2.0);
    ui.separator();
    ui.add_space(4.0);
}

fn audio_combo(ui: &mut egui::Ui, id: &str, value: &mut String, devices: &[String]) {
    let shown = if value.is_empty() { "Off".to_string() } else { value.clone() };
    egui::ComboBox::from_id_salt(id)
        .width(300.0)
        .selected_text(shown)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, String::new(), "Off");
            for d in devices {
                ui.selectable_value(value, d.clone(), d);
            }
        });
}

impl eframe::App for SettingsApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        {
            let mut p = self.probe.lock().unwrap();
            if let Some(a) = p.audio.take() {
                self.audio = a;
            }
            if let Some(e) = p.encoder.take() {
                self.detected = Some(e);
            }
        }
        if self.themed != self.cfg.accent {
            apply_theme(ctx, self.cfg.accent);
            self.themed = self.cfg.accent;
        }
        let accent = accent_color(self.cfg.accent);
        // Live state written by the tray process.
        self.live = std::fs::read_to_string(Config::dir().join("status.txt")).unwrap_or_else(|_| "Clipr is not running".into());
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        let busy = self.probe.lock().unwrap().busy;

        egui::TopBottomPanel::bottom("bar").show(ctx, |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let dirty = self.cfg != self.saved;
                if ui
                    .add_enabled(dirty, egui::Button::new(RichText::new("  Save  ").strong()).fill(accent.gamma_multiply(0.45)))
                    .clicked()
                {
                    self.save();
                }
                if ui.button("Open clips folder").clicked() {
                    let _ = std::fs::create_dir_all(self.cfg.output_path());
                    sys::open_path(self.cfg.output_path());
                }
                if dirty {
                    ui.colored_label(Color32::from_rgb(230, 170, 60), "unsaved changes");
                } else {
                    ui.label(self.status.as_str());
                }
            });
            ui.add_space(8.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.label(RichText::new("CLIPR").color(accent).strong().size(22.0));
                ui.label(RichText::new("Instant replay, near-zero overhead.").weak());
                ui.label(RichText::new("Clipr runs in the system tray (the ^ arrow by the clock). Close this window any time; recording continues.").weak());

                ui.add_space(8.0);
                let live = self.live.trim();
                let (dot, col) = if live.starts_with("recording") || live.starts_with("saved") {
                    ("●", Color32::from_rgb(90, 200, 120))
                } else if live.starts_with("idle") || live.starts_with("paused") {
                    ("●", Color32::from_rgb(230, 170, 60))
                } else {
                    ("●", Color32::from_rgb(230, 80, 80))
                };
                ui.horizontal(|ui| {
                    ui.colored_label(col, dot);
                    ui.label(live);
                });

                section(ui, accent, "RECENT CLIPS");
                if self.clips.is_empty() {
                    ui.weak("No clips yet. Press your hotkey while a game is running.");
                }
                for p in &self.clips {
                    ui.horizontal(|ui| {
                        if ui.small_button("Play").clicked() {
                            sys::open_path(p);
                        }
                        ui.label(p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
                    });
                }
                if ui.small_button("Refresh clips").clicked() {
                    self.refresh_clips();
                }

                section(ui, accent, "WHEN TO RECORD");
                egui::ComboBox::from_id_salt("mode")
                    .width(360.0)
                    .selected_text(match self.cfg.mode {
                        Mode::Games => "Only while a game is in the foreground",
                        Mode::Always => "Always (replay buffer never stops)",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.cfg.mode, Mode::Games, "Only while a game is in the foreground");
                        ui.selectable_value(&mut self.cfg.mode, Mode::Always, "Always (replay buffer never stops)");
                    });
                ui.weak("In game mode ffmpeg is off until a fullscreen/borderless game appears: zero GPU and disk use while idle.");
                egui::Grid::new("games").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                    ui.label("Always a game");
                    ui.add(egui::TextEdit::singleline(&mut self.cfg.game_exes).hint_text("e.g. valorant.exe, minecraft.exe (for windowed games)").desired_width(340.0));
                    ui.end_row();
                    ui.label("Never a game");
                    ui.add(egui::TextEdit::singleline(&mut self.cfg.ignore_exes).desired_width(340.0));
                    ui.end_row();
                });

                section(ui, accent, "HOTKEY");
                ui.horizontal(|ui| {
                    ui.label("Save clip");
                    ui.add(egui::TextEdit::singleline(&mut self.cfg.hotkey).desired_width(160.0));
                    if sys::hotkey_valid(&self.cfg.hotkey) {
                        ui.colored_label(Color32::from_rgb(90, 200, 120), "valid");
                    } else {
                        ui.colored_label(Color32::from_rgb(230, 80, 80), "invalid (try Alt+F10 or Ctrl+Shift+K)");
                    }
                });

                section(ui, accent, "CLIP");
                egui::Grid::new("clip").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                    ui.label("Length");
                    ui.add(egui::Slider::new(&mut self.cfg.clip_seconds, 10..=300).suffix(" s"));
                    ui.end_row();

                    ui.label("Frame rate");
                    egui::ComboBox::from_id_salt("fps")
                        .selected_text(format!("{} fps", self.cfg.fps))
                        .show_ui(ui, |ui| {
                            for f in [30u32, 60, 120] {
                                ui.selectable_value(&mut self.cfg.fps, f, format!("{f} fps"));
                            }
                        });
                    ui.end_row();

                    ui.label("Resolution");
                    let res_label = |h: u32| if h == 0 { "Native".to_string() } else { format!("{h}p") };
                    egui::ComboBox::from_id_salt("res")
                        .selected_text(res_label(self.cfg.height))
                        .show_ui(ui, |ui| {
                            for h in [0u32, 1440, 1080, 720] {
                                ui.selectable_value(&mut self.cfg.height, h, res_label(h));
                            }
                        });
                    ui.end_row();

                    ui.label("Bitrate");
                    ui.add(egui::Slider::new(&mut self.cfg.bitrate_mbps, 4..=100).suffix(" Mbps"));
                    ui.end_row();
                });
                ui.weak("Downscaling uses the CPU. Native resolution on NVIDIA stays fully on the GPU.");

                section(ui, accent, "CAPTURE");
                egui::Grid::new("cap").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                    ui.label("Encoder");
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("enc")
                            .selected_text(self.cfg.encoder.label())
                            .show_ui(ui, |ui| {
                                for e in Encoder::ALL {
                                    ui.selectable_value(&mut self.cfg.encoder, e, e.label());
                                }
                            });
                        if ui.add_enabled(!busy, egui::Button::new("Detect")).clicked() {
                            self.detect_encoder(ctx);
                        }
                        if let Some(d) = self.detected {
                            ui.label(format!("found: {}", d.label()));
                        }
                    });
                    ui.end_row();

                    ui.label("Method");
                    egui::ComboBox::from_id_salt("method")
                        .selected_text(match self.cfg.capture {
                            Capture::Ddagrab => "Desktop duplication (fast)",
                            Capture::Gdigrab => "GDI (compatibility)",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.cfg.capture, Capture::Ddagrab, "Desktop duplication (fast)");
                            ui.selectable_value(&mut self.cfg.capture, Capture::Gdigrab, "GDI (compatibility)");
                        });
                    ui.end_row();

                    ui.label("Monitor");
                    ui.add(egui::DragValue::new(&mut self.cfg.monitor).range(0..=7));
                    ui.end_row();

                    ui.label("Mouse cursor");
                    ui.checkbox(&mut self.cfg.cursor, "Record cursor");
                    ui.end_row();
                });

                section(ui, accent, "AUDIO");
                egui::Grid::new("aud").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                    ui.label("Game audio");
                    audio_combo(ui, "game", &mut self.cfg.game_audio, &self.audio);
                    ui.end_row();
                    ui.label("Microphone");
                    audio_combo(ui, "mic", &mut self.cfg.mic, &self.audio);
                    ui.end_row();
                });
                ui.horizontal(|ui| {
                    if ui.add_enabled(!busy, egui::Button::new("Refresh devices")).clicked() {
                        self.refresh_audio(ctx);
                    }
                    ui.weak("Each source becomes its own audio track in the clip.");
                });
                ui.weak("For game audio pick \"virtual-audio-capturer\" or \"Stereo Mix\" if listed.");

                section(ui, accent, "FOLDERS");
                egui::Grid::new("dir").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                    ui.label("Clips");
                    ui.add(egui::TextEdit::singleline(&mut self.cfg.output_dir).desired_width(340.0));
                    ui.end_row();
                    ui.label("Buffer");
                    ui.add(egui::TextEdit::singleline(&mut self.cfg.buffer_dir).desired_width(340.0));
                    ui.end_row();
                    ui.label("ffmpeg");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.cfg.ffmpeg_path)
                            .hint_text("blank = ffmpeg.exe next to clipr.exe")
                            .desired_width(340.0),
                    );
                    ui.end_row();
                });
                ui.weak("The buffer is a rolling ring of small files. Point it at a RAM disk to avoid disk writes.");

                section(ui, accent, "LOOK & BEHAVIOUR");
                ui.horizontal(|ui| {
                    ui.label("Accent colour");
                    ui.color_edit_button_srgb(&mut self.cfg.accent);
                    for (name, rgb) in [
                        ("Gold", [255u8, 196, 0]),
                        ("Red", [255, 70, 70]),
                        ("Cyan", [0, 200, 255]),
                        ("Green", [60, 220, 120]),
                        ("Violet", [160, 110, 255]),
                    ] {
                        if ui.small_button(name).clicked() {
                            self.cfg.accent = rgb;
                        }
                    }
                });
                ui.checkbox(&mut self.cfg.play_sound, "Beep when a clip is saved");
                ui.checkbox(&mut self.cfg.autostart, "Start with Windows");
                ui.add_space(12.0);
            });
        });
    }
}
