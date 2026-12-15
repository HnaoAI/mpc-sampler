//! Fenêtre principale : transport, grille de pas cliquable, chargement des samples.
//!
//! - Clic gauche sur une case : pose ou enlève un coup.
//! - Clic droit (ou Maj + clic) : accent.
//! - Espace : lecture / arrêt.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use anyhow::Result;
use eframe::egui::{self, Color32, CornerRadius, Sense, Stroke, Vec2};

use crate::audio::{self, AudioOutput};
use crate::dsp::ColourParams;
use crate::engine::{Command, Controller, Engine};
use crate::sample::{self, Sample};
use crate::sequencer::{Pattern, NUM_PADS, STEPS_PER_BAR, TICKS_PER_STEP};
use crate::synth;

/// Un pad : le son d'origine (pour pouvoir recalculer la couleur) et sa version prête à jouer.
#[derive(Default)]
struct Pad {
    name: String,
    source: Option<(Vec<f32>, u32)>,
    prepared: Option<Arc<Sample>>,
}

pub struct App {
    ctrl: Controller,
    position: Arc<AtomicU32>,
    _audio: AudioOutput,
    sample_rate: u32,
    pads: Vec<Pad>,
    pattern: Pattern,
    bpm: f32,
    swing: f32,
    playing: bool,
    colour_on: bool,
    colour: ColourParams,
    visible_rows: usize,
    status: String,
}

/// Ouvre la fenêtre. Charge `kit` si fourni, sinon le kit acoustique d'exemple ou, à défaut, la batterie synthétique.
pub fn run(kit: Option<PathBuf>) -> Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 640.0])
            .with_title("MPC Sampler"),
        ..Default::default()
    };
    eframe::run_native(
        "MPC Sampler",
        options,
        Box::new(move |_cc| Ok(Box::new(App::new(kit)?))),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}

impl App {
    fn new(kit: Option<PathBuf>) -> Result<Self> {
        let sample_rate = audio::default_sample_rate()?;
        let mut engine = Engine::new(sample_rate);
        let ctrl = engine.controller();
        let position = engine.position_handle();
        let _audio = audio::start(engine)?;
        let mut app = Self {
            ctrl,
            position,
            _audio,
            sample_rate,
            pads: (0..NUM_PADS).map(|_| Pad::default()).collect(),
            pattern: Pattern::empty(1),
            bpm: 92.0,
            swing: 58.0,
            playing: false,
            colour_on: true,
            colour: ColourParams::default(),
            visible_rows: 8,
            status: String::new(),
        };
        let default_kit = PathBuf::from("examples/kit-acoustique");
        match kit.or_else(|| default_kit.is_dir().then_some(default_kit)) {
            Some(dir) => app.load_kit(&dir),
            None => {
                for (i, (name, data)) in synth::demo_kit(44_100).into_iter().enumerate() {
                    app.set_source(i, name.to_string(), data, 44_100);
                }
                app.status = "Batterie synthétique chargée".into();
            }
        }
        let demo = PathBuf::from("examples/acoustique.txt");
        app.pattern = std::fs::read_to_string(&demo)
            .ok()
            .and_then(|t| Pattern::parse(&t).ok())
            .unwrap_or_else(Pattern::demo);
        app.push_all();
        Ok(app)
    }

    fn colour_params(&self) -> Option<ColourParams> {
        self.colour_on.then_some(self.colour)
    }

    fn set_source(&mut self, pad: usize, name: String, mono: Vec<f32>, sr: u32) {
        let prepared = Arc::new(Sample::prepare(
            &name,
            &mono,
            sr,
            self.sample_rate,
            self.colour_params().as_ref(),
        ));
        self.ctrl.send(Command::SetSample {
            pad,
            sample: prepared.clone(),
        });
        self.pads[pad] = Pad {
            name,
            source: Some((mono, sr)),
            prepared: Some(prepared),
        };
        self.visible_rows = self.visible_rows.max(pad + 1);
    }

    fn load_file(&mut self, pad: usize, path: &Path) {
        match sample::read_wav_mono(path) {
            Ok((mono, sr)) => {
                let name = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.set_source(pad, name, mono, sr);
                self.status = format!("Pad {} : {}", pad + 1, path.display());
            }
            Err(e) => self.status = format!("Erreur : {e:#}"),
        }
    }

