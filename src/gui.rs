//! Fenêtre principale : transport, grille de pas cliquable, chargement des samples.
//!
//! - Clic gauche sur une case : pose ou enlève un coup.
//! - Clic droit (ou Maj + clic) : accent.
//! - Espace : lecture / arrêt.
//! - Pads au clavier (positions physiques, 4 × 4 comme sur la machine) :
//!   rangée du bas = pads 1–4, puis 5–8, 9–12, et la rangée des chiffres = 13–16.
//! - Contrôleur MIDI : notes 36 à 51.
//! - « ● Rec » pendant la lecture : chaque pad joué s'inscrit dans la grille, calé sur la double-croche la plus proche.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Instant;

use anyhow::Result;
use eframe::egui::{self, Color32, CornerRadius, Sense, Stroke, Vec2};

use crate::audio::{self, AudioOutput};
use crate::dsp::ColourParams;
use crate::engine::{Command, Controller, Engine};
use crate::formats::{self, ExportFormat};
use crate::midi::{self, MidiInputs};
use crate::sample::{self, Sample};
use crate::sequencer::{Pattern, NUM_PADS, STEPS_PER_BAR, TICKS_PER_STEP};
use crate::synth;

/// Touches physiques des pads 1 à 16 (rangée du bas d'abord), nommées d'après un clavier QWERTY.
const PAD_KEYS: [egui::Key; NUM_PADS] = {
    use egui::Key::*;
    [Z, X, C, V, A, S, D, F, Q, W, E, R, Num1, Num2, Num3, Num4]
};
/// Les mêmes touches telles qu'imprimées sur un clavier AZERTY (Mac français).
const PAD_LABELS_AZERTY: [&str; NUM_PADS] = [
    "W", "X", "C", "V", "Q", "S", "D", "F", "A", "Z", "E", "R", "1", "2", "3", "4",
];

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
    recording: bool,
    midi_rx: Receiver<(usize, u8)>,
    midi: MidiInputs,
    flash: [Option<Instant>; NUM_PADS],
}

/// Cherche un dossier d'exemples : à côté du dossier courant (développement) ou dans
/// `Contents/Resources` de l'application Mac.
pub fn find_resource(name: &str) -> Option<PathBuf> {
    let mut candidates = vec![PathBuf::from("examples").join(name)];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("../Resources").join(name));
            candidates.push(dir.join("examples").join(name));
        }
    }
    candidates.into_iter().find(|p| p.exists())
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
        Box::new(move |cc| Ok(Box::new(App::new(kit, cc.egui_ctx.clone())?))),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}

