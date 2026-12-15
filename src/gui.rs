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
use crate::engine::{Command, Controller, Engine, FxParams, PadParams};
use crate::formats::{self, ExportFormat};
use crate::fx::{DelayDivision, FilterType};
use crate::midi::{self, MidiInputs};
use crate::recorder::{self, Recording};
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
/// Un pad : le son d'origine (pour recalculer la couleur), le son préparé entier, la zone jouée
/// et les réglages de mixage.
#[derive(Default)]
struct Pad {
    name: String,
    source: Option<Arc<(Vec<f32>, u32)>>,
    full: Option<Arc<Sample>>,
    prepared: Option<Arc<Sample>>,
    start: usize,
    end: usize,
    looping: bool,
    params: PadParams,
    /// Résumé de la forme d'onde (min, max) en 1024 colonnes, pour l'affichage.
    peaks: Vec<(f32, f32)>,
}

const PEAK_COLUMNS: usize = 1024;

fn compute_peaks(data: &[f32]) -> Vec<(f32, f32)> {
    if data.is_empty() {
        return Vec::new();
    }
    let per = data.len().div_ceil(PEAK_COLUMNS).max(1);
    data.chunks(per)
        .map(|c| {
            c.iter()
                .fold((0.0f32, 0.0f32), |(lo, hi), &x| (lo.min(x), hi.max(x)))
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Sample,
    Mix,
    Effects,
    Record,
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
    selected: usize,
    tab: Tab,
    fx: FxParams,
    onset_sensitivity: f32,
    rec_inputs: Vec<String>,
    rec_input: usize,
    rec_threshold: f32,
    rec: Option<Recording>,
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
            .with_inner_size([1220.0, 900.0])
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
            selected: 0,
            tab: Tab::Sample,
            fx: FxParams::default(),
            onset_sensitivity: 0.5,
            rec_inputs: Vec::new(),
            rec_input: 0,
            rec_threshold: 0.05,
            rec: None,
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

    /// Place un nouveau son sur un pad (zone = son entier, réglages de mixage conservés).
    fn set_source(&mut self, pad: usize, name: String, mono: Vec<f32>, sr: u32) {
        let full = Arc::new(Sample::prepare(
            &name,
            &mono,
            sr,
            self.sample_rate,
            self.colour_params().as_ref(),
        ));
        let p = &mut self.pads[pad];
        p.name = name;
        p.source = Some(Arc::new((mono, sr)));
        p.start = 0;
        p.end = full.data.len();
        p.looping = false;
        p.peaks = compute_peaks(&full.data);
        p.full = Some(full);
        self.apply_region(pad);
        self.visible_rows = self.visible_rows.max(pad + 1);
    }

    /// Envoie au moteur le son du pad avec sa zone de lecture et sa boucle.
    fn apply_region(&mut self, pad: usize) {
        let p = &mut self.pads[pad];
        if let Some(full) = &p.full {
            let mut s = full.with_region(p.start, p.end, p.looping);
            s.name = p.name.clone();
            let s = Arc::new(s);
            p.prepared = Some(s.clone());
            self.ctrl.send(Command::SetSample { pad, sample: s });
        }
    }

    fn apply_params(&mut self, pad: usize) {
        self.ctrl.send(Command::SetPadParams {
            pad,
            params: self.pads[pad].params,
        });
    }

    /// Découpe le son du pad sélectionné aux positions `cuts` (relatives à la zone jouée) :
    /// chaque tranche va sur un pad, en partant du pad sélectionné.
    fn chop(&mut self, cuts: Vec<usize>) {
        let pad = self.selected;
        let (Some(full), Some(source)) =
            (self.pads[pad].full.clone(), self.pads[pad].source.clone())
        else {
            return;
        };
        let (start, end) = (self.pads[pad].start, self.pads[pad].end);
        let base = self.pads[pad].name.clone();
        let mut bounds: Vec<usize> = cuts
            .into_iter()
            .map(|c| start + c)
            .filter(|&c| c < end)
            .collect();
        bounds.push(end);
        let n = (bounds.len() - 1).min(NUM_PADS - pad);
        for i in 0..n {
            let target = pad + i;
            let peaks = self.pads[pad].peaks.clone();
            let t = &mut self.pads[target];
            t.name = format!("{base} {}", i + 1);
            t.source = Some(source.clone());
            t.full = Some(full.clone());
            t.peaks = peaks;
            t.start = bounds[i];
            t.end = bounds[i + 1];
            t.looping = false;
            self.apply_region(target);
        }
        self.visible_rows = self.visible_rows.max(pad + n);
        self.status = format!(
            "{n} tranches placées sur les pads {} à {}",
            pad + 1,
            pad + n
        );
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
        // Les tranches d'un même son partagent la source : on ne la traite qu'une fois.
        type SourceKey = *const (Vec<f32>, u32);
        let mut done: Vec<(SourceKey, Arc<Sample>)> = Vec::new();
        for pad in 0..NUM_PADS {
            let Some(src) = self.pads[pad].source.clone() else {
                continue;
            };
            let key = Arc::as_ptr(&src);
            let full = match done.iter().find(|(k, _)| *k == key) {
                Some((_, f)) => f.clone(),
                None => {
                    let f = Arc::new(Sample::prepare(
                        &self.pads[pad].name,
                        &src.0,
                        src.1,
                        self.sample_rate,
                        self.colour_params().as_ref(),
                    ));
                    done.push((key, f.clone()));
                    f
                }
            };
            self.pads[pad].peaks = compute_peaks(&full.data);
            self.pads[pad].full = Some(full);
            self.apply_region(pad);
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
            engine.set_pad_params(i, p.params);
        }
        engine.set_fx(self.fx);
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

    fn editor_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for (t, label) in [
                (Tab::Sample, "〰 Sample"),
                (Tab::Mix, "🎚 Filtre & mix"),
                (Tab::Effects, "✨ Effets"),
                (Tab::Record, "🎙 Enregistrer"),
            ] {
                ui.selectable_value(&mut self.tab, t, label);
            }
            ui.separator();
            let pad = self.selected;
            let name = if self.pads[pad].name.is_empty() {
                "(vide)"
            } else {
                &self.pads[pad].name
            };
            ui.strong(format!("Pad {} : {}", pad + 1, name));
        });
        ui.separator();
        match self.tab {
            Tab::Sample => self.sample_tab(ui),
            Tab::Mix => self.mix_tab(ui),
            Tab::Effects => self.fx_tab(ui),
            Tab::Record => self.record_tab(ui),
        }
    }

    fn sample_tab(&mut self, ui: &mut egui::Ui) {
        let pad = self.selected;
        ui.horizontal(|ui| {
            if ui.button("📂 Charger un son").clicked() {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Audio", formats::READ_EXTENSIONS)
                    .pick_file()
                {
                    self.load_file(pad, &p);
                }
            }
            if ui.button("▶ Écouter").clicked() {
                self.pad_hit(pad, 110, false);
            }
            let mut looping = self.pads[pad].looping;
            if ui
                .checkbox(&mut looping, "Boucle")
                .on_hover_text(
                    "Rejoue la zone en boucle jusqu'au coup suivant sur ce pad ou à l'arrêt",
                )
                .changed()
            {
                self.pads[pad].looping = looping;
                self.apply_region(pad);
            }
            if ui.button("↺ Son entier").clicked() {
                if let Some(full) = &self.pads[pad].full {
                    self.pads[pad].end = full.data.len();
                    self.pads[pad].start = 0;
                    self.apply_region(pad);
                }
            }
            let sr = self.sample_rate as f32;
            let p = &self.pads[pad];
            if p.full.is_some() {
                ui.label(format!(
                    "Début {:.3} s · Fin {:.3} s · Durée {:.3} s",
                    p.start as f32 / sr,
                    p.end as f32 / sr,
                    (p.end - p.start) as f32 / sr
                ));
            }
        });
        self.waveform_ui(ui);
        ui.horizontal(|ui| {
            ui.label("Découper la zone en :");
            for n in [2usize, 4, 8, 16] {
                if ui
                    .button(format!("{n}"))
                    .on_hover_text(format!(
                        "{n} tranches égales sur les pads {} et suivants",
                        pad + 1
                    ))
                    .clicked()
                {
                    let len = self.pads[pad].end - self.pads[pad].start;
                    self.chop((0..n).map(|i| i * len / n).collect());
                }
            }
            ui.separator();
            if ui
                .button("✂ Aux attaques")
                .on_hover_text("Une tranche par coup détecté")
                .clicked()
            {
                if let Some(full) = &self.pads[pad].full {
                    let (a, b) = (self.pads[pad].start, self.pads[pad].end);
                    let cuts = sample::detect_onsets(
                        &full.data[a..b],
                        self.sample_rate,
                        self.onset_sensitivity,
                    );
                    self.chop(cuts);
                }
            }
            ui.add(egui::Slider::new(&mut self.onset_sensitivity, 0.0..=1.0).text("sensibilité"));
        });
    }

    fn waveform_ui(&mut self, ui: &mut egui::Ui) {
        let pad = self.selected;
        let height = (ui.available_height() - 40.0).clamp(80.0, 260.0);
        let (rect, resp) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), height),
            Sense::click_and_drag(),
        );
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::same(4), Color32::from_gray(22));
        let Some(full) = self.pads[pad].full.clone() else {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Pad vide : chargez ou enregistrez un son",
                egui::FontId::proportional(14.0),
                Color32::GRAY,
            );
            return;
        };
        let len = full.data.len().max(1);
        let x_of = |i: usize| rect.left() + rect.width() * i as f32 / len as f32;
        let i_of =
            |x: f32| (((x - rect.left()) / rect.width()).clamp(0.0, 1.0) * len as f32) as usize;
        let (start, end) = (self.pads[pad].start, self.pads[pad].end);
        // Forme d'onde
        let peaks = &self.pads[pad].peaks;
        let mid = rect.center().y;
        let amp = rect.height() * 0.46;
        let cols = rect.width().max(1.0) as usize;
        for c in 0..cols {
            let a = c * peaks.len() / cols;
            let b = ((c + 1) * peaks.len() / cols).max(a + 1).min(peaks.len());
            let (lo, hi) = peaks[a..b]
                .iter()
                .fold((0.0f32, 0.0f32), |(l, h), &(pl, ph)| (l.min(pl), h.max(ph)));
            let x = rect.left() + c as f32 + 0.5;
            let i = c * len / cols;
            let col = if i >= start && i < end {
                Color32::from_rgb(255, 150, 40)
            } else {
                Color32::from_gray(90)
            };
            painter.line_segment(
                [egui::pos2(x, mid - hi * amp), egui::pos2(x, mid - lo * amp)],
                Stroke::new(1.0, col),
            );
        }
        painter.hline(
            rect.x_range(),
            mid,
            Stroke::new(1.0, Color32::from_gray(45)),
        );
        // Zones hors lecture assombries, marqueurs
        let (xs, xe) = (x_of(start), x_of(end));
        painter.rect_filled(
            egui::Rect::from_x_y_ranges(rect.left()..=xs, rect.y_range()),
            0.0,
            Color32::from_black_alpha(110),
        );
        painter.rect_filled(
            egui::Rect::from_x_y_ranges(xe..=rect.right(), rect.y_range()),
            0.0,
            Color32::from_black_alpha(110),
        );
        let green = Color32::from_rgb(80, 220, 120);
        let red = Color32::from_rgb(240, 80, 70);
        painter.vline(xs, rect.y_range(), Stroke::new(2.0, green));
        painter.vline(xe, rect.y_range(), Stroke::new(2.0, red));
        painter.text(
            egui::pos2(xs + 4.0, rect.top() + 4.0),
            egui::Align2::LEFT_TOP,
            "DÉBUT",
            egui::FontId::proportional(11.0),
            green,
        );
        painter.text(
            egui::pos2(xe - 4.0, rect.top() + 4.0),
            egui::Align2::RIGHT_TOP,
            if self.pads[pad].looping {
                "FIN ⟲"
            } else {
                "FIN"
            },
            egui::FontId::proportional(11.0),
            red,
        );
        // Glisser : déplace le marqueur le plus proche du pointeur.
        if let Some(pos) = resp.interact_pointer_pos() {
            if resp.dragged() || resp.clicked() {
                let i = i_of(pos.x);
                let min_len = (self.sample_rate as usize / 200).max(1); // 5 ms minimum
                let p = &mut self.pads[pad];
                if (pos.x - xs).abs() <= (pos.x - xe).abs() {
                    p.start = i.min(p.end.saturating_sub(min_len));
                } else {
                    p.end = i.clamp(p.start + min_len, len);
                }
                self.apply_region(pad);
            }
        }
        resp.on_hover_text(
            "Glissez pour déplacer le marqueur DÉBUT (vert) ou FIN (rouge) le plus proche",
        );
    }

    fn mix_tab(&mut self, ui: &mut egui::Ui) {
        let pad = self.selected;
        let mut p = self.pads[pad].params;
        egui::Grid::new("mix")
            .num_columns(2)
            .spacing([16.0, 8.0])
            .show(ui, |ui| {
                ui.label("Volume");
                ui.add(
                    egui::Slider::new(&mut p.volume, 0.0..=2.0).custom_formatter(|v, _| {
                        format!("{:+.1} dB", 20.0 * (v.max(1e-4)).log10())
                    }),
                );
                ui.end_row();
                ui.label("Panoramique");
                ui.add(
                    egui::Slider::new(&mut p.pan, -1.0..=1.0).custom_formatter(|v, _| {
                        if v.abs() < 0.01 {
                            "centre".into()
                        } else if v < 0.0 {
                            format!("G {:.0}", -v * 100.0)
                        } else {
                            format!("D {:.0}", v * 100.0)
                        }
                    }),
                );
                ui.end_row();
                ui.label("Filtre");
                ui.horizontal(|ui| {
                    for f in FilterType::ALL {
                        ui.selectable_value(&mut p.filter, f, f.label());
                    }
                });
                ui.end_row();
                ui.label("Fréquence");
                ui.add_enabled(
                    p.filter != FilterType::Off,
                    egui::Slider::new(&mut p.cutoff_hz, 20.0..=20_000.0)
                        .logarithmic(true)
                        .suffix(" Hz"),
                );
                ui.end_row();
                ui.label("Résonance");
                ui.add_enabled(
                    p.filter != FilterType::Off,
                    egui::Slider::new(&mut p.resonance, 0.0..=1.0),
                );
                ui.end_row();
                ui.label("Envoi réverbération");
                ui.add(egui::Slider::new(&mut p.reverb_send, 0.0..=1.0));
                ui.end_row();
                ui.label("Envoi delay");
                ui.add(egui::Slider::new(&mut p.delay_send, 0.0..=1.0));
                ui.end_row();
            });
        if p != self.pads[pad].params {
            self.pads[pad].params = p;
            self.apply_params(pad);
        }
    }

    fn fx_tab(&mut self, ui: &mut egui::Ui) {
        let mut fx = self.fx;
        ui.columns(2, |cols| {
            cols[0].heading("Réverbération");
            egui::Grid::new("rev")
                .num_columns(2)
                .show(&mut cols[0], |ui| {
                    ui.label("Taille");
                    ui.add(egui::Slider::new(&mut fx.reverb_size, 0.0..=1.0));
                    ui.end_row();
                    ui.label("Amortissement");
                    ui.add(egui::Slider::new(&mut fx.reverb_damp, 0.0..=1.0));
                    ui.end_row();
                    ui.label("Niveau");
                    ui.add(egui::Slider::new(&mut fx.reverb_level, 0.0..=1.0));
                    ui.end_row();
                });
            cols[1].heading("Delay (calé sur le tempo)");
            egui::Grid::new("del")
                .num_columns(2)
                .show(&mut cols[1], |ui| {
                    ui.label("Durée");
                    ui.horizontal(|ui| {
                        for d in DelayDivision::ALL {
                            ui.selectable_value(&mut fx.delay_division, d, d.label());
                        }
                    });
                    ui.end_row();
                    ui.label("Répétitions");
                    ui.add(egui::Slider::new(&mut fx.delay_feedback, 0.0..=0.9));
                    ui.end_row();
                    ui.label("Niveau");
                    ui.add(egui::Slider::new(&mut fx.delay_level, 0.0..=1.0));
                    ui.end_row();
                });
        });
        ui.label(egui::RichText::new("Chaque pad envoie plus ou moins de son vers ces effets : réglez-le dans l'onglet « Filtre & mix ».").weak());
        if fx != self.fx {
            self.fx = fx;
            self.ctrl.send(Command::SetFx(fx));
        }
    }

    fn record_tab(&mut self, ui: &mut egui::Ui) {
        if self.rec_inputs.is_empty() {
            self.rec_inputs = recorder::input_names();
        }
        let pad = self.selected;
        ui.horizontal(|ui| {
            ui.label("Entrée");
            let current = self
                .rec_inputs
                .get(self.rec_input)
                .cloned()
                .unwrap_or_else(|| "(aucune entrée)".into());
            egui::ComboBox::from_id_salt("input")
                .selected_text(current)
                .width(260.0)
                .show_ui(ui, |ui| {
                    for (i, n) in self.rec_inputs.iter().enumerate() {
                        ui.selectable_value(&mut self.rec_input, i, n);
                    }
                });
            if ui
                .button("⟳")
                .on_hover_text("Actualiser la liste des entrées")
                .clicked()
            {
                self.rec_inputs = recorder::input_names();
            }
            ui.separator();
            ui.label("Démarrer au-dessus de");
            ui.add(
                egui::Slider::new(&mut self.rec_threshold, 0.0..=0.5).custom_formatter(|v, _| {
                    if v <= 0.0 {
                        "tout de suite".into()
                    } else {
                        format!("{:.0} dB", 20.0 * v.log10())
                    }
                }),
            );
        });
        ui.horizontal(|ui| match &mut self.rec {
            None => {
                if ui
                    .add_sized(
                        [180.0, 32.0],
                        egui::Button::new(format!("● Enregistrer sur le pad {}", pad + 1)),
                    )
                    .clicked()
                {
                    let name = self.rec_inputs.get(self.rec_input).cloned();
                    match Recording::start(name.as_deref(), self.rec_threshold) {
                        Ok(r) => self.rec = Some(r),
                        Err(e) => self.status = format!("Erreur : {e:#}"),
                    }
                }
            }
            Some(r) => {
                r.poll();
                let label = if r.is_capturing() {
                    format!("■ Arrêter ({:.1} s)", r.seconds())
                } else {
                    "En attente du son…  ■ Annuler".into()
                };
                let level = r.level;
                let stop = ui
                    .add_sized(
                        [180.0, 32.0],
                        egui::Button::new(label).fill(Color32::from_rgb(170, 35, 30)),
                    )
                    .clicked();
                ui.add(
                    egui::ProgressBar::new(level.min(1.0))
                        .desired_width(200.0)
                        .text("niveau"),
                );
                if stop || r.seconds() > 120.0 {
                    if let Some(r) = self.rec.take() {
                        let (data, sr) = r.finish();
                        if data.is_empty() {
                            self.status = "Rien n'a été enregistré".into();
                        } else {
                            let secs = data.len() as f32 / sr as f32;
                            self.set_source(pad, "enregistrement".into(), data, sr);
                            self.tab = Tab::Sample;
                            self.status = format!("Enregistré {secs:.1} s sur le pad {}", pad + 1);
                        }
                    }
                }
                ui.ctx().request_repaint();
            }
        });
        ui.add_space(6.0);
        ui.label(egui::RichText::new(
            "Pour enregistrer le son du Mac (navigateur, lecteur de musique…) : installez BlackHole 2ch, \
             puis dans Configuration audio et MIDI, créez un « périphérique à sorties multiples » (haut-parleurs + BlackHole) \
             et choisissez-le comme sortie du Mac. Ici, choisissez « BlackHole 2ch » comme entrée.",
        ).weak());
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
                        let sel = self.selected == pad;
                        if ui
                            .add_sized(
                                [150.0, cell],
                                egui::Button::new(name).truncate().selected(sel),
                            )
                            .on_hover_text(
                                "Sélectionner ce pad pour l'éditer (forme d'onde, filtre, effets)",
                            )
                            .clicked()
                        {
                            self.selected = pad;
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
        egui::Panel::bottom("editor")
            .resizable(true)
            .default_size(330.0)
            .min_size(200.0)
            .show(ui, |ui| {
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .id_salt("editor-scroll")
                    .show(ui, |ui| self.editor_ui(ui));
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