    fn load_kit(&mut self, dir: &Path) {
        let mut files: Vec<PathBuf> = match std::fs::read_dir(dir) {
            Ok(rd) => rd
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav")))
                .collect(),
            Err(e) => {
                self.status = format!("Erreur : {e}");
                return;
            }
        };
        files.sort();
        for (i, f) in files.iter().take(NUM_PADS).enumerate() {
            self.load_file(i, f);
        }
        self.status = format!(
            "Kit chargé : {} ({} sons)",
            dir.display(),
            files.len().min(NUM_PADS)
        );
    }

    /// Recalcule tous les sons (après changement de la couleur).
    fn reprepare_all(&mut self) {
        for pad in 0..NUM_PADS {
            if let Some((mono, sr)) = self.pads[pad].source.take() {
                let name = std::mem::take(&mut self.pads[pad].name);
                self.set_source(pad, name, mono, sr);
            }
        }
    }

    fn push_pattern(&mut self) {
        self.ctrl
            .send(Command::SetPattern(Box::new(self.pattern.clone())));
    }

    fn push_all(&mut self) {
        self.ctrl.send(Command::SetTempo(self.bpm));
        self.ctrl.send(Command::SetSwing(self.swing));
        self.push_pattern();
    }

    fn toggle_play(&mut self) {
        self.playing = !self.playing;
        self.ctrl.send(if self.playing {
            Command::Play
        } else {
            Command::Stop
        });
    }

    fn export_wav(&mut self, path: &Path) {
        let mut engine = Engine::new(self.sample_rate);
        for (i, p) in self.pads.iter().enumerate() {
            if let Some(s) = &p.prepared {
                engine.set_sample(i, s.clone());
            }
        }
        engine.set_tempo(self.bpm);
        engine.set_swing(self.swing);
        engine.set_pattern(self.pattern.clone());
        let audio = engine.render_loops(4, 1.0);
        self.status = match sample::write_wav_stereo(path, &audio, self.sample_rate) {
            Ok(()) => format!("Exporté : {} (4 tours)", path.display()),
            Err(e) => format!("Erreur : {e:#}"),
        };
    }