impl App {
    fn new(kit: Option<PathBuf>, ctx: egui::Context) -> Result<Self> {
        let sample_rate = audio::default_sample_rate()?;
        let mut engine = Engine::new(sample_rate);
        let ctrl = engine.controller();
        let midi_ctrls = (0..midi::port_count())
            .map(|_| engine.controller())
            .collect();
        let position = engine.position_handle();
        let _audio = audio::start(engine)?;
        let (midi_tx, midi_rx) = mpsc::channel();
        let midi = midi::connect_all(midi_ctrls, midi_tx, move || ctx.request_repaint());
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
            recording: false,
            midi_rx,
            midi,
            flash: [None; NUM_PADS],
        };
        match kit.or_else(|| find_resource("kit-acoustique")) {
            Some(dir) => app.load_kit(&dir),
            None => {
                for (i, (name, data)) in synth::demo_kit(44_100).into_iter().enumerate() {
                    app.set_source(i, name.to_string(), data, 44_100);
                }
                app.status = "Batterie synthétique chargée".into();
            }
        }
        app.pattern = find_resource("acoustique.txt")
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| Pattern::parse(&t).ok())
            .unwrap_or_else(Pattern::demo);
        if !app.midi.names.is_empty() {
            app.status = format!("{} · MIDI : {}", app.status, app.midi.names.join(", "));
        }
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
        match sample::read_audio_mono(path) {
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
                .filter(|p| {
                    p.extension().and_then(|x| x.to_str()).is_some_and(|x| {
                        formats::READ_EXTENSIONS.contains(&x.to_ascii_lowercase().as_str())
                    })
                })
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

    /// Un pad vient d'être joué (souris, clavier ou MIDI) : allume-le et, en enregistrement, l'inscrit dans la grille.
    fn pad_hit(&mut self, pad: usize, velocity: u8, already_sent: bool) {
        if !already_sent {
            self.ctrl.send(Command::Trigger { pad, velocity });
        }
        self.flash[pad] = Some(Instant::now());
        self.visible_rows = self.visible_rows.max(pad + 1);
        let pos = self.position.load(Ordering::Relaxed);
        if self.recording && self.playing && pos != u32::MAX {
            let steps = self.pattern.steps() as u32;
            let step = ((pos + TICKS_PER_STEP / 2) / TICKS_PER_STEP) % steps;
            self.pattern
                .set(pad, step as usize, if velocity >= 120 { 127 } else { 100 });
            self.push_pattern();
        }
    }

    fn export(&mut self, path: &Path) {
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
        self.status = match formats::write_file(path, &audio, 2, self.sample_rate) {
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
            let rec_text = egui::RichText::new("● Rec").color(if self.recording {
                Color32::WHITE
            } else {
                Color32::from_rgb(220, 70, 60)
            });
            let rec_fill = if self.recording {
                Color32::from_rgb(190, 40, 35)
            } else {
                ui.visuals().widgets.inactive.weak_bg_fill
            };
            if ui
                .add_sized([70.0, 28.0], egui::Button::new(rec_text).fill(rec_fill))
                .on_hover_text("Enregistrer dans la grille les pads joués pendant la lecture")
                .clicked()
            {
                self.recording = !self.recording;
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
            ui.menu_button("⬇ Exporter", |ui| {
                for fmt in ExportFormat::ALL {
                    if ui.button(fmt.label()).clicked() {
                        ui.close();
                        let ext = fmt.extension();
                        if let Some(mut p) = rfd::FileDialog::new()
                            .add_filter(fmt.label(), &[ext])
                            .set_file_name(format!("boucle.{ext}"))
                            .save_file()
                        {
                            if ExportFormat::from_path(&p) != Some(fmt) {
                                p.set_extension(ext);
                            }
                            self.export(&p);
                        }
                    }
                }
            });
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
                        let lit = self.flash[pad].is_some_and(|t| t.elapsed().as_millis() < 120);
                        let fill = if lit {
                            Color32::from_rgb(255, 150, 40)
                        } else {
                            ui.visuals().widgets.inactive.weak_bg_fill
                        };
                        if ui
                            .add_sized(
                                [30.0, cell],
                                egui::Button::new(format!("{}", pad + 1)).fill(fill),
                            )
                            .on_hover_text(format!(
                                "Jouer (touche {})",
                                PAD_LABELS_AZERTY.get(pad).unwrap_or(&"")
                            ))
                            .clicked()
                        {
                            self.pad_hit(pad, 110, false);
                        }
                        let name = if self.pads[pad].name.is_empty() {
                            "(vide)".to_string()
                        } else {
                            self.pads[pad].name.clone()
                        };
                        if ui
                            .add_sized([150.0, cell], egui::Button::new(name).truncate())
                            .on_hover_text(
                                "Charger un son sur ce pad (wav, aiff, mp3, flac, ogg, m4a)",
                            )
                            .clicked()
                        {
                            if let Some(p) = rfd::FileDialog::new()
                                .add_filter("Audio", formats::READ_EXTENSIONS)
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
        if !ctx.egui_wants_keyboard_input() {
            let mut pressed: Vec<usize> = Vec::new();
            let mut space = false;
            ctx.input(|i| {
                for ev in &i.events {
                    if let egui::Event::Key {
                        key,
                        physical_key,
                        pressed: true,
                        repeat: false,
                        modifiers,
                        ..
                    } = ev
                    {
                        if modifiers.command || modifiers.ctrl {
                            continue;
                        }
                        if *key == egui::Key::Space {
                            space = true;
                        } else if let Some(pad) = PAD_KEYS
                            .iter()
                            .position(|k| *k == physical_key.unwrap_or(*key))
                        {
                            pressed.push(pad);
                        }
                    }
                }
            });
            if space {
                self.toggle_play();
            }
            for pad in pressed {
                self.pad_hit(pad, 110, false);
            }
        }
        while let Ok((pad, vel)) = self.midi_rx.try_recv() {
            self.pad_hit(pad, vel, true);
        }
        if self
            .flash
            .iter()
            .any(|f| f.is_some_and(|t| t.elapsed().as_millis() < 120))
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.label(format!("{}   ·   Clic : coup   ·   Clic droit : accent   ·   Espace : lecture   ·   Pads : WXCV / QSDF / AZER / 1234", self.status));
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