    fn transport_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let label = if self.playing {
                "⏹ Stop"
            } else {
                "▶ Lecture"
            };
            if ui
                .add_sized([96.0, 28.0], egui::Button::new(label))
                .clicked()
            {
                self.toggle_play();
            }
            ui.separator();
            ui.label("Tempo");
            if ui
                .add(
                    egui::DragValue::new(&mut self.bpm)
                        .range(30.0..=300.0)
                        .speed(0.5)
                        .suffix(" BPM"),
                )
                .changed()
            {
                self.ctrl.send(Command::SetTempo(self.bpm));
            }
            ui.separator();
            ui.label("Swing");
            if ui
                .add(
                    egui::Slider::new(&mut self.swing, 50.0..=75.0)
                        .step_by(1.0)
                        .suffix(" %"),
                )
                .changed()
            {
                self.ctrl.send(Command::SetSwing(self.swing));
            }
            ui.separator();
            ui.label("Mesures");
            let mut bars = self.pattern.bars;
            for b in 1..=4 {
                ui.selectable_value(&mut bars, b, b.to_string());
            }
            if bars != self.pattern.bars {
                self.pattern.set_bars(bars);
                self.push_pattern();
            }
            ui.separator();
            if ui
                .checkbox(&mut self.colour_on, "Couleur MPC (12 bits / 40 kHz)")
                .changed()
            {
                self.reprepare_all();
            }
        });
        ui.horizontal(|ui| {
            if ui.button("📂 Ouvrir une grille").clicked() {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Grille", &["txt"])
                    .pick_file()
                {
                    match std::fs::read_to_string(&p)
                        .map_err(anyhow::Error::from)
                        .and_then(|t| Pattern::parse(&t))
                    {
                        Ok(pat) => {
                            self.pattern = pat;
                            self.push_pattern();
                            self.status = format!("Grille ouverte : {}", p.display());
                        }
                        Err(e) => self.status = format!("Erreur : {e:#}"),
                    }
                }
            }
            if ui.button("💾 Enregistrer la grille").clicked() {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Grille", &["txt"])
                    .set_file_name("boucle.txt")
                    .save_file()
                {
                    self.status = match std::fs::write(&p, self.pattern.to_text()) {
                        Ok(()) => format!("Grille enregistrée : {}", p.display()),
                        Err(e) => format!("Erreur : {e}"),
                    };
                }
            }
            if ui.button("🗁 Charger un kit (dossier)").clicked() {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    self.load_kit(&dir);
                }
            }
            if ui.button("⬇ Exporter en WAV").clicked() {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("WAV", &["wav"])
                    .set_file_name("boucle.wav")
                    .save_file()
                {
                    self.export_wav(&p);
                }
            }
            if ui.button("🗑 Effacer").clicked() {
                self.pattern = Pattern::empty(self.pattern.bars);
                self.push_pattern();
            }
        });
    }

    fn grid_ui(&mut self, ui: &mut egui::Ui) {
        let steps = self.pattern.steps();
        let name_w = 190.0;
        const GAP: f32 = 3.0;
        const BAR_GAP: f32 = 6.0;
        ui.spacing_mut().item_spacing.x = GAP;
        let bar_gaps = (self.pattern.bars - 1) as f32 * (BAR_GAP + GAP);
        let avail = ui.available_width() - name_w - 2.0 * GAP - bar_gaps - 4.0;
        let cell = (avail / steps as f32 - GAP).clamp(10.0, 34.0);
        let pos = self.position.load(Ordering::Relaxed);
        let play_step = (pos != u32::MAX).then_some((pos / TICKS_PER_STEP) as usize);
        let mut changed = false;

        // Numéros des temps
        ui.horizontal(|ui| {
            ui.add_space(name_w);
            for s in 0..steps {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(cell, 16.0), Sense::hover());
                if s % STEPS_PER_BAR == STEPS_PER_BAR - 1 && s + 1 < steps {
                    ui.add_space(BAR_GAP);
                }
                if s % 4 == 0 {
                    let txt = format!("{}.{}", s / STEPS_PER_BAR + 1, (s % STEPS_PER_BAR) / 4 + 1);
                    ui.painter().text(
                        rect.left_center(),
                        egui::Align2::LEFT_CENTER,
                        txt,
                        egui::FontId::proportional(11.0),
                        Color32::GRAY,
                    );
                }
            }
        });

        for pad in 0..self.visible_rows.min(NUM_PADS) {
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(name_w, cell),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        if ui
                            .add_sized([30.0, cell], egui::Button::new(format!("{}", pad + 1)))
                            .on_hover_text("Écouter")
                            .clicked()
                        {
                            self.ctrl.send(Command::Trigger { pad, velocity: 110 });
                        }
                        let name = if self.pads[pad].name.is_empty() {
                            "(vide)".to_string()
                        } else {
                            self.pads[pad].name.clone()
                        };
                        if ui
                            .add_sized([150.0, cell], egui::Button::new(name).truncate())
                            .on_hover_text("Charger un fichier WAV sur ce pad")
                            .clicked()
                        {
                            if let Some(p) = rfd::FileDialog::new()
                                .add_filter("WAV", &["wav"])
                                .pick_file()
                            {
                                self.load_file(pad, &p);
                            }
                        }
                    },
                );
                for s in 0..steps {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(cell), Sense::click());
                    let v = self.pattern.get(pad, s);
                    let beat_shade = if (s / 4) % 2 == 0 {
                        Color32::from_gray(52)
                    } else {
                        Color32::from_gray(40)
                    };
                    let fill = match v {
                        0 => beat_shade,
                        127.. => Color32::from_rgb(255, 150, 40),
                        _ => Color32::from_rgb(200, 90, 30),
                    };
                    let stroke = if play_step == Some(s) {
                        Stroke::new(2.0, Color32::WHITE)
                    } else {
                        Stroke::new(1.0, Color32::from_gray(25))
                    };
                    ui.painter().rect(
                        rect.shrink(1.0),
                        CornerRadius::same(3),
                        fill,
                        stroke,
                        egui::StrokeKind::Inside,
                    );
                    let accent = resp.secondary_clicked()
                        || (resp.clicked() && ui.input(|i| i.modifiers.shift));
                    if accent {
                        self.pattern.set(pad, s, if v == 127 { 0 } else { 127 });
                        changed = true;
                    } else if resp.clicked() {
                        self.pattern.set(pad, s, if v == 0 { 100 } else { 0 });
                        changed = true;
                    }
                    if s % STEPS_PER_BAR == STEPS_PER_BAR - 1 && s + 1 < steps {
                        ui.add_space(BAR_GAP);
                    }
                }
            });
        }
        if changed {
            self.push_pattern();
        }
        if self.visible_rows < NUM_PADS && ui.button("＋ Ajouter une ligne").clicked() {
            self.visible_rows += 1;
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
            self.toggle_play();
        }
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.label(format!("{}   ·   Clic : coup   ·   Clic droit ou Maj + clic : accent   ·   Espace : lecture", self.status));
        });
        egui::CentralPanel::default().show(ui, |ui| {
            self.transport_ui(ui);
            ui.separator();
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| self.grid_ui(ui));
        });
        if self.playing {
            ctx.request_repaint();
        }
    }
}
