//! Fenêtre principale (disposition « Studio ») : barre du haut, grille de pas cliquable, panneau du sample en bas, inspecteur du pad à droite.
//!
//! - Clic gauche sur une case : pose ou enlève un coup.
//! - Clic droit (ou Maj + clic) : accent.
//! - Espace : lecture / arrêt.
//! - Pads au clavier (positions physiques, 4 × 4 comme sur la machine) :
//!   rangée du bas = pads 1–4, puis 5–8, 9–12, et la rangée des chiffres = 13–16.
//! - Contrôleur MIDI : notes 36 à 51.
//! - Molette sur une note : vélocité.
//! - « ● Rec » pendant la lecture : chaque pad joué s'inscrit dans la séquence qui joue,
//!   quantifié selon la grille choisie (ou au tick près).
//! - 99 séquences de 1 à 64 mesures, mode Song, Note Repeat, sortie MIDI, projet .mpcproj.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Instant;

use anyhow::Result;
use eframe::egui::{self, Color32, CornerRadius, Sense, Stroke, Vec2};

use crate::audio::{self, AudioOutput};
use crate::dsp::ColourParams;
use crate::engine::{self, Command, Controller, Engine, FxParams, PadParams, RepeatHit};
use crate::formats;
use crate::help;
use crate::machine::Machine;
use crate::midi::{self, MidiInputs, MidiOut};
use crate::recorder::{self, Recording};
use crate::sample::{self, Sample};
use crate::sequencer::{
    samples_per_tick, song_order, Note, Pattern, Quantize, Sequence, SongStep, MAX_BARS,
    MAX_SEQUENCES, NUM_PADS, PPQN, TICKS_PER_BAR, TICKS_PER_STEP,
};
use crate::skin::{self, Skin, TransportKey};
use crate::stretch;
use crate::synth;
use crate::tempo::{self, LoopAnchor, TempoEstimate};
use crate::update::{self, UpdateState, Updater};
use serde::{Deserialize, Serialize};

/// Touches physiques des pads 1 à 16 (rangée du bas d'abord), nommées d'après un clavier QWERTY.
const PAD_KEYS: [egui::Key; NUM_PADS] = {
    use egui::Key::*;
    [Z, X, C, V, A, S, D, F, Q, W, E, R, Num1, Num2, Num3, Num4]
};
/// Les mêmes touches telles qu'imprimées sur un clavier AZERTY (Mac français).
/// Longueur maximale du nom d'une piste (renommage par clic droit).
const MAX_TRACK_NAME: usize = 40;

const PAD_LABELS_AZERTY: [&str; NUM_PADS] = [
    "W", "X", "C", "V", "Q", "S", "D", "F", "A", "Z", "E", "R", "1", "2", "3", "4",
];

/// Un pad : le son d'origine (pour pouvoir recalculer la couleur) et sa version prête à jouer.
/// Un pad : le son d'origine (pour recalculer la couleur), le son préparé entier, la zone jouée
/// et les réglages de mixage.
#[derive(Default, Clone)]
struct Pad {
    name: String,
    /// Piste coupée dans le séquenceur.
    muted: bool,
    /// Piste en solo : seules les pistes en solo jouent.
    solo: bool,
    source: Option<Arc<(Vec<f32>, u32)>>,
    full: Option<Arc<Sample>>,
    prepared: Option<Arc<Sample>>,
    start: usize,
    end: usize,
    looping: bool,
    params: PadParams,
    /// Résumé de la forme d'onde (min, max) en 1024 colonnes, pour l'affichage.
    peaks: Vec<(f32, f32)>,
    /// Fichier d'origine, pour la sauvegarde du projet.
    path: Option<PathBuf>,
    /// Pastille de couleur devant le nom (stems : voix, batterie, basse, autres).
    tag: Option<Color32>,
    /// Repère « 1 » de la grille des temps, déplacé à la main (sinon : premier coup de la zone).
    beat_anchor: Option<usize>,
}

/// Tout ce qu'une opération peut changer, pour Annuler / Rétablir (Cmd+Z / Cmd+Maj+Z).
#[derive(Clone)]
struct Snapshot {
    pads: Vec<Pad>,
    sequences: Vec<Sequence>,
    current: usize,
    song: Vec<SongStep>,
    song_mode: bool,
    bpm: f32,
    swing: f32,
    machine: Machine,
    skin: Skin,
    fx: FxParams,
    quantize: Quantize,
    default_velocity: u8,
    repeat_rate: Quantize,
    visible_rows: usize,
}

fn same_arc<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

fn same_pad(a: &Pad, b: &Pad) -> bool {
    a.name == b.name
        && a.muted == b.muted
        && a.solo == b.solo
        && a.start == b.start
        && a.end == b.end
        && a.looping == b.looping
        && a.params == b.params
        && same_arc(&a.full, &b.full)
        && same_arc(&a.prepared, &b.prepared)
}

/// Fichier de la sauvegarde automatique (projet complet, sons enregistrés à côté).
fn autosave_path() -> Option<PathBuf> {
    Skin::settings_dir().map(|d| d.join("secours").join("session.mpcproj"))
}

/// Au lancement, la sauvegarde de la session précédente est mise de côté (dossier
/// « secours-precedent ») : la nouvelle session peut se sauvegarder sans l'écraser, même si
/// l'on ne répond pas tout de suite à la proposition de reprise. Renvoie le projet à reprendre.
fn set_aside_previous_session() -> Option<PathBuf> {
    let current = autosave_path()?;
    let dir = current.parent()?;
    let aside = dir.with_file_name("secours-precedent");
    if current.exists() {
        let _ = std::fs::remove_dir_all(&aside);
        std::fs::rename(dir, &aside).ok()?;
    }
    let previous = aside.join("session.mpcproj");
    previous.exists().then_some(previous)
}

/// Partie visible de la forme d'onde, en échantillons. `span == 0` : le son entier.
#[derive(Default, Clone, Copy)]
struct WaveView {
    pad: usize,
    len: usize,
    start: f64,
    span: f64,
}

impl WaveView {
    /// Au moins quelques dizaines d'échantillons visibles au zoom maximum.
    const MIN_SPAN: f64 = 48.0;

    fn for_sound(&mut self, pad: usize, len: usize) {
        if self.pad != pad || self.len != len || self.span <= 0.0 {
            *self = WaveView {
                pad,
                len,
                start: 0.0,
                span: len as f64,
            };
        }
    }

    fn zoom(&self) -> f64 {
        self.len as f64 / self.span.max(1.0)
    }

    fn clamp(&mut self) {
        let len = self.len as f64;
        self.span = self.span.clamp(Self::MIN_SPAN.min(len), len.max(1.0));
        self.start = self.start.clamp(0.0, (len - self.span).max(0.0));
    }

    /// Zoome d'un facteur `f` (> 1 : rapproche) en gardant fixe l'échantillon à la fraction `at`.
    fn zoom_by(&mut self, f: f64, at: f64) {
        let anchor = self.start + at * self.span;
        self.span /= f;
        self.clamp();
        self.start = anchor - at * self.span;
        self.clamp();
    }

    /// Montre la zone a..b avec un peu de marge.
    fn show(&mut self, a: usize, b: usize) {
        let w = (b.saturating_sub(a)) as f64;
        self.span = w * 1.1;
        self.clamp();
        self.start = a as f64 - (self.span - w) / 2.0;
        self.clamp();
    }
}

/// Intervalle de la sauvegarde automatique.
const AUTOSAVE_EVERY: std::time::Duration = std::time::Duration::from_secs(30);

/// Nombre d'opérations qu'on peut annuler.
const UNDO_DEPTH: usize = 200;
/// « Caler et découper » : part d'une mesure qui peut manquer en fin de son (l'étirement
/// arrondit la durée) sans refuser la boucle — 1 % d'une mesure, quelques millisecondes.
const LOCK_SLICE_TOLERANCE: f64 = 0.01;

const PEAK_COLUMNS: usize = 1024;
/// Hauteur réservée aux touches d'écoute PLAY / STOP sous la forme d'onde (plein écran).
const LISTEN_KEYS_HEIGHT: f32 = 106.0;
/// Largeur réservée à la réglette de vitesse à droite de la forme d'onde (écart compris).
const PITCH_FADER_WIDTH: f32 = 86.0;

/// Octaves proposées pour le pad 1 en mode 16 HAUTEURS.
const PITCH_OCTAVES: std::ops::RangeInclusive<i8> = -2..=1;

/// 16 HAUTEURS : hauteur du pad `pad` (0 = pad 1), en demi-tons.
fn sixteen_pitch(pad: usize, octave: i8) -> i8 {
    octave * 12 + pad.min(NUM_PADS - 1) as i8
}

/// Écart de hauteur affiché sur les pads et dans la grille : « +3 », « −5 » (0 : « 0 »).
fn pitch_label(pitch: i8) -> String {
    match pitch {
        0 => "0".into(),
        p if p < 0 => format!("−{}", p.unsigned_abs()),
        p => format!("+{p}"),
    }
}

/// 16 LEVELS : vélocité du pad `pad` (0 = pad 1, le plus doux ; 15 = pad 16, 127).
fn sixteen_level_velocity(pad: usize) -> u8 {
    (((pad.min(NUM_PADS - 1) + 1) * 127).div_ceil(NUM_PADS)) as u8
}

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
    Record,
    Song,
    Midi,
    #[cfg(feature = "stems")]
    Stems,
}

/// Fichier projet (.mpcproj, JSON) : séquences, song, tempo, réglages et emplacement des sons.
#[derive(Serialize, Deserialize)]
struct ProjectFile {
    version: u32,
    bpm: f32,
    swing: f32,
    /// Ancienne case « Couleur » : décochée = son d'origine, relue comme la machine « Neutre ».
    /// Toujours écrite (vraie sauf en Neutre) pour que les anciennes versions relisent le projet.
    #[serde(default = "skin::yes")]
    colour_on: bool,
    /// Machine émulée (son, polyphonie, horloge). Absent des anciens projets : MPC60.
    #[serde(default)]
    machine: Machine,
    sequences: Vec<Sequence>,
    current: usize,
    song: Vec<SongStep>,
    song_mode: bool,
    fx: FxParams,
    pads: Vec<PadFile>,
}

#[derive(Serialize, Deserialize, Default)]
struct PadFile {
    name: String,
    /// Piste coupée. Absent des anciens projets : non.
    #[serde(default)]
    muted: bool,
    #[serde(default)]
    solo: bool,
    /// Chemin du son, relatif au dossier du projet si possible.
    file: Option<String>,
    start: usize,
    end: usize,
    looping: bool,
    params: PadParams,
    /// Repère « 1 » de la grille des temps, s'il a été déplacé à la main.
    #[serde(default)]
    beat_anchor: Option<usize>,
}

pub struct App {
    ctrl: Controller,
    position: Arc<AtomicU32>,
    _audio: AudioOutput,
    sample_rate: u32,
    pads: Vec<Pad>,
    bpm: f32,
    swing: f32,
    playing: bool,
    paused: bool,
    skin: Skin,
    machine: Machine,
    visible_rows: usize,
    status: String,
    recording: bool,
    midi_rx: Receiver<midi::MidiHit>,
    midi: MidiInputs,
    flash: [Option<Instant>; NUM_PADS],
    selected: usize,
    tab: Tab,
    /// Page « Sample » (forme d'onde, Enregistrer, Song, MIDI…) affichée sur toute la fenêtre
    /// à la place du séquenceur et des pads.
    sample_open: bool,
    /// Touche FULL LEVEL des pads : chaque coup part à la vélocité maximale (127).
    full_level: bool,
    /// Touche 16 LEVELS : le son de ce pad joue sur les 16 pads, du plus doux (pad 1) au plus
    /// fort (pad 16).
    sixteen_levels: Option<usize>,
    /// Touche 16 HAUTEURS : le son de ce pad joue sur les 16 pads, un demi-ton de plus par pad.
    sixteen_pitches: Option<usize>,
    /// Octave du pad 1 en mode 16 HAUTEURS (0 = hauteur du pad).
    pitch_octave: i8,
    /// Le mode 16 HAUTEURS, partagé avec les entrées MIDI.
    pitch_keys: Arc<midi::PitchKeys>,
    /// Pads 4×4 réellement frappés (souris, clavier) : ils s'allument, même en 16 LEVELS et 16 HAUTEURS.
    pad_lit: [Option<Instant>; NUM_PADS],
    /// Écran « Table de mixage » affiché à la place du séquenceur et des pads.
    mixer_open: bool,
    /// Écran Autotune (touche AUTOTUNE, à droite des pads).
    autotune_open: bool,
    /// Analyse de hauteur de la piste montrée dans l'écran Autotune.
    autotune_cache: autotune_ui::AutotuneCache,
    /// Écran Harmoniser (touche HARMONISER, à droite des pads), et ses réglages.
    harmonie_open: bool,
    harmonie: harmonie_ui::Harmonie,
    /// Crêtes envoyées par le moteur, et leur affichage (vu-mètres de la table de mixage).
    meters: Arc<[AtomicU32; engine::METERS]>,
    meter_state: mixer::Meters,
    mixer_wheel_acc: f32,
    /// Spectre du son du pad sélectionné, pour la section Égaliseur de l'inspecteur.
    eq_spectrum: eq_tab::SpectrumCache,
    fx: FxParams,
    onset_sensitivity: f32,
    /// Départ des boucles automatiques (début de la zone ou premier coup).
    loop_anchor: LoopAnchor,
    /// Premier coup après DÉBUT, mémorisé : (pad, son, début, fin) → position.
    first_hit: Option<(TempoKey, Option<usize>)>,
    /// Repères de temps et de mesure sur la forme d'onde.
    beat_grid: bool,
    /// Méthode d'étirement choisie dans « Tempo du son ».
    stretch_method: stretch::Methode,
    /// Réglages de la section « Autotune » de l'inspecteur.
    autotune: crate::autotune::Reglages,
    /// Bibliothèque de sons, kits et projets (panneau de gauche).
    library: library::Library,
    /// Premier coup de la zone, mémorisé pour la grille des temps (comme `first_hit`).
    grid_hit: Option<(TempoKey, Option<usize>)>,
    /// On est en train de glisser le repère « 1 » de la grille.
    dragging_anchor: bool,
    rec_inputs: Vec<String>,
    rec_input: usize,
    rec_threshold: f32,
    rec: Option<Recording>,
    sequences: Vec<Sequence>,
    current: usize,
    song: Vec<SongStep>,
    song_mode: bool,
    /// Ordre des séquences actuellement envoyé au moteur.
    order: Vec<usize>,
    section_pos: Arc<AtomicU32>,
    /// Position de lecture de chaque pad (tête de lecture de la forme d'onde).
    pad_pos: Arc<[AtomicU32; NUM_PADS]>,
    quantize: Quantize,
    default_velocity: u8,
    note_repeat: bool,
    repeat_rate: Quantize,
    repeat_flag: Arc<AtomicBool>,
    repeat_rx: rtrb::Consumer<RepeatHit>,
    held: [bool; NUM_PADS],
    mouse_repeat: Option<usize>,
    wheel_acc: f32,
    knob_wheel_acc: f32,
    /// Molette des boutons de volume de piste.
    vol_wheel_acc: f32,
    /// Note réglée par la molette de vélocité : (séquence, pad, début, fin de la case).
    vel_target: Option<(usize, usize, u32, u32)>,
    /// Décalage horizontal à appliquer à la grille (suivi de la tête de lecture).
    grid_scroll: Option<f32>,
    midi_out: MidiOut,
    midi_out_names: Vec<String>,
    project_path: Option<PathBuf>,
    updater: Updater,
    update_dismissed: bool,
    /// État après la dernière opération enregistrée, et piles Annuler / Rétablir.
    last_state: Option<Snapshot>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// Compteur de modifications (pour la sauvegarde automatique).
    changes: u64,
    ui_ctx: egui::Context,
    /// Sauvegarde automatique : nombre de modifications déjà écrites, et quand.
    autosaved_changes: u64,
    last_autosave: Instant,
    /// Une session précédente peut être reprise (fenêtre au démarrage).
    recovery: Option<PathBuf>,
    /// Ligne dont la suppression attend une confirmation (fenêtre « Retirer la ligne ? »).
    confirm_remove_row: Option<usize>,
    /// Piste en cours de renommage (clic droit sur son nom) et le texte tapé.
    renaming: Option<(usize, String)>,
    /// Zoom de la forme d'onde : partie visible du son (pad, longueur, début, largeur).
    wave_view: WaveView,
    /// Fenêtre « Aide » ouverte, et chapitre affiché.
    help_open: bool,
    help_chapter: usize,
    /// Texte tapé dans « Rechercher dans l'aide ».
    help_query: String,
    /// Avec une recherche : afficher la liste des résultats (sinon le chapitre choisi).
    help_show_results: bool,
    /// Tempo détecté de la zone affichée : (pad, son, début, fin) → résultat, et facteur ×2 / ÷2
    /// choisi par l'utilisateur. Recalculé seulement quand la zone change.
    tempo: Option<(TempoKey, Option<TempoEstimate>, f32)>,
    /// Onglet Stems : son du pad séparé, séparation en cours, résultat.
    #[cfg(feature = "stems")]
    stems: stems_tab::StemsState,
}

/// Zone jouée d'un pad ramenée au son d'origine : `start..end` comptent en échantillons du
/// son préparé (`full_len`, au taux du moteur), le son d'origine en a `src_len`.
fn zone_in_source(start: usize, end: usize, full_len: usize, src_len: usize) -> (usize, usize) {
    if full_len == 0 || src_len == 0 {
        return (0, 0);
    }
    let map = |i: usize| ((i.min(full_len) as u128 * src_len as u128) / full_len as u128) as usize;
    let (a, b) = (map(start), map(end).min(src_len));
    (a.min(b), b)
}

mod autotune_ui;
mod eq_tab;
mod harmonie_ui;
mod inspector;
mod library;
mod mixer;
mod pads;
#[cfg(feature = "stems")]
mod stems_tab;

/// Prépare des sons (couleur de la machine, fréquence du moteur) sur plusieurs threads,
/// dans l'ordre reçu.
fn prepare_parallel(
    items: Vec<(String, Arc<(Vec<f32>, u32)>)>,
    rate: u32,
    colour: Option<ColourParams>,
) -> Vec<Arc<Sample>> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let chunk = items.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let handles: Vec<_> = items
            .chunks(chunk)
            .map(|part| {
                scope.spawn(move || {
                    part.iter()
                        .map(|(name, src)| {
                            Arc::new(Sample::prepare(name, &src.0, src.1, rate, colour.as_ref()))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("préparation d'un son"))
            .collect()
    })
}

/// Ce qui identifie la zone analysée : pad, adresse de l'audio, début, fin.
type TempoKey = (usize, usize, usize, usize);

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
            .with_inner_size([1400.0, 900.0])
            .with_title(format!("MPC Sampler {}", update::VERSION)),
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
        let section_pos = engine.section_handle();
        let pad_pos = engine.pad_positions();
        let meters = engine.meters();
        let repeat_rx = engine.repeat_output();
        let midi_out = MidiOut::start(engine.midi_output());
        let _audio = audio::start(engine)?;
        let (midi_tx, midi_rx) = mpsc::channel();
        let repeat_flag = Arc::new(AtomicBool::new(false));
        let prefs = skin::Settings::load();
        let skin = prefs.skin;
        skin.apply(&ctx);
        let ui_ctx = ctx.clone();
        let pitch_keys = Arc::new(midi::PitchKeys::default());
        let midi = midi::connect_all(
            midi_ctrls,
            midi_tx,
            repeat_flag.clone(),
            pitch_keys.clone(),
            move || ctx.request_repaint(),
        );
        let mut app = Self {
            ctrl,
            position,
            _audio,
            sample_rate,
            pads: (0..NUM_PADS).map(|_| Pad::default()).collect(),
            bpm: 92.0,
            swing: prefs.machine().clock().snap_swing(58.0),
            playing: false,
            paused: false,
            skin,
            machine: prefs.machine(),
            visible_rows: 8,
            status: String::new(),
            recording: false,
            midi_rx,
            midi,
            flash: [None; NUM_PADS],
            selected: 0,
            tab: Tab::Sample,
            sample_open: false,
            full_level: false,
            sixteen_levels: None,
            sixteen_pitches: None,
            pitch_octave: 0,
            pitch_keys,
            pad_lit: [None; NUM_PADS],
            mixer_open: false,
            autotune_open: false,
            autotune_cache: None,
            harmonie_open: false,
            harmonie: Default::default(),
            meters,
            meter_state: Default::default(),
            mixer_wheel_acc: 0.0,
            eq_spectrum: Default::default(),
            fx: FxParams::default(),
            onset_sensitivity: 0.5,
            loop_anchor: LoopAnchor::default(),
            first_hit: None,
            beat_grid: prefs.beat_grid,
            stretch_method: prefs.stretch_method,
            autotune: Default::default(),
            library: library::Library::new(
                prefs.library_open,
                prefs.library_dir.clone(),
                prefs.recent_projects.clone(),
            ),
            grid_hit: None,
            dragging_anchor: false,
            tempo: None,
            #[cfg(feature = "stems")]
            stems: Default::default(),
            rec_inputs: Vec::new(),
            rec_input: 0,
            rec_threshold: 0.05,
            rec: None,
            sequences: vec![Sequence::empty(1)],
            current: 0,
            song: vec![SongStep {
                sequence: 0,
                repeats: 1,
            }],
            song_mode: false,
            order: vec![0],
            section_pos,
            pad_pos,
            quantize: Quantize::Sixteenth,
            default_velocity: 100,
            note_repeat: false,
            repeat_rate: Quantize::Sixteenth,
            repeat_flag,
            repeat_rx,
            held: [false; NUM_PADS],
            mouse_repeat: None,
            wheel_acc: 0.0,
            knob_wheel_acc: 0.0,
            vol_wheel_acc: 0.0,
            vel_target: None,
            grid_scroll: None,
            midi_out,
            midi_out_names: midi::output_names(),
            project_path: None,
            updater: Updater::default(),
            update_dismissed: false,
            last_state: None,
            undo: Vec::new(),
            redo: Vec::new(),
            changes: 0,
            ui_ctx: ui_ctx.clone(),
            autosaved_changes: 0,
            last_autosave: Instant::now(),
            recovery: set_aside_previous_session(),
            confirm_remove_row: None,
            renaming: None,
            wave_view: WaveView::default(),
            help_open: false,
            help_chapter: 0,
            help_query: String::new(),
            help_show_results: false,
        };
        // Au démarrage de l'app Mac, on regarde s'il existe une nouvelle version.
        if update::current_bundle().is_some()
            || std::env::var_os("MPC_SAMPLER_CHECK_UPDATE").is_some()
        {
            app.updater.check(&ui_ctx);
        }
        match kit.or_else(|| find_resource("kit-acoustique")) {
            Some(dir) => app.load_kit(&dir),
            None => {
                for (i, (name, data)) in synth::demo_kit(44_100).into_iter().enumerate() {
                    app.set_source(i, name.to_string(), data, 44_100);
                }
                app.status = "Batterie synthétique chargée".into();
            }
        }
        let mut first = find_resource("acoustique.txt")
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| Pattern::parse(&t).ok())
            .unwrap_or_else(Pattern::demo);
        first.name = "Séquence 1".into();
        app.sequences = vec![first];
        if !app.midi.names.is_empty() {
            app.status = format!("{} · MIDI : {}", app.status, app.midi.names.join(", "));
        }
        app.push_all();
        Ok(app)
    }

    fn colour_params(&self) -> Option<ColourParams> {
        self.machine.colour()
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
        self.set_prepared(pad, name, Arc::new((mono, sr)), full);
    }

    /// Comme [`Self::set_source`], avec le son déjà préparé (calculé hors de l'interface).
    fn set_prepared(
        &mut self,
        pad: usize,
        name: String,
        source: Arc<(Vec<f32>, u32)>,
        full: Arc<Sample>,
    ) {
        let p = &mut self.pads[pad];
        p.name = name;
        p.source = Some(source);
        p.path = None;
        p.tag = None;
        p.start = 0;
        p.end = full.data.len();
        p.looping = false;
        p.beat_anchor = None;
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
            let src_path = self.pads[pad].path.clone();
            let tag = self.pads[pad].tag;
            let t = &mut self.pads[target];
            t.tag = tag;
            t.name = format!("{base} {}", i + 1);
            t.source = Some(source.clone());
            t.path = src_path;
            t.full = Some(full.clone());
            t.peaks = peaks;
            t.start = bounds[i];
            t.end = bounds[i + 1];
            t.looping = false;
            t.beat_anchor = None;
            self.apply_region(target);
        }
        self.visible_rows = self.visible_rows.max(pad + n);
        self.status = format!(
            "{n} tranches placées sur les pads {} à {}",
            pad + 1,
            pad + n
        );
    }

    /// Grille des temps du pad : (repère « 1 », tempo, le tempo vient-il du son). Le tempo est
    /// celui trouvé dans la zone (avec ×2 / ÷2), sinon celui du projet ; le « 1 » est le repère
    /// déplacé à la main, sinon le premier coup après DÉBUT, sinon DÉBUT.
    fn beat_grid_of(&mut self, pad: usize) -> Option<(usize, f32, bool)> {
        let full = self.pads[pad].full.clone()?;
        let (start, end) = (
            self.pads[pad].start,
            self.pads[pad].end.min(full.data.len()),
        );
        let sound = self.tempo.as_ref().and_then(|(k, est, factor)| {
            (k.0 == pad && Arc::as_ptr(&full.data) as usize == k.1)
                .then(|| est.map(|e| e.bpm * factor))
                .flatten()
        });
        let anchor = match self.pads[pad].beat_anchor {
            Some(a) => a.min(full.data.len()),
            None => {
                let key = (pad, Arc::as_ptr(&full.data) as usize, start, end);
                if self.grid_hit.is_none_or(|(k, _)| k != key) {
                    let hit = (start < end)
                        .then(|| tempo::first_hit(&full.data[start..end], self.sample_rate))
                        .flatten()
                        .map(|h| start + h);
                    self.grid_hit = Some((key, hit));
                }
                self.grid_hit.and_then(|(_, h)| h).unwrap_or(start)
            }
        };
        Some((anchor, sound.unwrap_or(self.bpm), sound.is_some()))
    }

    /// Découpe la zone du pad sélectionné sur la grille des temps (`every` = 1 : chaque temps,
    /// 4 : chaque mesure).
    fn chop_on_grid(&mut self, every: i64) {
        let pad = self.selected;
        let Some((anchor, bpm, _)) = self.beat_grid_of(pad) else {
            return;
        };
        let (start, end) = (self.pads[pad].start, self.pads[pad].end);
        let cuts = tempo::grid_cuts(anchor, bpm, self.sample_rate, start, end, every);
        if cuts.is_empty() {
            self.status = "Aucun repère dans la zone : élargis DÉBUT–FIN".into();
            return;
        }
        self.chop(cuts);
    }

    /// « ⧉ Copier la zone » : copie le son du pad sur le premier pad vide, en ne gardant que ce
    /// qui est entre DÉBUT et FIN (le reste est effacé dans la copie). Le pad d'origine ne
    /// change pas ; la copie reprend ses réglages et devient le pad sélectionné.
    fn copy_zone(&mut self, pad: usize) {
        let p = &self.pads[pad];
        let (Some(full), Some(source)) = (p.full.clone(), p.source.clone()) else {
            return;
        };
        let (a, b) = zone_in_source(p.start, p.end, full.data.len(), source.0.len());
        if b <= a {
            self.status = "La zone entre DÉBUT et FIN est vide".into();
            return;
        }
        let Some(target) = (pad + 1..NUM_PADS)
            .chain(0..pad)
            .find(|&i| self.pads[i].full.is_none())
        else {
            self.status = "Aucun pad vide pour recevoir la copie : retire d'abord un son".into();
            return;
        };
        let name = format!("{} (zone)", p.name);
        let params = p.params;
        let tag = p.tag;
        let data = source.0[a..b].to_vec();
        let sr = source.1;
        let secs = data.len() as f32 / sr as f32;
        self.set_source(target, name, data, sr);
        self.pads[target].params = params;
        self.pads[target].tag = tag;
        self.apply_params(target);
        self.selected = target;
        self.status = format!(
            "Zone du pad {} copiée sur le pad {} ({secs:.2} s, avant DÉBUT et après FIN effacés). \
             Cmd+Z pour annuler.",
            pad + 1,
            target + 1
        );
    }

    /// « Rogner » : ne garde du son du pad que ce qui est entre DÉBUT et FIN, sur le même pad
    /// (le reste est effacé). Les marqueurs passent aux deux bouts du son rogné. Seul ce pad
    /// change : les tranches qui partageaient le même son gardent l'original. Cmd+Z revient.
    fn trim_zone(&mut self, pad: usize) {
        let p = &self.pads[pad];
        let (Some(full), Some(source)) = (p.full.clone(), p.source.clone()) else {
            return;
        };
        let (a, b) = zone_in_source(p.start, p.end, full.data.len(), source.0.len());
        if b <= a + 1 {
            self.status = "La zone entre DÉBUT et FIN est vide".into();
            return;
        }
        if a == 0 && b == source.0.len() {
            self.status = "Rien à rogner : DÉBUT et FIN sont déjà aux deux bouts du son".into();
            return;
        }
        let new_src = Arc::new((source.0[a..b].to_vec(), source.1));
        let prepared = Arc::new(Sample::prepare(
            &p.name,
            &new_src.0,
            new_src.1,
            self.sample_rate,
            self.colour_params().as_ref(),
        ));
        let secs = new_src.0.len() as f32 / new_src.1 as f32;
        let p = &mut self.pads[pad];
        p.peaks = compute_peaks(&prepared.data);
        p.start = 0;
        p.end = prepared.data.len();
        p.beat_anchor = None;
        p.source = Some(new_src);
        p.full = Some(prepared);
        // Le son n'est plus celui du fichier : le projet en gardera une copie WAV.
        p.path = None;
        self.wave_view = WaveView::default();
        self.apply_region(pad);
        self.status = format!(
            "Pad {} rogné : il reste {secs:.2} s (avant DÉBUT et après FIN effacés). Cmd+Z pour \
             annuler.",
            pad + 1
        );
    }

    /// « ◀ Inverser » : retourne le son entre DÉBUT et FIN (lecture à l'envers, façon
    /// « Reverse » des MPC). Les marqueurs ne bougent pas ; rappuyer remet le son à l'endroit.
    /// Seul ce pad change : les tranches qui partageaient le même son gardent l'original.
    fn reverse_zone(&mut self, pad: usize) {
        let p = &self.pads[pad];
        let (Some(full), Some(source)) = (p.full.clone(), p.source.clone()) else {
            return;
        };
        let (a, b) = zone_in_source(p.start, p.end, full.data.len(), source.0.len());
        if b <= a + 1 {
            self.status = "La zone entre DÉBUT et FIN est vide".into();
            return;
        }
        let mut data = source.0.clone();
        data[a..b].reverse();
        let new_src = Arc::new((data, source.1));
        let prepared = Arc::new(Sample::prepare(
            &p.name,
            &new_src.0,
            new_src.1,
            self.sample_rate,
            self.colour_params().as_ref(),
        ));
        let (start, end) = (p.start, p.end);
        let p = &mut self.pads[pad];
        p.peaks = compute_peaks(&prepared.data);
        p.end = end.min(prepared.data.len());
        p.start = start.min(p.end.saturating_sub(1));
        p.source = Some(new_src);
        p.full = Some(prepared);
        // Le son n'est plus celui du fichier : le projet en gardera une copie WAV.
        p.path = None;
        self.apply_region(pad);
        self.status = format!(
            "Zone du pad {} inversée (lue à l'envers). Rappuie sur « ◀ Inverser » ou Cmd+Z pour \
             revenir.",
            pad + 1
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
                self.pads[pad].path = Some(path.to_path_buf());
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
        // Les sons distincts sont recalculés en parallèle (stems de morceaux entiers : long).
        type SourceKey = *const (Vec<f32>, u32);
        let mut jobs: Vec<(SourceKey, String, Arc<(Vec<f32>, u32)>)> = Vec::new();
        for pad in &self.pads {
            if let Some(src) = &pad.source {
                let key = Arc::as_ptr(src);
                if !jobs.iter().any(|(k, _, _)| *k == key) {
                    jobs.push((key, pad.name.clone(), src.clone()));
                }
            }
        }
        let colour = self.colour_params();
        let rate = self.sample_rate;
        let prepared = prepare_parallel(
            jobs.iter()
                .map(|(_, name, src)| (name.clone(), src.clone()))
                .collect(),
            rate,
            colour,
        );
        let done: Vec<(SourceKey, Arc<Sample>)> =
            jobs.iter().map(|(k, _, _)| *k).zip(prepared).collect();
        for pad in 0..NUM_PADS {
            let Some(src) = self.pads[pad].source.clone() else {
                continue;
            };
            let key = Arc::as_ptr(&src);
            let Some((_, full)) = done.iter().find(|(k, _)| *k == key) else {
                continue;
            };
            let full = full.clone();
            self.pads[pad].peaks = compute_peaks(&full.data);
            self.pads[pad].full = Some(full);
            self.apply_region(pad);
        }
    }

    /// La séquence en cours d'édition.
    fn seq(&self) -> &Sequence {
        &self.sequences[self.current]
    }

    fn seq_mut(&mut self) -> &mut Sequence {
        &mut self.sequences[self.current]
    }

    /// Envoie au moteur l'enchaînement à jouer : la séquence courante en boucle, ou la liste du mode Song.
    fn push_arrangement(&mut self) {
        let mut order = if self.song_mode {
            song_order(&self.song, self.sequences.len())
        } else {
            Vec::new()
        };
        if order.is_empty() {
            order.push(self.current);
        }
        let sections: Vec<Sequence> = order.iter().map(|&i| self.sequences[i].clone()).collect();
        self.order = order;
        self.ctrl.send(Command::SetArrangement(Box::new(sections)));
    }

    fn push_all(&mut self) {
        self.ctrl.send(Command::SetMachine(self.machine));
        self.ctrl.send(Command::SetTempo(self.bpm));
        self.ctrl.send(Command::SetSwing(self.swing));
        self.ctrl.send(Command::SetFx(self.fx));
        self.ctrl
            .send(Command::SetRepeatRate(self.repeat_rate.ticks()));
        self.push_arrangement();
    }

    /// Espace : lecture / arrêt (depuis la pause, Espace relance la lecture).
    fn toggle_play(&mut self) {
        if self.playing {
            self.stop();
        } else {
            self.play();
        }
    }

    fn play(&mut self) {
        self.playing = true;
        self.paused = false;
        self.ctrl.send(Command::Play);
    }

    fn pause(&mut self) {
        if self.playing {
            self.playing = false;
            self.paused = true;
            self.ctrl.send(Command::Pause);
        }
    }

    fn stop(&mut self) {
        self.playing = false;
        self.paused = false;
        self.ctrl.send(Command::Stop);
    }

    /// Texte de l'écran LCD : séquence, position, tempo, état du transport.
    fn lcd_lines(&self) -> Vec<String> {
        let seq = if self.playing || self.paused {
            self.playing_sequence().unwrap_or(self.current)
        } else {
            self.current
        };
        let (bar, beat) = if self.playing || self.paused {
            let pos = self.position.load(Ordering::Relaxed);
            if pos == u32::MAX {
                (1, 1)
            } else {
                (pos / (PPQN * 4) + 1, (pos % (PPQN * 4)) / PPQN + 1)
            }
        } else {
            (1, 1)
        };
        let state = if self.playing {
            "▶ LECTURE"
        } else if self.paused {
            "II PAUSE"
        } else {
            "■ STOP"
        };
        let rec = if self.recording { "  ● REC" } else { "" };
        vec![
            format!("SEQ {:02}  MESURE {bar}.{beat}", seq + 1),
            format!("TEMPO {:.1}  SWING {:.0}%", self.bpm, self.swing),
            format!("{state}{rec}"),
        ]
    }

    /// Index (dans `sequences`) de la séquence que le moteur joue en ce moment.
    fn playing_sequence(&self) -> Option<usize> {
        let section = self.section_pos.load(Ordering::Relaxed) as usize;
        self.order.get(section).copied()
    }

    /// Un pad vient d'être joué (souris, clavier ou MIDI) : allume-le et, en enregistrement,
    /// l'inscrit dans la séquence qui joue.
    fn pad_hit(&mut self, pad: usize, velocity: u8, pitch: i8, already_sent: bool) {
        if !already_sent {
            self.ctrl.send(Command::Trigger {
                pad,
                velocity,
                pitch,
            });
        }
        self.flash[pad] = Some(Instant::now());
        self.visible_rows = self.visible_rows.max(pad + 1);
        if self.recording && self.playing {
            let section = self.section_pos.load(Ordering::Relaxed);
            let pos = self.position.load(Ordering::Relaxed);
            self.record_note((pad, velocity, pitch), section, pos, true);
        }
    }

    /// Écoute du sample (page Sample) : relancer coupe l'écoute en cours (mini-fondu anti-clic)
    /// au lieu de superposer les deux lectures.
    fn listen_pad(&mut self, pad: usize) {
        self.ctrl.send(Command::StopPad(pad));
        self.pad_hit(pad, self.default_velocity.max(100), 0, false);
    }

    /// Inscrit une note (pad, vélocité, hauteur) jouée à `pos` (tick dans la section `section`), quantifiée selon le réglage.
    /// `live` : le coup a déjà été entendu, il ne faut pas le rejouer s'il est calé juste après.
    fn record_note(
        &mut self,
        (pad, velocity, pitch): (usize, u8, i8),
        section: u32,
        pos: u32,
        live: bool,
    ) {
        if pos == u32::MAX {
            return;
        }
        let Some(&idx) = self.order.get(section as usize) else {
            return;
        };
        let single = self.order.len() == 1;
        let seq = &mut self.sequences[idx];
        let len = seq.length_ticks();
        let pos = pos % len.max(1);
        let tick = match self.quantize {
            Quantize::Off => pos,
            q => q.apply(pos, len),
        };
        seq.add(Note {
            tick,
            pad,
            velocity,
            pitch,
        });
        let ahead = tick > pos || (tick < pos && single && pos - tick > len / 2);
        if live && ahead {
            self.ctrl.send(Command::SkipOnce { pad, tick, pitch });
        }
        self.push_arrangement();
    }

    fn export(&mut self, path: &Path) {
        let mut engine = Engine::new(self.sample_rate);
        for (i, p) in self.pads.iter().enumerate() {
            if let Some(s) = &p.prepared {
                engine.set_sample(i, s.clone());
            }
            engine.set_pad_params(i, p.params);
            engine.set_mute(i, self.silenced(i));
        }
        engine.set_fx(self.fx);
        engine.set_tempo(self.bpm);
        engine.set_machine(self.machine);
        engine.set_swing(self.swing);
        let song = self.song_mode && self.order.len() > 1;
        engine.set_arrangement(
            self.order
                .iter()
                .map(|&i| self.sequences[i].clone())
                .collect(),
        );
        let loops = if song { 1 } else { 4 };
        let audio = engine.render_loops(loops, 1.5);
        self.status = match formats::write_file(path, &audio, 2, self.sample_rate) {
            Ok(()) if song => format!("Exporté : {} (morceau entier)", path.display()),
            Ok(()) => format!("Exporté : {} (4 tours)", path.display()),
            Err(e) => format!("Erreur : {e:#}"),
        };
    }

    // ---------- Projet ----------

    fn save_project(&mut self, path: &Path) {
        self.status = match self.write_project(path) {
            Ok(n) => {
                self.project_path = Some(path.to_path_buf());
                self.remember_project(path);
                if n > 0 {
                    format!("Projet enregistré : {} ({n} sons copiés)", path.display())
                } else {
                    format!("Projet enregistré : {}", path.display())
                }
            }
            Err(e) => format!("Erreur : {e:#}"),
        };
    }

    /// Écrit le projet ; tous les sons sont rangés dans `<projet>_sons/` : les sons sans
    /// fichier (enregistrés, synthétiques) y sont écrits en WAV, les sons chargés depuis un
    /// fichier hors du dossier du projet y sont copiés tels quels. Renvoie le nombre de sons
    /// copiés.
    fn write_project(&self, path: &Path) -> Result<usize> {
        let dir = path.parent().unwrap_or(Path::new("."));
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "projet".into());
        let sounds_dir = dir.join(format!("{stem}_sons"));
        let mut written: Vec<(*const (Vec<f32>, u32), String)> = Vec::new();
        let mut pads = Vec::new();
        for (i, p) in self.pads.iter().enumerate() {
            let mut file = None;
            if let Some(src) = &p.source {
                file = match &p.path {
                    Some(f) if f.exists() => {
                        let rel = relative_to(f, dir);
                        if !Path::new(&rel).is_absolute() {
                            // Déjà dans le dossier du projet : on garde le chemin relatif.
                            Some(rel)
                        } else {
                            // Son externe : copié dans `<projet>_sons/` pour que le projet
                            // reste complet si le fichier d'origine est déplacé.
                            let key = Arc::as_ptr(src);
                            match written.iter().find(|(k, _)| *k == key) {
                                Some((_, f)) => Some(f.clone()),
                                None => {
                                    std::fs::create_dir_all(&sounds_dir)?;
                                    let original = f
                                        .file_name()
                                        .map(|n| n.to_string_lossy().into_owned())
                                        .unwrap_or_else(|| "son.wav".into());
                                    let dest =
                                        sounds_dir.join(format!("pad{:02}-{original}", i + 1));
                                    // Déjà copié (sauvegarde précédente ou automatique) : pas
                                    // besoin de recopier un gros fichier toutes les 30 s. On
                                    // recopie si l'original a changé depuis (taille ou date).
                                    if !already_copied(f, &dest) {
                                        std::fs::copy(f, &dest)?;
                                    }
                                    let rel = relative_to(&dest, dir);
                                    written.push((key, rel.clone()));
                                    Some(rel)
                                }
                            }
                        }
                    }
                    _ => {
                        let key = Arc::as_ptr(src);
                        match written.iter().find(|(k, _)| *k == key) {
                            Some((_, f)) => Some(f.clone()),
                            None => {
                                std::fs::create_dir_all(&sounds_dir)?;
                                let f = sounds_dir.join(format!(
                                    "pad{:02}-{}.wav",
                                    i + 1,
                                    safe_name(&p.name)
                                ));
                                sample::write_wav_mono(&f, &src.0, src.1)?;
                                let rel = relative_to(&f, dir);
                                written.push((key, rel.clone()));
                                Some(rel)
                            }
                        }
                    }
                };
            }
            pads.push(PadFile {
                name: p.name.clone(),
                muted: p.muted,
                solo: p.solo,
                file,
                start: p.start,
                end: p.end,
                looping: p.looping,
                params: p.params,
                beat_anchor: p.beat_anchor,
            });
        }
        let project = ProjectFile {
            version: 1,
            bpm: self.bpm,
            swing: self.swing,
            colour_on: self.machine != Machine::Neutre,
            machine: self.machine,
            sequences: self.sequences.clone(),
            current: self.current,
            song: self.song.clone(),
            song_mode: self.song_mode,
            fx: self.fx,
            pads,
        };
        std::fs::write(path, serde_json::to_string_pretty(&project)?)?;
        Ok(written.len())
    }

    fn open_project(&mut self, path: &Path) {
        let result = std::fs::read_to_string(path)
            .map_err(anyhow::Error::from)
            .and_then(|t| Ok(serde_json::from_str::<ProjectFile>(&t)?));
        let project = match result {
            Ok(p) => p,
            Err(e) => {
                self.status = format!("Erreur : {e:#}");
                return;
            }
        };
        self.leave_spread_modes();
        let dir = path.parent().unwrap_or(Path::new(".")).to_path_buf();
        self.machine = if project.colour_on {
            project.machine
        } else {
            Machine::Neutre
        };
        self.ctrl.send(Command::SetMachine(self.machine));
        let mut missing = Vec::new();
        let mut loaded: Vec<(PathBuf, usize)> = Vec::new();
        for i in 0..NUM_PADS {
            let pf = project.pads.get(i);
            self.pads[i] = Pad::default();
            let Some(pf) = pf else {
                self.ctrl.send(Command::SetSample {
                    pad: i,
                    sample: Arc::new(Sample::new("", Vec::new())),
                });
                continue;
            };
            let mut ok = false;
            if let Some(f) = &pf.file {
                let mut full_path = if Path::new(f).is_absolute() {
                    PathBuf::from(f)
                } else {
                    dir.join(f)
                };
                if !full_path.exists() {
                    // Son déplacé : on le cherche dans `<projet>_sons/` puis à côté du projet.
                    if let Some(name) = full_path.file_name().map(|n| n.to_owned()) {
                        let stem = path
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "projet".into());
                        let sounds_dir = dir.join(format!("{stem}_sons"));
                        if let Some(found) = [sounds_dir.join(&name), dir.join(&name)]
                            .into_iter()
                            .find(|c| c.exists())
                        {
                            full_path = found;
                        }
                    }
                }
                if let Some(&(_, j)) = loaded.iter().find(|(p, _)| *p == full_path) {
                    // Même fichier qu'un autre pad (tranches) : on partage le son.
                    let (src, full, peaks) = (
                        self.pads[j].source.clone(),
                        self.pads[j].full.clone(),
                        self.pads[j].peaks.clone(),
                    );
                    let p = &mut self.pads[i];
                    p.source = src;
                    p.full = full;
                    p.peaks = peaks;
                    p.path = Some(full_path);
                    ok = true;
                } else {
                    match sample::read_audio_mono(&full_path) {
                        Ok((mono, sr)) => {
                            self.set_source(i, pf.name.clone(), mono, sr);
                            self.pads[i].path = Some(full_path.clone());
                            loaded.push((full_path, i));
                            ok = true;
                        }
                        Err(_) => missing.push(f.clone()),
                    }
                }
            }
            let len = self.pads[i].full.as_ref().map_or(0, |f| f.data.len());
            let p = &mut self.pads[i];
            p.name = pf.name.clone();
            p.muted = pf.muted;
            p.solo = pf.solo;
            p.params = pf.params;
            p.looping = pf.looping;
            p.beat_anchor = pf.beat_anchor.filter(|&a| a < len);
            p.end = pf.end.min(len);
            p.start = pf.start.min(p.end.saturating_sub(1));
            if p.end <= p.start {
                p.start = 0;
                p.end = len;
            }
            if ok {
                self.apply_region(i);
            } else {
                self.ctrl.send(Command::SetSample {
                    pad: i,
                    sample: Arc::new(Sample::new("", Vec::new())),
                });
            }
            self.apply_params(i);
        }
        self.push_mutes();
        self.bpm = project.bpm.clamp(30.0, 300.0);
        self.swing = self.machine.clock().snap_swing(project.swing);
        self.fx = project.fx;
        self.sequences = project.sequences;
        self.sequences.truncate(MAX_SEQUENCES);
        if self.sequences.is_empty() {
            self.sequences.push(Sequence::empty(1));
        }
        self.current = project.current.min(self.sequences.len() - 1);
        self.song = project.song;
        self.song_mode = project.song_mode;
        self.visible_rows = self
            .pads
            .iter()
            .rposition(|p| p.full.is_some())
            .map_or(8, |i| (i + 1).max(8));
        self.project_path = Some(path.to_path_buf());
        self.remember_project(path);
        self.push_all();
        self.status = if missing.is_empty() {
            format!("Projet ouvert : {}", path.display())
        } else {
            format!("Projet ouvert, sons introuvables : {}", missing.join(", "))
        };
    }

    /// « Nouveau projet » : arrête la lecture et vide tout (séquences, song, pads, effets).
    /// La machine, la couleur et le skin (réglages de l'app) ne bougent pas. Cmd+Z revient en arrière.
    fn new_project(&mut self) {
        self.stop();
        self.recording = false;
        for pad in 0..NUM_PADS {
            self.pads[pad] = Pad::default();
            self.ctrl.send(Command::SetSample {
                pad,
                sample: Arc::new(Sample::new("", Vec::new())),
            });
            self.apply_params(pad);
        }
        self.push_mutes();
        let mut first = Sequence::empty(1);
        first.name = "Séquence 1".into();
        self.sequences = vec![first];
        self.current = 0;
        self.song = vec![SongStep {
            sequence: 0,
            repeats: 1,
        }];
        self.song_mode = false;
        self.bpm = 92.0;
        self.swing = self.machine.clock().snap_swing(58.0);
        self.fx = FxParams::default();
        self.selected = 0;
        self.visible_rows = 8;
        self.sample_open = false;
        self.leave_spread_modes();
        self.first_hit = None;
        self.grid_hit = None;
        self.tempo = None;
        self.project_path = None;
        self.push_all();
        self.status = "Nouveau projet : tout est vide (Cmd+Z pour revenir en arrière)".into();
    }

    fn save_project_dialog(&mut self, save_as: bool) {
        let path = match (&self.project_path, save_as) {
            (Some(p), false) => Some(p.clone()),
            _ => rfd::FileDialog::new()
                .add_filter("Projet MPC Sampler", &["mpcproj"])
                .set_file_name("projet.mpcproj")
                .save_file()
                .map(|mut p| {
                    if p.extension().and_then(|e| e.to_str()) != Some("mpcproj") {
                        p.set_extension("mpcproj");
                    }
                    p
                }),
        };
        if let Some(p) = path {
            self.save_project(&p);
        }
    }

    // ---------- Interface ----------

    fn transport_keys(&mut self, ui: &mut egui::Ui) {
        // Gros boutons de transport, centrés entre la grille et l'éditeur de sample
        let pal = self.skin.palette();
        egui::Frame::new()
            .fill(pal.well)
            .corner_radius(CornerRadius::same(pal.radius))
            .inner_margin(egui::Margin::symmetric(12, 6))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                ui.horizontal(|ui| {
                    let rec = skin::transport_key(ui, self.skin, TransportKey::Rec, self.recording)
                        .on_hover_text("Armer l'enregistrement : les pads joués pendant la lecture s'inscrivent dans la séquence (quantifiés selon « Quantif. »)");
                    if rec.clicked() {
                        self.recording = !self.recording;
                    }
                    if skin::transport_key(ui, self.skin, TransportKey::Stop, false)
                        .on_hover_text("Arrêter et revenir au début")
                        .clicked()
                    {
                        self.stop();
                    }
                    if skin::transport_key(ui, self.skin, TransportKey::Play, self.playing)
                        .on_hover_text("Lecture (Espace)")
                        .clicked()
                    {
                        self.play();
                    }
                    if skin::transport_key(ui, self.skin, TransportKey::Pause, self.paused)
                        .on_hover_text("Pause : la lecture reprend au même endroit")
                        .clicked()
                    {
                        if self.paused {
                            self.play();
                        } else {
                            self.pause();
                        }
                    }
                });
            });
    }

    fn set_note_repeat(&mut self, on: bool) {
        self.note_repeat = on;
        self.repeat_flag.store(on, Ordering::Relaxed);
        if !on {
            self.ctrl.send(Command::StopRepeats);
            self.mouse_repeat = None;
        }
    }

    /// Pad réellement joué, vélocité et hauteur d'un pad pressé, selon FULL LEVEL, 16 LEVELS et
    /// 16 HAUTEURS.
    fn pad_target(&self, pad: usize) -> (usize, u8, i8) {
        if let Some(src) = self.sixteen_levels {
            return (src, sixteen_level_velocity(pad), 0);
        }
        let velocity = if self.full_level {
            127
        } else {
            self.default_velocity
        };
        match self.sixteen_pitches {
            Some(src) => (src, velocity, sixteen_pitch(pad, self.pitch_octave)),
            None => (pad, velocity, 0),
        }
    }

    /// Pad dont le son est étalé sur les 16 pads (16 LEVELS ou 16 HAUTEURS).
    fn spread_pad(&self) -> Option<usize> {
        self.sixteen_levels.or(self.sixteen_pitches)
    }

    /// Pad pressé (clavier, souris) : coup simple, ou début du Note Repeat.
    fn pad_down(&mut self, pad: usize) {
        self.pad_lit[pad] = Some(Instant::now());
        let (target, velocity, pitch) = self.pad_target(pad);
        if self.note_repeat {
            self.ctrl.send(Command::NoteRepeat {
                slot: engine::MIDI_SLOTS + pad,
                pad: target,
                velocity,
                pitch,
            });
            self.flash[target] = Some(Instant::now());
        } else {
            self.pad_hit(target, velocity, pitch, false);
        }
    }

    fn pad_up(&mut self, pad: usize) {
        if self.note_repeat {
            self.ctrl.send(Command::NoteRepeat {
                slot: engine::MIDI_SLOTS + pad,
                pad,
                velocity: 0,
                pitch: 0,
            });
        }
    }

    /// Arrête les Note Repeat en cours (avant de changer ce que jouent les pads).
    fn stop_repeats(&mut self) {
        if self.note_repeat {
            self.ctrl.send(Command::StopRepeats);
            self.mouse_repeat = None;
        }
    }

    /// FULL LEVEL : tous les coups à 127. Exclusif avec 16 LEVELS.
    fn set_full_level(&mut self, on: bool) {
        self.stop_repeats();
        self.full_level = on;
        if on {
            self.sixteen_levels = None;
        }
    }

    /// 16 LEVELS sur le pad choisi (ou arrêt). Exclusif avec FULL LEVEL et 16 HAUTEURS.
    fn set_sixteen_levels(&mut self, on: bool) {
        self.stop_repeats();
        self.leave_spread_modes();
        if on {
            self.sixteen_levels = Some(self.selected);
            self.full_level = false;
        }
    }

    /// 16 HAUTEURS sur le pad choisi (ou arrêt). Exclusif avec 16 LEVELS.
    fn set_sixteen_pitches(&mut self, on: bool) {
        self.stop_repeats();
        self.leave_spread_modes();
        if on {
            self.sixteen_pitches = Some(self.selected);
            self.share_pitch_keys();
        }
    }

    /// Change l'octave du pad 1 en mode 16 HAUTEURS.
    fn set_pitch_octave(&mut self, octave: i8) {
        self.stop_repeats();
        self.pitch_octave = octave.clamp(*PITCH_OCTAVES.start(), *PITCH_OCTAVES.end());
        self.share_pitch_keys();
    }

    /// Éteint 16 LEVELS et 16 HAUTEURS : chaque pad retrouve son propre son.
    fn leave_spread_modes(&mut self) {
        self.sixteen_levels = None;
        self.sixteen_pitches = None;
        self.share_pitch_keys();
    }

    /// Les contrôleurs MIDI suivent le mode 16 HAUTEURS.
    fn share_pitch_keys(&self) {
        let mode = self
            .sixteen_pitches
            .map(|pad| (pad, sixteen_pitch(0, self.pitch_octave)));
        self.pitch_keys.set(mode);
    }

    /// Premier pad joué par la séquence courante dont le son (zone DÉBUT–FIN, accord compris)
    /// dure plus que la séquence : (pad, durée en secondes, mesures qu'il faudrait).
    fn long_sound(&self) -> Option<(usize, f64, usize)> {
        let spt = samples_per_tick(self.sample_rate, self.bpm);
        self.pads.iter().enumerate().find_map(|(pad, p)| {
            let s = p.prepared.as_ref()?;
            // C'est la première note du pad qui compte : sa hauteur change la durée du son.
            let pitch = self.seq().notes.iter().find(|n| n.pad == pad)?.pitch;
            let speed = engine::speed_ratio(&p.params) * engine::note_ratio(pitch);
            let samples = s.region_len() as f64 / speed;
            let bars = self.seq().bars_to_fit(pad, samples / spt)?;
            Some((pad, samples / self.sample_rate as f64, bars))
        })
    }

    /// Un son plus long que la séquence est relancé au début à chaque tour de boucle, par-dessus
    /// sa suite : on le signale et on propose d'allonger la séquence à sa durée.
    fn long_sound_hint(&mut self, ui: &mut egui::Ui) {
        let Some((pad, secs, bars)) = self.long_sound() else {
            return;
        };
        let cur = self.seq().bars;
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new(format!(
                    "⚠ « {} » (pad {}) dure {secs:.1} s, plus que la séquence ({cur} mesure{}) : \
                     il repart au début à chaque tour.",
                    self.pads[pad].name,
                    pad + 1,
                    if cur > 1 { "s" } else { "" }
                ))
                .color(Color32::from_rgb(230, 160, 60)),
            );
            let full = bars >= MAX_BARS;
            if ui
                .button(format!("⟷ Séquence à {bars} mesures"))
                .on_hover_text(if full {
                    "La séquence est limitée à 64 mesures : le son sera encore relancé avant sa fin."
                        .to_string()
                } else {
                    "Le son joue en entier puis repart sur le temps. Les autres pistes sont \
                     recopiées sur les nouvelles mesures. Cmd+Z pour annuler."
                        .to_string()
                })
                .clicked()
            {
                self.seq_mut().fit_to_sound(pad, bars);
                self.push_arrangement();
                self.status = format!("Séquence allongée à {bars} mesures pour « {} »", self.pads[pad].name);
            }
        });
    }

    /// Barre de la séquence : choix parmi 99, nom, longueur, quantification, vélocité.
    fn sequence_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!self.undo.is_empty(), egui::Button::new("↶"))
                .on_hover_text("Annuler la dernière opération (Cmd+Z)")
                .clicked()
            {
                self.undo();
            }
            if ui
                .add_enabled(!self.redo.is_empty(), egui::Button::new("↷"))
                .on_hover_text("Rétablir (Cmd+Maj+Z)")
                .clicked()
            {
                self.redo();
            }
            ui.separator();
            ui.label("Séquence");
            let mut cur = self.current;
            egui::ComboBox::from_id_salt("sequence")
                .width(170.0)
                .selected_text(format!("{:02} · {}", cur + 1, self.seq().name))
                .show_ui(ui, |ui| {
                    for (i, s) in self.sequences.iter().enumerate() {
                        ui.selectable_value(&mut cur, i, format!("{:02} · {}", i + 1, s.name));
                    }
                });
            let full = self.sequences.len() >= MAX_SEQUENCES;
            if ui
                .add_enabled(!full, egui::Button::new("＋"))
                .on_hover_text("Nouvelle séquence vide")
                .clicked()
            {
                let mut s = Sequence::empty(self.seq().bars);
                s.name = format!("Séquence {}", self.sequences.len() + 1);
                self.sequences.push(s);
                cur = self.sequences.len() - 1;
            }
            if ui
                .add_enabled(!full, egui::Button::new("⧉"))
                .on_hover_text("Copier cette séquence dans une nouvelle")
                .clicked()
            {
                let mut s = self.seq().clone();
                s.name = format!("{} (copie)", s.name);
                self.sequences.push(s);
                cur = self.sequences.len() - 1;
            }
            if cur != self.current {
                self.current = cur;
                self.push_arrangement();
            }
            let mut name = self.seq().name.clone();
            if ui
                .add(egui::TextEdit::singleline(&mut name).desired_width(110.0))
                .changed()
            {
                self.seq_mut().name = name;
            }
            ui.separator();
            ui.label("Mesures");
            let mut bars = self.seq().bars;
            ui.add(egui::DragValue::new(&mut bars).range(1..=MAX_BARS));
            if bars != self.seq().bars {
                self.seq_mut().set_bars(bars);
                self.push_arrangement();
            }
            ui.separator();
            ui.label("Quantif.");
            egui::ComboBox::from_id_salt("quantize")
                .width(70.0)
                .selected_text(self.quantize.label())
                .show_ui(ui, |ui| {
                    for q in Quantize::ALL {
                        ui.selectable_value(&mut self.quantize, q, q.label());
                    }
                })
                .response
                .on_hover_text("Grille d'enregistrement et d'affichage. « Aucune » : les coups sont gardés au tick près (96 par noire).");
            if ui
                .add_enabled(self.quantize != Quantize::Off, egui::Button::new("Quantifier"))
                .on_hover_text("Caler toutes les notes de la séquence sur cette grille")
                .clicked()
            {
                let q = self.quantize;
                self.seq_mut().quantize(q);
                self.push_arrangement();
            }
            ui.separator();
            self.note_repeat_ui(ui);
            ui.separator();
            if ui
                .checkbox(&mut self.song_mode, "Mode Song")
                .on_hover_text("Enchaîner les séquences dans l'ordre de l'onglet « Song »")
                .changed()
            {
                self.push_arrangement();
            }
            ui.separator();
            if ui.button("🗑 Effacer").on_hover_text("Vider cette séquence").clicked() {
                self.seq_mut().notes.clear();
                self.push_arrangement();
            }
        });
    }

    /// Page « Sample » : « ◀ Séquenceur », le titre, le pad choisi et, à droite, les onglets.
    fn editor_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui
                .add_sized([150.0, 30.0], egui::Button::new("◀ Séquenceur"))
                .on_hover_text("Revenir au séquenceur et aux pads (Échap)")
                .clicked()
            {
                self.sample_open = false;
            }
            ui.add_space(8.0);
            ui.heading("SAMPLE");
            ui.add_space(8.0);
            let pad = self.selected;
            let name = if self.pads[pad].name.is_empty() {
                "(vide)"
            } else {
                &self.pads[pad].name
            };
            if matches!(self.tab, Tab::Sample | Tab::Record) {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!("Pad {} : {}", pad + 1, name)).weak(),
                    )
                    .truncate(),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                #[cfg(feature = "stems")]
                let tabs: &[(Tab, &str)] = &[
                    (Tab::Midi, "🎹 MIDI"),
                    (Tab::Song, "🎼 Song"),
                    (Tab::Stems, "✂ Stems"),
                    (Tab::Record, "🎙 Enregistrer"),
                    (Tab::Sample, "〰 Sample"),
                ];
                #[cfg(not(feature = "stems"))]
                let tabs: &[(Tab, &str)] = &[
                    (Tab::Midi, "🎹 MIDI"),
                    (Tab::Song, "🎼 Song"),
                    (Tab::Record, "🎙 Enregistrer"),
                    (Tab::Sample, "〰 Sample"),
                ];
                for &(t, label) in tabs {
                    ui.selectable_value(&mut self.tab, t, label);
                }
            });
        });
        ui.separator();
        match self.tab {
            Tab::Sample => self.sample_tab(ui),
            Tab::Record => self.record_tab(ui),
            Tab::Song => self.song_tab(ui),
            Tab::Midi => self.midi_tab(ui),
            #[cfg(feature = "stems")]
            Tab::Stems => self.stems_tab(ui),
        }
    }

    fn song_tab(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        ui.horizontal(|ui| {
            if ui
                .checkbox(&mut self.song_mode, "Mode Song actif")
                .changed()
            {
                changed = true;
            }
            let bars: u32 = self
                .song
                .iter()
                .filter_map(|s| {
                    self.sequences
                        .get(s.sequence)
                        .map(|q| q.bars as u32 * s.repeats)
                })
                .sum();
            let secs = bars as f32 * 4.0 * 60.0 / self.bpm;
            ui.label(format!(
                "{bars} mesures · {}:{:02}",
                secs as u32 / 60,
                secs as u32 % 60
            ));
        });
        // Étape en cours de lecture (les répétitions sont dépliées dans `order`).
        let playing_step = (self.song_mode && self.playing).then(|| {
            let section = self.section_pos.load(Ordering::Relaxed);
            let mut acc = 0u32;
            self.song
                .iter()
                .position(|s| {
                    if s.sequence < self.sequences.len() {
                        acc += s.repeats.clamp(1, 99);
                    }
                    section < acc
                })
                .unwrap_or(usize::MAX)
        });
        let mut action: Option<(usize, i32)> = None;
        egui::Grid::new("song").striped(true).show(ui, |ui| {
            for (i, step) in self.song.iter_mut().enumerate() {
                let label = format!("{:>2}.", i + 1);
                if playing_step == Some(i) {
                    ui.colored_label(Color32::from_rgb(255, 150, 40), format!("▶ {label}"));
                } else {
                    ui.label(label);
                }
                let current = self
                    .sequences
                    .get(step.sequence)
                    .map_or("—".to_string(), |s| {
                        format!("{:02} · {}", step.sequence + 1, s.name)
                    });
                let before = step.sequence;
                egui::ComboBox::from_id_salt(("song-seq", i))
                    .width(180.0)
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        for (j, s) in self.sequences.iter().enumerate() {
                            ui.selectable_value(
                                &mut step.sequence,
                                j,
                                format!("{:02} · {}", j + 1, s.name),
                            );
                        }
                    });
                changed |= before != step.sequence;
                changed |= ui
                    .add(
                        egui::DragValue::new(&mut step.repeats)
                            .range(1..=99)
                            .prefix("× "),
                    )
                    .changed();
                if ui.small_button("⬆").clicked() {
                    action = Some((i, -1));
                }
                if ui.small_button("⬇").clicked() {
                    action = Some((i, 1));
                }
                if ui.small_button("✖").clicked() {
                    action = Some((i, 0));
                }
                ui.end_row();
            }
        });
        if let Some((i, dir)) = action {
            match dir {
                0 => {
                    self.song.remove(i);
                }
                -1 if i > 0 => self.song.swap(i, i - 1),
                1 if i + 1 < self.song.len() => self.song.swap(i, i + 1),
                _ => {}
            }
            changed = true;
        }
        if ui.button("＋ Ajouter une étape").clicked() {
            self.song.push(SongStep {
                sequence: self.current,
                repeats: 1,
            });
            changed = true;
        }
        ui.label(
            egui::RichText::new(
                "Chaque étape joue une séquence un certain nombre de fois. Cochez « Mode Song » pour enchaîner ; \
                 l'export audio rend alors le morceau entier.",
            )
            .weak(),
        );
        if changed {
            self.push_arrangement();
        }
    }

    fn midi_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("Entrées");
        if self.midi.names.is_empty() {
            ui.label("Aucun contrôleur MIDI détecté. Branchez-le puis relancez l'application.");
        } else {
            for n in &self.midi.names {
                ui.label(format!("• {n}"));
            }
            ui.label(
                egui::RichText::new("Notes 36 à 51 (C1 à D#2) = pads 1 à 16, avec la vélocité.")
                    .weak(),
            );
        }
        ui.add_space(8.0);
        ui.heading("Sortie");
        ui.horizontal(|ui| {
            let current = self
                .midi_out
                .port_name
                .clone()
                .unwrap_or_else(|| "Aucune".into());
            let mut choice: Option<Option<String>> = None;
            egui::ComboBox::from_id_salt("midi-out")
                .width(260.0)
                .selected_text(current.clone())
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(self.midi_out.port_name.is_none(), "Aucune")
                        .clicked()
                    {
                        choice = Some(None);
                    }
                    for n in &self.midi_out_names {
                        if ui.selectable_label(current == *n, n).clicked() {
                            choice = Some(Some(n.clone()));
                        }
                    }
                });
            if ui
                .button("⟳")
                .on_hover_text("Actualiser la liste")
                .clicked()
            {
                self.midi_out_names = midi::output_names();
            }
            if let Some(c) = choice {
                if let Err(e) = self.midi_out.select(c.as_deref()) {
                    self.status = format!("Erreur : {e:#}");
                }
            }
        });
        ui.label(
            egui::RichText::new(
                "Chaque coup joué (séquence, pads, Note Repeat) part sur le canal 10, notes 36 à 51 : \
                 pratique pour piloter une boîte à rythmes ou un logiciel.",
            )
            .weak(),
        );
    }

    /// Retire le son d'un pad : il redevient « (vide) ». Les notes et le mute restent.
    fn clear_pad(&mut self, pad: usize) {
        let name = std::mem::take(&mut self.pads[pad].name);
        let (muted, solo) = (self.pads[pad].muted, self.pads[pad].solo);
        self.pads[pad] = Pad::default();
        self.pads[pad].muted = muted;
        self.pads[pad].solo = solo;
        self.ctrl.send(Command::SetSample {
            pad,
            sample: Arc::new(Sample::new("", Vec::new())),
        });
        self.apply_params(pad);
        self.status = format!("Pad {} vidé ({name})", pad + 1);
    }

    /// Retire la ligne `pad` du séquenceur : son son, ses réglages et ses coups dans toutes les
    /// séquences disparaissent, les lignes du dessous remontent d'un cran et il y a une ligne de
    /// moins. Cmd+Z la remet.
    fn remove_row(&mut self, pad: usize) {
        let rows = self.visible_rows.min(NUM_PADS);
        if pad >= rows || rows <= 1 {
            return;
        }
        let name = self.pads[pad].name.clone();
        self.renaming = None;
        self.pads.remove(pad);
        self.pads.push(Pad::default());
        for seq in &mut self.sequences {
            seq.remove_pad(pad);
        }
        self.visible_rows = rows - 1;
        if self.selected > pad || self.selected >= self.visible_rows {
            self.selected = self.selected.saturating_sub(1);
        }
        self.flash = [None; NUM_PADS];
        self.leave_spread_modes();
        for p in pad..NUM_PADS {
            self.ctrl.send(Command::StopPad(p));
            let sample = self.pads[p]
                .prepared
                .clone()
                .unwrap_or_else(|| Arc::new(Sample::new("", Vec::new())));
            self.ctrl.send(Command::SetSample { pad: p, sample });
            self.apply_params(p);
        }
        self.push_arrangement();
        self.push_mutes();
        self.status = if name.is_empty() {
            format!("Ligne {} retirée", pad + 1)
        } else {
            format!("Ligne {} retirée ({name})", pad + 1)
        };
    }

    /// Donne un nouveau nom à la piste `pad` (espaces du bord retirés ; un nom vide ne change rien).
    fn rename_track(&mut self, pad: usize, text: &str) {
        let name: String = text.trim().chars().take(MAX_TRACK_NAME).collect();
        if name.is_empty() || name == self.pads[pad].name {
            return;
        }
        self.pads[pad].name = name.clone();
        self.status = format!("Piste {} renommée « {name} »", pad + 1);
    }

    /// Fenêtre « Retirer la ligne ? » : rien n'est supprimé sans un clic sur « Retirer ».
    fn confirm_remove_row_window(&mut self, ctx: &egui::Context) {
        let Some(pad) = self.confirm_remove_row else {
            return;
        };
        if pad >= self.visible_rows.min(NUM_PADS) {
            self.confirm_remove_row = None;
            return;
        }
        let name = if self.pads[pad].name.is_empty() {
            "(vide)".to_string()
        } else {
            self.pads[pad].name.clone()
        };
        let notes: usize = self
            .sequences
            .iter()
            .map(|s| s.notes.iter().filter(|n| n.pad == pad).count())
            .sum();
        let mut answer = None;
        egui::Window::new("Retirer la ligne ?")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(format!("Retirer la ligne {} « {name} » ?", pad + 1));
                ui.label(match notes {
                    0 => "Le son du pad et ses réglages seront supprimés.".to_string(),
                    1 => "Le son du pad, ses réglages et son coup dans la grille seront supprimés."
                        .to_string(),
                    n => format!(
                        "Le son du pad, ses réglages et ses {n} coups (toutes séquences) seront supprimés."
                    ),
                });
                if pad + 1 < self.visible_rows {
                    ui.label("Les lignes du dessous remontent d'un cran.");
                }
                ui.label(egui::RichText::new("Cmd+Z annule.").weak());
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let red = Color32::from_rgb(190, 40, 40);
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("🗑 Retirer").color(Color32::WHITE),
                            )
                            .fill(red),
                        )
                        .clicked()
                    {
                        answer = Some(true);
                    }
                    if ui.button("Annuler").clicked() {
                        answer = Some(false);
                    }
                });
            });
        match answer {
            Some(true) => {
                self.confirm_remove_row = None;
                self.remove_row(pad);
            }
            Some(false) => self.confirm_remove_row = None,
            None => {}
        }
    }

    fn sample_tab(&mut self, ui: &mut egui::Ui) {
        let pad = self.selected;
        ui.horizontal_wrapped(|ui| {
            if ui.button("📂 Charger un son").clicked() {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Audio", formats::READ_EXTENSIONS)
                    .pick_file()
                {
                    self.load_file(pad, &p);
                }
            }
            let has_sound = self.pads[pad].full.is_some();
            if ui
                .add_enabled(has_sound, egui::Button::new("🗑 Retirer le son"))
                .on_hover_text("Vide ce pad (les notes de la grille restent en place)")
                .clicked()
            {
                self.clear_pad(pad);
            }
            if ui.button("▶ Écouter").clicked() {
                self.listen_pad(pad);
            }
            if loop_button(ui, self.pads[pad].looping)
                .on_hover_text(
                    "Rejoue la zone DÉBUT–FIN en boucle jusqu'au coup suivant sur ce pad ou à \
                     l'arrêt. Allumé = boucle active.",
                )
                .clicked()
            {
                self.pads[pad].looping = !self.pads[pad].looping;
                self.apply_region(pad);
            }
            if ui
                .button("■ Stop")
                .on_hover_text("Couper le son de ce pad")
                .clicked()
            {
                self.ctrl.send(Command::StopPad(pad));
            }
            #[cfg(feature = "stems")]
            {
                let busy = self.stems_busy();
                if ui
                    .add_enabled(
                        has_sound && !busy,
                        egui::Button::new(egui::RichText::new("✂ Stems").color(Color32::WHITE))
                            .fill(Color32::from_rgb(208, 106, 30)),
                    )
                    .on_hover_text(
                        "Sépare la zone de ce pad en voix, batterie, basse et autres \
                         (onglet ✂ Stems)",
                    )
                    .on_disabled_hover_text(if busy {
                        "Une séparation est déjà en cours"
                    } else {
                        "Charge d'abord un son sur ce pad"
                    })
                    .clicked()
                {
                    self.stems_from_pad(pad, ui.ctx().clone());
                }
            }
            if ui
                .add_enabled(has_sound, egui::Button::new("⧉ Copier la zone"))
                .on_hover_text(
                    "Copie ce son sur le premier pad vide en effaçant ce qui est avant DÉBUT \
                     et après FIN. Le pad d'origine ne change pas.",
                )
                .clicked()
            {
                self.copy_zone(pad);
            }
            if ui
                .add_enabled(has_sound, egui::Button::new("Rogner"))
                .on_hover_text(
                    "Garde seulement la partie entre DÉBUT et FIN sur ce pad : ce qui est avant \
                     et après est effacé. Cmd+Z pour annuler.",
                )
                .clicked()
            {
                self.trim_zone(pad);
            }
            if ui
                .add_enabled(has_sound, egui::Button::new("◀ Inverser"))
                .on_hover_text(
                    "Retourne le son entre DÉBUT et FIN : il se joue à l'envers (reverse). \
                     Rappuie pour le remettre à l'endroit.",
                )
                .clicked()
            {
                self.reverse_zone(pad);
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
                    "Début {:.4} s · Fin {:.4} s · Durée {:.4} s",
                    p.start as f32 / sr,
                    p.end as f32 / sr,
                    (p.end - p.start) as f32 / sr
                ));
            }
        });
        self.waveform_ui(ui);
        if self.sample_open {
            self.listen_keys(ui, pad);
        }
        ui.horizontal_wrapped(|ui| {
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
            ui.separator();
            if ui
                .button("✂ Aux temps")
                .on_hover_text("Une tranche par temps, sur les repères bleus de la forme d'onde")
                .clicked()
            {
                self.chop_on_grid(1);
            }
            if ui
                .button("✂ Aux mesures")
                .on_hover_text("Une tranche par mesure (4 temps), sur les repères numérotés")
                .clicked()
            {
                self.chop_on_grid(4);
            }
        });
    }

    /// Plein écran : touches STOP et PLAY pour écouter le son du pad (zone DÉBUT–FIN),
    /// centrées sous la forme d'onde. Elles ne touchent pas au séquenceur.
    fn listen_keys(&mut self, ui: &mut egui::Ui, pad: usize) {
        let pal = self.skin.palette();
        let has_sound = self.pads[pad].full.is_some();
        let pos = self.pad_pos[pad].load(Ordering::Relaxed);
        let sounding = pos > 0;
        ui.add_space(6.0);
        // Deux touches + le texte, centrés (largeur fixe : un cadre centré s'étirerait).
        const WIDTH: f32 = 2.0 * skin::KEY_SIZE.x + 2.0 * 14.0 + 150.0 + 24.0;
        ui.horizontal(|ui| {
            ui.add_space(((ui.available_width() - WIDTH) / 2.0).max(0.0));
            egui::Frame::new()
                .fill(pal.well)
                .corner_radius(CornerRadius::same(pal.radius))
                .inner_margin(egui::Margin::symmetric(12, 6))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(has_sound, |ui| {
                            if skin::transport_key(ui, self.skin, TransportKey::Stop, false)
                                .on_hover_text("Couper le son du sample")
                                .clicked()
                            {
                                self.ctrl.send(Command::StopPad(pad));
                            }
                            if skin::transport_key(ui, self.skin, TransportKey::Play, sounding)
                                .on_hover_text("Écouter le sample, de DÉBUT à FIN (en boucle si « Boucle » est allumé)")
                                .clicked()
                            {
                                self.listen_pad(pad);
                            }
                        });
                        ui.vertical(|ui| {
                            ui.set_width(150.0);
                            ui.add_space(18.0);
                            ui.strong("Écouter le sample");
                            let p = &self.pads[pad];
                            let sr = self.sample_rate as f32;
                            let len = p.end.saturating_sub(p.start) as f32 / sr;
                            let text = if !has_sound {
                                "Pad vide".to_string()
                            } else if sounding {
                                let at = ((pos - 1) as f32 / sr - p.start as f32 / sr).clamp(0.0, len);
                                format!("{at:.2} s / {len:.2} s")
                            } else {
                                format!("Zone de {len:.2} s")
                            };
                            ui.label(egui::RichText::new(text).monospace());
                        });
                    });
                });
        });
    }

    /// Recalcule le tempo du son du pad choisi (zone DÉBUT–FIN) s'il a changé. Appelé à chaque
    /// image, même section « Tempo du son » repliée : les repères temps / mesures en dépendent.
    fn refresh_tempo(&mut self, ui: &egui::Ui, full: &Arc<Sample>) {
        let pad = self.selected;
        let (start, end) = (
            self.pads[pad].start,
            self.pads[pad].end.min(full.data.len()),
        );
        let key = (pad, Arc::as_ptr(&full.data) as usize, start, end);
        // Pendant qu'on glisse un marqueur, on attend le relâchement pour recalculer.
        let dragging = ui.input(|i| i.pointer.any_down());
        let stale = self.tempo.as_ref().is_none_or(|(k, _, _)| *k != key);
        if stale && !(dragging && self.tempo.as_ref().is_some_and(|(k, ..)| k.0 == pad)) {
            let est = (start < end)
                .then(|| tempo::estimate_bpm(&full.data[start..end], self.sample_rate))
                .flatten();
            self.tempo = Some((key, est, 1.0));
        }
    }

    /// Section « Tempo du son » de l'inspecteur : BPM détecté de la zone DÉBUT–FIN,
    /// fiabilité, ×2 / ÷2 et bouton pour en faire le tempo du projet.
    fn tempo_ui(&mut self, ui: &mut egui::Ui, full: &Arc<Sample>) {
        let pad = self.selected;
        self.refresh_tempo(ui, full);
        let Some((_, est, factor)) = &mut self.tempo else {
            return;
        };
        let mut stretch_request = None;
        let mut method = self.stretch_method;
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Tempo du son").strong());
            let Some(est) = *est else {
                ui.label(
                    egui::RichText::new("introuvable")
                        .strong()
                        .color(Color32::from_rgb(230, 120, 100)),
                );
                ui.label(
                    egui::RichText::new(
                        "· aucun rythme net entre DÉBUT et FIN (son tenu, coup isolé ou zone trop \
                         courte). Le tempo du projet n'est pas modifié.",
                    )
                    .weak(),
                )
                .on_hover_text(
                    "Il faut au moins quatre coups qui reviennent à intervalles réguliers \
                     pour trouver un tempo.",
                );
                return;
            };
            let bpm = est.bpm * *factor;
            ui.label(
                egui::RichText::new(format!("{bpm:.1} BPM"))
                    .strong()
                    .size(16.0)
                    .color(Color32::from_rgb(140, 220, 120)),
            );
            if let Some(n) = est.loop_beats.filter(|_| *factor == 1.0) {
                let bars = if n % 4 == 0 {
                    format!(" ({} mesure{})", n / 4, if n > 4 { "s" } else { "" })
                } else {
                    String::new()
                };
                ui.label(format!("· boucle de {n} temps{bars}"))
                    .on_hover_text(
                        "La zone dure exactement ce nombre de temps : le tempo en découle.",
                    );
            }
            let reliability = est.reliability();
            let colour = match reliability {
                "élevée" => Color32::from_rgb(140, 220, 120),
                "moyenne" => Color32::from_rgb(230, 190, 90),
                _ => Color32::from_rgb(230, 120, 100),
            };
            ui.label(egui::RichText::new(format!("· fiabilité {reliability}")).color(colour))
                .on_hover_text(format!(
                    "Régularité des coups : {:.0} %. Sur une boucle de batterie, le tempo est \
                     presque toujours juste ; il arrive qu'il sorte au double ou à la moitié : \
                     utilisez ×2 ou ÷2.",
                    est.confidence * 100.0
                ));
            if ui
                .add_enabled(bpm * 2.0 <= 300.0, egui::Button::new("×2"))
                .on_hover_text("Doubler (si le tempo trouvé est la moitié du vrai)")
                .clicked()
            {
                *factor *= 2.0;
            }
            if ui
                .add_enabled(bpm / 2.0 >= 30.0, egui::Button::new("÷2"))
                .on_hover_text("Diviser par deux (si le tempo trouvé est le double du vrai)")
                .clicked()
            {
                *factor /= 2.0;
            }
            let target = ((bpm * 100.0).round() / 100.0).clamp(30.0, 300.0);
            let applied = (self.bpm - target).abs() < 0.005;
            let label = if applied {
                "✓ Déjà le tempo du projet".to_string()
            } else {
                format!("⇥ Appliquer au projet ({:.1} → {target:.2})", self.bpm)
            };
            if ui
                .add_enabled(!applied, egui::Button::new(label))
                .on_hover_text("Règle le tempo du projet sur celui du son (Cmd+Z pour annuler)")
                .clicked()
            {
                self.bpm = target;
                self.ctrl.send(Command::SetTempo(self.bpm));
                self.status = format!("Tempo du projet : {:.2} BPM (tempo du son)", self.bpm);
            }
            // L'inverse : le son prend le tempo du projet, sans changer de hauteur.
            if !applied {
                let ratio = stretch::ratio_for(bpm, self.bpm);
                let ok = stretch::ratio_ok(ratio);
                let hover = if ok {
                    format!(
                        "Étire le son pour qu'il passe de {bpm:.1} à {:.1} BPM sans changer sa \
                         hauteur (durée ×{ratio:.3}, qualité attendue : {}). Le tempo du projet \
                         ne bouge pas. Cmd+Z pour annuler.",
                        self.bpm,
                        stretch::quality(ratio, self.stretch_method)
                    )
                } else {
                    "Impossible : il faudrait plus que doubler ou diviser par deux la durée \
                     du son. Essayez ×2 ou ÷2."
                        .to_string()
                };
                if ui
                    .add_enabled(
                        ok,
                        egui::Button::new(format!(
                            "⇤ Caler le son sur le projet ({bpm:.1} → {:.1})",
                            self.bpm
                        )),
                    )
                    .on_hover_text(&hover)
                    .on_disabled_hover_text(&hover)
                    .clicked()
                {
                    stretch_request = Some((bpm, *factor));
                }
                stretch_method_combo(ui, &mut method);
            }
        });
        let sound_bpm = est.map(|e| e.bpm * *factor);
        if method != self.stretch_method {
            self.stretch_method = method;
            self.save_prefs();
        }
        if let Some((from, factor)) = stretch_request {
            self.stretch_to_project(pad, from, factor);
            return;
        }
        self.auto_loop_ui(ui, full, sound_bpm);
        self.lock_and_slice_ui(ui, full, sound_bpm);
    }

    /// Ligne « Caler et découper » : en un clic, le son prend le tempo du séquenceur, une boucle
    /// de `bars` mesures part du « 1 », elle est découpée sur chaque temps (un pad par temps) et
    /// la séquence rejoue les tranches dans l'ordre, chacune sur son temps.
    fn lock_and_slice_ui(&mut self, ui: &mut egui::Ui, full: &Arc<Sample>, sound_bpm: Option<f32>) {
        let pad = self.selected;
        let mut request = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Caler et découper").strong());
            let from_bpm = sound_bpm.unwrap_or(self.bpm);
            let ratio = stretch::ratio_for(from_bpm, self.bpm);
            let anchor = self.beat_grid_of(pad).map_or(self.pads[pad].start, |g| g.0);
            // Place après le « 1 », une fois le son calé (en mesures au tempo du projet).
            let after = full.data.len().saturating_sub(anchor) as f64 * ratio;
            let bar = tempo::bar_seconds(self.bpm) * self.sample_rate as f64;
            let available = after / bar;
            for bars in [1usize, 2, 4] {
                let slices = 4 * bars;
                let why_not = if !stretch::ratio_ok(ratio) {
                    Some(format!(
                        "il faudrait étirer le son plus que ×2 ({from_bpm:.1} → {:.1} BPM) : \
                         essaie ×2 ou ÷2",
                        self.bpm
                    ))
                } else if pad + slices > NUM_PADS {
                    Some(format!(
                        "il faut {slices} pads libres à partir du pad {} : choisis un pad plus haut",
                        pad + 1
                    ))
                } else if available + LOCK_SLICE_TOLERANCE < bars as f64 {
                    Some(format!(
                        "son trop court : {available:.2} mesure(s) après le « 1 » au tempo du projet"
                    ))
                } else {
                    None
                };
                let hover = match &why_not {
                    None => format!(
                        "{}Boucle de {bars} mesure{} à partir du « 1 », découpée en {slices} \
                         temps sur les pads {} à {}, et la séquence les rejoue dans l'ordre sur \
                         chaque temps. Si tu changes le tempo, la boucle suit. Cmd+Z pour annuler.",
                        if (ratio - 1.0).abs() > 1e-4 {
                            format!(
                                "Le son passe de {from_bpm:.1} à {:.1} BPM (sans changer sa \
                                 hauteur). ",
                                self.bpm
                            )
                        } else {
                            String::new()
                        },
                        if bars > 1 { "s" } else { "" },
                        pad + 1,
                        pad + slices
                    ),
                    Some(w) => format!("Impossible : {w}."),
                };
                let text = format!("✂ {bars} mesure{}", if bars > 1 { "s" } else { "" });
                if ui
                    .add_enabled(why_not.is_none(), egui::Button::new(text))
                    .on_hover_text(&hover)
                    .on_disabled_hover_text(&hover)
                    .clicked()
                {
                    request = Some(bars);
                }
            }
            let note = match sound_bpm {
                Some(b) if (b - self.bpm).abs() >= 0.05 => {
                    format!("· {b:.1} → {:.1} BPM, un pad par temps", self.bpm)
                }
                Some(_) => format!("· déjà à {:.1} BPM, un pad par temps", self.bpm),
                None => format!(
                    "· tempo du son introuvable : coupé à {:.1} BPM sans étirer",
                    self.bpm
                ),
            };
            ui.label(egui::RichText::new(note).weak());
        });
        if let Some(bars) = request {
            let sound = sound_bpm.map(|b| {
                let factor = self.tempo.as_ref().map_or(1.0, |t| t.2);
                (b, factor)
            });
            match self.lock_and_slice(pad, bars, sound) {
                Ok(msg) | Err(msg) => self.status = msg,
            }
        }
    }

    /// Cale le son du pad sur le tempo du projet (si `sound` donne son tempo et son ×2 / ÷2),
    /// règle une boucle de `bars` mesures à partir du « 1 » de la grille, la découpe sur chaque
    /// temps (pads `pad`, `pad + 1`…) et écrit dans la séquence courante une note par temps :
    /// tranche 1 sur le temps 1, tranche 2 sur le temps 2… répété sur toute la séquence.
    fn lock_and_slice(
        &mut self,
        pad: usize,
        bars: usize,
        sound: Option<(f32, f32)>,
    ) -> Result<String, String> {
        let slices = 4 * bars;
        if pad + slices > NUM_PADS {
            return Err(format!(
                "Il faut {slices} pads à partir du pad {} : choisis un pad plus haut",
                pad + 1
            ));
        }
        if self.pads[pad].full.is_none() {
            return Err("Pas de son sur ce pad".into());
        }
        // Le « 1 » est cherché sur le son d'origine : l'étirement adoucit un peu les attaques et
        // ferait partir le premier coup quelques millisecondes trop tôt. Posé comme repère, il
        // suit l'étirement.
        let Some((anchor, _, _)) = self.beat_grid_of(pad) else {
            return Err("Pas de son sur ce pad".into());
        };
        self.pads[pad].beat_anchor = Some(anchor);
        let mut stretched = None;
        if let Some((from, factor)) = sound {
            if (from - self.bpm).abs() >= 0.005 {
                let ratio = stretch::ratio_for(from, self.bpm);
                if !stretch::ratio_ok(ratio) {
                    return Err("Écart de tempo trop grand (plus que ×2) : essaie ×2 ou ÷2".into());
                }
                self.stretch_to_project(pad, from, factor);
                stretched = Some(from);
            }
        }
        let anchor = self.pads[pad].beat_anchor.unwrap_or(anchor);
        let len = self.pads[pad].full.as_ref().map_or(0, |f| f.data.len());
        let beat = 60.0 * self.sample_rate as f64 / self.bpm as f64;
        let want = (beat * slices as f64).round() as usize;
        // L'étirement arrondit la durée : quelques millisecondes manquantes ne s'entendent pas.
        let tolerance = (LOCK_SLICE_TOLERANCE * 4.0 * beat) as usize;
        let end = anchor + want;
        if end > len + tolerance {
            return Err(format!(
                "Son trop court : {:.2} mesure(s) après le « 1 » au tempo du projet",
                len.saturating_sub(anchor) as f64 / (4.0 * beat)
            ));
        }
        {
            let p = &mut self.pads[pad];
            p.start = anchor;
            p.end = end.min(len);
        }
        let cuts: Vec<usize> = (0..slices)
            .map(|i| (i as f64 * beat).round() as usize)
            .collect();
        self.chop(cuts);
        // La séquence : au moins `bars` mesures, puis une note par temps, en boucle.
        let velocity = self.default_velocity;
        let seq = self.seq_mut();
        if seq.bars < bars {
            seq.set_bars(bars);
        }
        let total = seq.length_ticks();
        for target in pad..pad + slices {
            seq.remove_in(target, 0, total);
        }
        let loop_ticks = bars as u32 * TICKS_PER_BAR;
        let mut offset = 0;
        while offset < total {
            for i in 0..slices {
                seq.add(Note {
                    tick: offset + i as u32 * PPQN,
                    pad: pad + i,
                    velocity,
                    pitch: 0,
                });
            }
            offset += loop_ticks;
        }
        let seq_bars = seq.bars;
        self.push_arrangement();
        self.selected = pad;
        // La vue suit le son étiré (sinon elle se remettrait sur le son entier).
        let (a, b) = (self.pads[pad].start, self.pads[pad + slices - 1].end);
        self.wave_view.for_sound(pad, len);
        self.wave_view.show(a, b);
        let calage = match stretched {
            Some(from) => format!("calée de {from:.1} à {:.1} BPM, ", self.bpm),
            None => format!("au tempo du projet ({:.1} BPM), ", self.bpm),
        };
        Ok(format!(
            "Boucle de {bars} mesure{} {calage}découpée en {slices} temps sur les pads {} à {} \
             et jouée par la séquence ({seq_bars} mesure{}). Cmd+Z pour annuler.",
            if bars > 1 { "s" } else { "" },
            pad + 1,
            pad + slices,
            if seq_bars > 1 { "s" } else { "" }
        ))
    }

    /// Étire le son du pad (et des tranches qui partagent sa source) pour que sa zone passe de
    /// `from_bpm` au tempo du projet, sans changer la hauteur. Les zones suivent l'étirement.
    fn stretch_to_project(&mut self, pad: usize, from_bpm: f32, factor: f32) {
        let Some(src) = self.pads[pad].source.clone() else {
            return;
        };
        let ratio = stretch::ratio_for(from_bpm, self.bpm);
        if !stretch::ratio_ok(ratio) {
            return;
        }
        let t0 = Instant::now();
        let data = stretch::stretch_with(&src.0, src.1, ratio, self.stretch_method);
        let new_src = Arc::new((data, src.1));
        let full = Arc::new(Sample::prepare(
            &self.pads[pad].name,
            &new_src.0,
            new_src.1,
            self.sample_rate,
            self.colour_params().as_ref(),
        ));
        let peaks = compute_peaks(&full.data);
        let len = full.data.len();
        let mut count = 0;
        for j in 0..NUM_PADS {
            let shares = self.pads[j]
                .source
                .as_ref()
                .is_some_and(|s| Arc::ptr_eq(s, &src));
            if !shares {
                continue;
            }
            let p = &mut self.pads[j];
            p.source = Some(new_src.clone());
            p.full = Some(full.clone());
            p.peaks = peaks.clone();
            // Le son n'est plus celui du fichier : le projet en gardera une copie WAV.
            p.path = None;
            p.end = stretch::map_position(p.end, ratio).min(len);
            p.start = stretch::map_position(p.start, ratio).min(p.end.saturating_sub(1));
            p.beat_anchor = p
                .beat_anchor
                .map(|a| stretch::map_position(a, ratio).min(len));
            self.apply_region(j);
            count += 1;
        }
        // Le tempo de la zone est maintenant celui du projet : on garde le ×2 / ÷2 choisi.
        let (start, end) = (self.pads[pad].start, self.pads[pad].end);
        let key = (pad, Arc::as_ptr(&full.data) as usize, start, end);
        let est = (start < end)
            .then(|| tempo::estimate_bpm(&full.data[start..end], self.sample_rate))
            .flatten();
        self.tempo = Some((key, est, factor));
        self.wave_view.show(start, end);
        let others = if count > 1 {
            format!(" (et ses {} autres tranches)", count - 1)
        } else {
            String::new()
        };
        self.status = format!(
            "Son du pad {}{others} calé de {from_bpm:.1} à {:.1} BPM sans changer sa hauteur \
             (durée ×{ratio:.3}, {:.1} s de calcul). Cmd+Z pour annuler.",
            pad + 1,
            self.bpm,
            t0.elapsed().as_secs_f32()
        );
    }

    /// Ligne « Boucle auto » : règle DÉBUT–FIN sur 1 ou 2 mesures à 4 temps (240 / BPM secondes
    /// par mesure) au tempo du son, ou à celui du projet si le son n'en a pas, et allume Boucle.
    fn auto_loop_ui(&mut self, ui: &mut egui::Ui, full: &Arc<Sample>, sound_bpm: Option<f32>) {
        let pad = self.selected;
        let (bpm, source) = match sound_bpm {
            Some(b) => (b, "tempo du son"),
            None => (self.bpm, "tempo du projet : le son n'en a pas"),
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Boucle auto").strong());
            let (start, end) = (
                self.pads[pad].start,
                self.pads[pad].end.min(full.data.len()),
            );
            // Le premier coup est cherché dans la zone, une seule fois par réglage de la zone.
            let from = match self.loop_anchor {
                LoopAnchor::ZoneStart => Some(start),
                LoopAnchor::FirstHit => {
                    let key = (pad, Arc::as_ptr(&full.data) as usize, start, end);
                    if self.first_hit.is_none_or(|(k, _)| k != key) {
                        let hit = (start < end)
                            .then(|| tempo::first_hit(&full.data[start..end], self.sample_rate))
                            .flatten()
                            .map(|h| start + h);
                        self.first_hit = Some((key, hit));
                    }
                    self.first_hit.and_then(|(_, h)| h)
                }
            };
            for bars in [1u32, 2] {
                let result = match from {
                    Some(from) => tempo::auto_loop(
                        &full.data,
                        self.sample_rate,
                        from,
                        bpm,
                        bars,
                        LoopAnchor::ZoneStart,
                    ),
                    None => Err(tempo::AutoLoopError::NoHit),
                };
                let secs = tempo::bar_seconds(bpm) * bars as f64;
                let text = format!("⟲ {bars} mesure{}", if bars > 1 { "s" } else { "" });
                let hover = match &result {
                    Ok(_) => format!(
                        "Zone de {secs:.3} s ({} temps à {bpm:.1} BPM, {source}) à partir du \
                         {}, puis Boucle allumée. Cmd+Z pour annuler.",
                        4 * bars,
                        self.loop_anchor.label()
                    ),
                    Err(e) => format!("Impossible : {e}."),
                };
                let resp = ui
                    .add_enabled(result.is_ok(), egui::Button::new(text))
                    .on_hover_text(&hover)
                    .on_disabled_hover_text(&hover);
                if resp.clicked() {
                    if let Ok((a, b)) = result {
                        let p = &mut self.pads[pad];
                        p.start = a;
                        p.end = b;
                        p.looping = true;
                        self.apply_region(pad);
                        self.wave_view.show(a, b);
                        self.status = format!(
                            "Boucle de {bars} mesure{} ({secs:.3} s à {bpm:.1} BPM) sur le pad {}",
                            if bars > 1 { "s" } else { "" },
                            pad + 1
                        );
                    }
                }
            }
            ui.label("calée sur");
            egui::ComboBox::from_id_salt("loop_anchor")
                .selected_text(self.loop_anchor.label())
                .show_ui(ui, |ui| {
                    for a in [LoopAnchor::ZoneStart, LoopAnchor::FirstHit] {
                        ui.selectable_value(&mut self.loop_anchor, a, a.label());
                    }
                });
            ui.label(egui::RichText::new(format!("· {bpm:.1} BPM ({source})")).weak());
        });
    }

    /// Ligne « Repères » au-dessus de la forme d'onde : afficher la grille des temps, son tempo,
    /// d'où part le « 1 » et le bouton pour le recaler sur le premier coup.
    fn beat_grid_row(&mut self, ui: &mut egui::Ui, pad: usize) {
        ui.horizontal(|ui| {
            if ui
                .checkbox(&mut self.beat_grid, "Repères temps et mesures")
                .on_hover_text(
                    "Traits fins sur chaque temps, traits épais numérotés sur chaque mesure \
                     (4 temps)",
                )
                .changed()
            {
                self.save_prefs();
            }
            if !self.beat_grid {
                return;
            }
            let Some((_, bpm, from_sound)) = self.beat_grid_of(pad) else {
                return;
            };
            let source = if from_sound {
                "tempo du son"
            } else {
                "tempo du projet : le son n'en a pas"
            };
            ui.label(egui::RichText::new(format!("· {bpm:.1} BPM ({source})")).weak());
            let moved = self.pads[pad].beat_anchor.is_some();
            ui.label(
                egui::RichText::new(if moved {
                    "· « 1 » placé à la main"
                } else {
                    "· « 1 » sur le premier coup"
                })
                .weak(),
            );
            if moved
                && ui
                    .button("⟲ Recaler")
                    .on_hover_text("Remet le « 1 » sur le premier coup après DÉBUT")
                    .clicked()
            {
                self.pads[pad].beat_anchor = None;
            }
        });
    }

    /// Réglette de vitesse façon platine Technics SL-1200 MK2 : ±8 %, « − » en haut et « + » en
    /// bas, cran au centre avec le voyant vert du zéro. Le son tourne plus vite ou plus lentement
    /// (hauteur et durée changent ensemble), y compris pendant qu'il joue.
    fn pitch_fader(&mut self, ui: &mut egui::Ui, pad: usize, area: egui::Rect) {
        use crate::engine::{pitch_ratio, speed_ratio, PITCH_RANGE_PCT};
        let range = PITCH_RANGE_PCT;
        let painter = ui.painter_at(area.expand(2.0));
        painter.rect_filled(area, CornerRadius::same(4), Color32::from_gray(28));
        let label_font = egui::FontId::proportional(10.0);
        painter.text(
            egui::pos2(area.center().x, area.top() + 4.0),
            egui::Align2::CENTER_TOP,
            "PITCH ADJ.",
            label_font.clone(),
            Color32::from_gray(170),
        );
        // Piste : de −8 (haut) à +8 (bas), comme sur la platine.
        let track = egui::Rect::from_min_max(
            egui::pos2(area.left(), area.top() + 24.0),
            egui::pos2(area.right(), area.bottom() - 46.0),
        );
        let slot_x = area.left() + area.width() * 0.62;
        let y_of = |pct: f32| track.top() + (pct + range) / (2.0 * range) * track.height();
        let pct_of = |y: f32| ((y - track.top()) / track.height() * 2.0 - 1.0) * range;
        let resp = ui
            .interact(
                area,
                ui.make_persistent_id(("vitesse", pad)),
                Sense::click_and_drag(),
            )
            .on_hover_text(
                "Vitesse du son, comme la réglette d'une platine : vers le bas il tourne plus \
                 vite (plus aigu, plus court), vers le haut plus lentement. Cran au zéro \
                 (voyant vert). Maj : réglage fin · molette : ±0,1 % · double-clic : 0 %.",
            );
        let mut pct = self.pads[pad].params.pitch_pct;
        let before = pct;
        if resp.double_clicked() {
            pct = 0.0;
        } else if resp.dragged() || resp.clicked() {
            let fine = ui.input(|i| i.modifiers.shift);
            if fine && resp.dragged() {
                pct += resp.drag_delta().y / track.height() * 2.0 * range * 0.1;
            } else if let Some(p) = resp.interact_pointer_pos() {
                pct = pct_of(p.y);
                // Le cran du milieu : on « tombe » sur zéro en passant à côté.
                if pct.abs() < 0.3 {
                    pct = 0.0;
                }
            }
        }
        if resp.hovered() {
            // Un cran de molette = 0,1 % (vers le bas = plus vite, comme la réglette).
            let notches: f32 = ui.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::MouseWheel { delta, .. } if delta.y != 0.0 => {
                            Some(-delta.y.signum())
                        }
                        _ => None,
                    })
                    .sum()
            });
            pct += 0.1 * notches;
        }
        pct = ((pct * 10.0).round() / 10.0).clamp(-range, range);
        if pct != before {
            self.pads[pad].params.pitch_pct = pct;
            self.apply_params(pad);
        }

        // Graduations : un trait par %, chiffre tous les 2 %, signe aux extrémités.
        let tick = Color32::from_gray(150);
        let per_pct = track.height() / (2.0 * range);
        let every = if per_pct >= 7.0 { 2 } else { 4 };
        for i in -(range as i32)..=(range as i32) {
            let y = y_of(i as f32);
            let long = i % every == 0;
            if !long && per_pct < 4.0 {
                continue;
            }
            let x0 = slot_x - if long { 16.0 } else { 11.0 };
            painter.hline(x0..=slot_x - 6.0, y, Stroke::new(1.0, tick));
            if long && i != 0 {
                painter.text(
                    egui::pos2(x0 - 3.0, y),
                    egui::Align2::RIGHT_CENTER,
                    format!("{}", i.abs()),
                    label_font.clone(),
                    tick,
                );
            }
        }
        painter.text(
            egui::pos2(slot_x + 9.0, track.top()),
            egui::Align2::LEFT_CENTER,
            "−",
            egui::FontId::proportional(13.0),
            tick,
        );
        painter.text(
            egui::pos2(slot_x + 9.0, track.bottom()),
            egui::Align2::LEFT_CENTER,
            "+",
            egui::FontId::proportional(13.0),
            tick,
        );
        // Voyant du zéro (vert allumé quand la vitesse est d'origine).
        let led = Color32::from_rgb(90, 230, 110);
        let zero_y = y_of(0.0);
        let led_c = egui::pos2(slot_x - 24.0, zero_y);
        if pct == 0.0 {
            painter.circle_filled(led_c, 6.0, led.gamma_multiply(0.25));
            painter.circle_filled(led_c, 3.5, led);
        } else {
            painter.circle_filled(led_c, 3.5, Color32::from_rgb(30, 60, 35));
        }
        // Fente.
        painter.rect_filled(
            egui::Rect::from_center_size(
                egui::pos2(slot_x, track.center().y),
                Vec2::new(5.0, track.height() + 6.0),
            ),
            CornerRadius::same(2),
            Color32::from_gray(8),
        );
        // Curseur métallique avec son trait de repère.
        let knob =
            egui::Rect::from_center_size(egui::pos2(slot_x, y_of(pct)), Vec2::new(34.0, 16.0));
        painter.rect_filled(
            knob.translate(Vec2::new(1.0, 2.0)),
            CornerRadius::same(2),
            Color32::from_black_alpha(120),
        );
        let metal = if resp.dragged() || resp.hovered() {
            215
        } else {
            195
        };
        painter.rect_filled(knob, CornerRadius::same(2), Color32::from_gray(metal));
        painter.rect_filled(
            egui::Rect::from_min_max(knob.min, egui::pos2(knob.max.x, knob.center().y)),
            CornerRadius::same(2),
            Color32::from_gray(metal + 20),
        );
        painter.rect_stroke(
            knob,
            CornerRadius::same(2),
            Stroke::new(1.0, Color32::from_gray(80)),
            egui::StrokeKind::Inside,
        );
        painter.hline(
            knob.x_range().shrink(3.0),
            knob.center().y,
            Stroke::new(2.0, Color32::from_gray(30)),
        );

        // Lecture : pourcentage, et tempo du son à cette vitesse quand on le connaît.
        let text = if pct == 0.0 {
            "0.0 %".to_string()
        } else {
            format!("{pct:+.1} %")
        };
        painter.text(
            egui::pos2(area.center().x, area.bottom() - 30.0),
            egui::Align2::CENTER_CENTER,
            text,
            egui::FontId::monospace(14.0),
            if pct == 0.0 {
                led
            } else {
                Color32::from_rgb(255, 170, 60)
            },
        );
        let bpm = self
            .tempo
            .as_ref()
            .and_then(|(k, est, factor)| (k.0 == pad).then(|| est.map(|e| e.bpm * factor))?);
        let sub = match bpm {
            Some(bpm) => format!(
                "{:.1} BPM",
                bpm as f64 * speed_ratio(&self.pads[pad].params)
            ),
            None => format!("×{:.3}", pitch_ratio(pct)),
        };
        painter.text(
            egui::pos2(area.center().x, area.bottom() - 12.0),
            egui::Align2::CENTER_CENTER,
            sub,
            label_font,
            Color32::from_gray(170),
        );
    }

    fn waveform_ui(&mut self, ui: &mut egui::Ui) {
        let pad = self.selected;
        let full = self.pads[pad].full.clone();
        if let Some(full) = &full {
            self.refresh_tempo(ui, full);
            let len = full.data.len().max(1);
            self.wave_view.for_sound(pad, len);
            let (start, end) = (self.pads[pad].start, self.pads[pad].end);
            let v = &mut self.wave_view;
            ui.horizontal(|ui| {
                ui.label("Zoom");
                if ui.button("➖").on_hover_text("Dézoomer").clicked() {
                    v.zoom_by(0.5, 0.5);
                }
                if ui.button("➕").on_hover_text("Zoomer").clicked() {
                    v.zoom_by(2.0, 0.5);
                }
                if ui
                    .button("Zone")
                    .on_hover_text("Zoome sur la zone entre DÉBUT et FIN")
                    .clicked()
                {
                    v.show(start, end);
                }
                if ui.button("Début").on_hover_text("Zoome sur le marqueur DÉBUT").clicked() {
                    v.span = v.span.min(self.sample_rate as f64 * 0.05);
                    v.clamp();
                    v.start = start as f64 - v.span / 2.0;
                    v.clamp();
                }
                if ui.button("Fin").on_hover_text("Zoome sur le marqueur FIN").clicked() {
                    v.span = v.span.min(self.sample_rate as f64 * 0.05);
                    v.clamp();
                    v.start = end as f64 - v.span / 2.0;
                    v.clamp();
                }
                if ui.button("Tout").on_hover_text("Affiche le son entier").clicked() {
                    v.span = len as f64;
                    v.clamp();
                }
                ui.label(
                    egui::RichText::new(format!(
                        "×{:.0} · {:.3} s visibles",
                        v.zoom(),
                        v.span / self.sample_rate as f64
                    ))
                    .weak(),
                );
                // Coupée si la place manque (police à chasse fixe du skin Papier, petite fenêtre).
                let hint = "Pincer le trackpad ou Cmd + molette : zoom · glisser à deux doigts ← → : défiler";
                ui.add(egui::Label::new(egui::RichText::new(hint).weak().small()).truncate())
                    .on_hover_text(hint);
            });
            self.beat_grid_row(ui, pad);
        }
        let (max, below) = if self.sample_open {
            // Place pour les touches PLAY / STOP d'écoute sous la forme d'onde.
            (2000.0, 52.0 + LISTEN_KEYS_HEIGHT)
        } else {
            // Piste Studio : la forme d'onde prend toute la hauteur du panneau du bas.
            (2000.0, 52.0)
        };
        // Avec un son, assez de hauteur pour que la réglette de vitesse reste maniable
        // (le panneau défile au besoin).
        let min = if full.is_some() { 150.0 } else { 80.0 };
        let height = (ui.available_height() - below).clamp(min, max);
        // La réglette de vitesse se tient à droite de la forme d'onde, sur toute sa hauteur.
        let fader_w = if full.is_some() {
            PITCH_FADER_WIDTH
        } else {
            0.0
        };
        let (row, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
        let rect = egui::Rect::from_min_max(row.min, egui::pos2(row.max.x - fader_w, row.max.y));
        let resp = ui.interact(
            rect,
            ui.make_persistent_id("forme_onde"),
            Sense::click_and_drag(),
        );
        if full.is_some() {
            let fader = egui::Rect::from_min_max(egui::pos2(rect.max.x + 8.0, row.min.y), row.max);
            self.pitch_fader(ui, pad, fader);
        }
        let painter = ui.painter_at(rect);
        // Papier : fond de l'écran du skin, encadré d'un trait ; sinon écran sombre.
        let (wave_bg, wave_r) = if self.skin.is_paper() {
            (self.skin.palette().well, 0)
        } else {
            (Color32::from_gray(22), 4)
        };
        painter.rect_filled(rect, CornerRadius::same(wave_r), wave_bg);
        if self.skin.is_paper() {
            let ink = self.skin.palette().ink;
            painter.rect_stroke(rect, 0.0, Stroke::new(1.5, ink), egui::StrokeKind::Inside);
        }
        let Some(full) = full else {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Pad vide : chargez ou enregistrez un son",
                egui::FontId::proportional(14.0),
                Color32::GRAY,
            );
            return;
        };
        let data = &full.data;
        let len = data.len().max(1);
        // Pincer / Cmd + molette : zoom autour du pointeur ; défilement horizontal : déplace la vue.
        if resp.hovered() {
            let (zoom, scroll, pointer) = ui.input(|i| {
                (
                    i.zoom_delta(),
                    i.smooth_scroll_delta.x,
                    i.pointer.hover_pos(),
                )
            });
            let at = pointer
                .map(|p| ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64)
                .unwrap_or(0.5);
            if (zoom - 1.0).abs() > 1e-4 {
                self.wave_view.zoom_by(zoom as f64, at);
            }
            if scroll != 0.0 {
                let v = &mut self.wave_view;
                v.start -= scroll as f64 / rect.width() as f64 * v.span;
                v.clamp();
            }
        }
        let view = self.wave_view;
        let w = rect.width().max(1.0) as f64;
        let x_of = |i: f64| rect.left() + ((i - view.start) / view.span * w) as f32;
        let i_of = |x: f32| {
            let f = ((x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64;
            ((view.start + f * view.span).round() as usize).min(len)
        };
        let (start, end) = (self.pads[pad].start, self.pads[pad].end);
        // Forme d'onde
        let peaks = &self.pads[pad].peaks;
        let per = len.div_ceil(PEAK_COLUMNS).max(1) as f64;
        let mid = rect.center().y;
        let amp = rect.height() * 0.46;
        // Le gain d'entrée du pad grossit la forme d'onde (écrêtée au cadre).
        let boost = self.pads[pad].params.input_gain();
        let y_of = |v: f32| mid - (v * boost).clamp(-1.0, 1.0) * amp;
        let cols = rect.width().max(1.0) as usize;
        let per_col = view.span / cols as f64;
        let in_zone = if self.skin.is_paper() {
            self.skin.palette().ink
        } else {
            Color32::from_rgb(255, 150, 40)
        };
        let colour = |i: usize| {
            if i >= start && i < end {
                in_zone
            } else {
                Color32::from_gray(90)
            }
        };
        if per_col >= 1.0 {
            for c in 0..cols {
                let a = (view.start + c as f64 * per_col) as usize;
                let b = ((view.start + (c + 1) as f64 * per_col) as usize)
                    .max(a + 1)
                    .min(len);
                if a >= b {
                    continue;
                }
                let fold = |(l, h): (f32, f32), (pl, ph): (f32, f32)| (l.min(pl), h.max(ph));
                // Vue large : résumé pré-calculé ; vue rapprochée : vrais échantillons.
                let (lo, hi) = if per_col >= 2.0 * per && !peaks.is_empty() {
                    let pa = ((a as f64 / per) as usize).min(peaks.len() - 1);
                    let pb = ((b as f64 / per) as usize).clamp(pa + 1, peaks.len());
                    peaks[pa..pb].iter().copied().fold((0.0, 0.0), fold)
                } else {
                    data[a..b].iter().map(|&x| (x, x)).fold((0.0, 0.0), fold)
                };
                let x = rect.left() + c as f32 + 0.5;
                painter.line_segment(
                    [egui::pos2(x, y_of(hi)), egui::pos2(x, y_of(lo))],
                    Stroke::new(1.0, colour(a)),
                );
            }
        } else {
            // Très près : on relie les échantillons un à un (avec un point si la place le permet).
            let a = view.start.floor() as usize;
            let b = ((view.start + view.span).ceil() as usize + 1).min(len);
            let pts: Vec<(usize, egui::Pos2)> = (a..b)
                .map(|i| (i, egui::pos2(x_of(i as f64), y_of(data[i]))))
                .collect();
            for pair in pts.windows(2) {
                painter.line_segment([pair[0].1, pair[1].1], Stroke::new(1.5, colour(pair[0].0)));
            }
            if per_col < 0.25 {
                for (i, p) in &pts {
                    painter.circle_filled(*p, 2.5, colour(*i));
                }
            }
        }
        painter.hline(
            rect.x_range(),
            mid,
            Stroke::new(1.0, Color32::from_gray(45)),
        );
        // Repères de temps (traits fins) et de mesure (traits épais numérotés).
        let grid = if self.beat_grid {
            self.beat_grid_of(pad)
        } else {
            None
        };
        let mut anchor_x = None;
        if let Some((anchor, bpm, _)) = grid {
            let a = view.start.max(0.0) as usize;
            let b = ((view.start + view.span).ceil() as usize + 1).min(len + 1);
            let beat_px = (60.0 * self.sample_rate as f64 / bpm as f64 / view.span * w) as f32;
            let blue = Color32::from_rgb(110, 170, 255);
            for m in tempo::beat_marks(anchor, bpm, self.sample_rate, a, b) {
                let x = x_of(m.pos as f64);
                if m.is_bar() {
                    let alpha = if m.beat < 0 { 90 } else { 200 };
                    painter.vline(
                        x,
                        rect.y_range(),
                        Stroke::new(1.5, Color32::from_rgba_unmultiplied(110, 170, 255, alpha)),
                    );
                    if m.beat >= 0 && beat_px * 4.0 >= 18.0 {
                        let label = egui::pos2(x + 3.0, rect.bottom() - 3.0);
                        painter.text(
                            label,
                            egui::Align2::LEFT_BOTTOM,
                            m.bar().to_string(),
                            egui::FontId::monospace(11.0),
                            blue,
                        );
                    }
                } else if beat_px >= 5.0 {
                    painter.vline(
                        x,
                        rect.y_range(),
                        Stroke::new(1.0, Color32::from_rgba_unmultiplied(110, 170, 255, 90)),
                    );
                }
            }
            let x = x_of(anchor as f64);
            if rect.x_range().contains(x) {
                anchor_x = Some(x);
            }
        }
        // Zones hors lecture assombries, marqueurs
        let (xs, xe) = (x_of(start as f64), x_of(end as f64));
        let clip = |x: f32| x.clamp(rect.left(), rect.right());
        painter.rect_filled(
            egui::Rect::from_x_y_ranges(rect.left()..=clip(xs), rect.y_range()),
            0.0,
            Color32::from_black_alpha(110),
        );
        painter.rect_filled(
            egui::Rect::from_x_y_ranges(clip(xe)..=rect.right(), rect.y_range()),
            0.0,
            Color32::from_black_alpha(110),
        );
        let green = Color32::from_rgb(80, 220, 120);
        let red = Color32::from_rgb(240, 80, 70);
        if rect.x_range().contains(xs) {
            painter.vline(xs, rect.y_range(), Stroke::new(2.0, green));
            painter.text(
                egui::pos2(xs + 4.0, rect.top() + 4.0),
                egui::Align2::LEFT_TOP,
                "DÉBUT",
                egui::FontId::proportional(11.0),
                green,
            );
        }
        if rect.x_range().contains(xe) {
            painter.vline(xe, rect.y_range(), Stroke::new(2.0, red));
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
        }
        // Poignée du repère « 1 » : un triangle jaune en bas, à glisser.
        let yellow = Color32::from_rgb(250, 210, 60);
        if let Some(x) = anchor_x {
            let y = rect.bottom();
            painter.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(x - 7.0, y),
                    egui::pos2(x + 7.0, y),
                    egui::pos2(x, y - 12.0),
                ],
                yellow,
                Stroke::NONE,
            ));
            painter.vline(
                x,
                rect.y_range(),
                Stroke::new(1.0, yellow.gamma_multiply(0.6)),
            );
        }
        // Tête de lecture : un trait blanc suit le son pendant qu'il joue.
        let play = self.pad_pos[pad].load(Ordering::Relaxed);
        if play > 0 {
            let x = x_of((play - 1) as f64);
            if rect.x_range().contains(x) {
                painter.vline(x, rect.y_range(), Stroke::new(2.0, Color32::WHITE));
            }
            ui.ctx().request_repaint();
        } else if self.flash[pad].is_some_and(|t| t.elapsed().as_millis() < 300) {
            // Le son vient d'être déclenché : on redessine jusqu'à ce que la tête apparaisse.
            ui.ctx().request_repaint();
        }
        // Glisser la poignée jaune (en bas) : déplace le repère « 1 » de la grille.
        if resp.drag_started() || resp.clicked() {
            let origin = ui.input(|i| i.pointer.press_origin());
            self.dragging_anchor = matches!((origin, anchor_x), (Some(o), Some(x))
                if (o.x - x).abs() <= 8.0 && o.y >= rect.bottom() - 22.0);
        }
        if self.dragging_anchor {
            if let Some(pos) = resp.interact_pointer_pos() {
                self.pads[pad].beat_anchor = Some(i_of(pos.x).min(len.saturating_sub(1)));
            }
            if !resp.dragged() {
                self.dragging_anchor = false;
            }
        } else if let Some(pos) = resp.interact_pointer_pos() {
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
        resp.on_hover_text(if anchor_x.is_some() {
            "Glissez pour déplacer le marqueur DÉBUT (vert) ou FIN (rouge) le plus proche. \
             La poignée jaune en bas déplace le repère « 1 » de la grille des temps."
        } else {
            "Glissez pour déplacer le marqueur DÉBUT (vert) ou FIN (rouge) le plus proche"
        });
        // Barre de défilement quand on a zoomé : la partie claire est la partie visible.
        if view.span < len as f64 {
            let (bar, bresp) =
                ui.allocate_exact_size(Vec2::new(rect.width(), 10.0), Sense::click_and_drag());
            let p = ui.painter_at(bar);
            p.rect_filled(bar, CornerRadius::same(3), Color32::from_gray(40));
            let fx = |i: f64| bar.left() + (i / len as f64) as f32 * bar.width();
            let thumb = egui::Rect::from_x_y_ranges(
                fx(view.start)..=fx(view.start + view.span).max(fx(view.start) + 6.0),
                bar.y_range(),
            );
            p.rect_filled(thumb, CornerRadius::same(3), Color32::from_gray(150));
            for (i, c) in [(start, green), (end, red)] {
                p.vline(fx(i as f64), bar.y_range(), Stroke::new(1.0, c));
            }
            if let Some(pos) = bresp.interact_pointer_pos() {
                if bresp.dragged() || bresp.clicked() {
                    let f = ((pos.x - bar.left()) / bar.width()) as f64;
                    let v = &mut self.wave_view;
                    v.start = f * len as f64 - v.span / 2.0;
                    v.clamp();
                }
            }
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
            "Pour enregistrer le son du Mac (navigateur, lecteur de musique…) : choisissez l'entrée « 🔊 Son du Mac » \
             (macOS 14.6 ou plus ; macOS demande l'autorisation la première fois). Sur un macOS plus ancien : \
             BlackHole 2ch et un « périphérique à sorties multiples » (Configuration audio et MIDI).",
        ).weak());
    }

    /// Colonne des pads (bouton jouer + nom), alignée sur les lignes de la grille.
    fn pad_column(&mut self, ui: &mut egui::Ui, row_h: f32, header_h: f32) {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(header_h);
            for pad in 0..self.visible_rows.min(NUM_PADS) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    let muted = self.pads[pad].muted;
                    let m = ui
                        .add_sized(
                            [24.0, row_h - 2.0],
                            egui::Button::new(egui::RichText::new("M").strong().color(if muted {
                                Color32::WHITE
                            } else {
                                Color32::GRAY
                            }))
                            .fill(if muted {
                                Color32::from_rgb(190, 40, 40)
                            } else {
                                ui.visuals().widgets.inactive.weak_bg_fill
                            }),
                        )
                        .on_hover_text(if muted {
                            "Piste coupée : cliquer pour la rétablir"
                        } else {
                            "Mute : couper le son de cette piste dans le séquenceur"
                        });
                    if m.clicked() {
                        self.pads[pad].muted = !muted;
                        self.push_mutes();
                    }
                    let solo = self.pads[pad].solo;
                    let so = ui
                        .add_sized(
                            [24.0, row_h - 2.0],
                            egui::Button::new(egui::RichText::new("S").strong().color(if solo {
                                Color32::BLACK
                            } else {
                                Color32::GRAY
                            }))
                            .fill(if solo {
                                Color32::from_rgb(245, 200, 40)
                            } else {
                                ui.visuals().widgets.inactive.weak_bg_fill
                            }),
                        )
                        .on_hover_text(if solo {
                            "Solo : cliquer pour l'enlever"
                        } else {
                            "Solo : n'entendre que cette piste (plusieurs pistes possibles)"
                        });
                    if so.clicked() {
                        self.pads[pad].solo = !solo;
                        self.push_mutes();
                    }
                    let mut gain = self.pads[pad].params.volume;
                    let dimmed = self.silenced(pad);
                    let (vr, changed) = skin::track_volume_knob(
                        ui,
                        self.skin,
                        Vec2::new(24.0, row_h - 2.0),
                        &mut gain,
                        dimmed,
                        &mut self.vol_wheel_acc,
                    );
                    vr.on_hover_text(format!(
                        "Volume : {}\nGlisser ou molette · double-clic = 0 dB",
                        skin::track_vol_label(gain)
                    ));
                    if changed {
                        self.pads[pad].params.volume = gain.clamp(0.0, 2.0);
                        self.apply_params(pad);
                    }
                    let lit = self.flash[pad].is_some_and(|t| t.elapsed().as_millis() < 120);
                    let fill = if lit {
                        Color32::from_rgb(255, 150, 40)
                    } else {
                        ui.visuals().widgets.inactive.weak_bg_fill
                    };
                    let resp = ui
                        .add_sized(
                            [30.0, row_h - 2.0],
                            egui::Button::new(format!("{}", pad + 1)).fill(fill),
                        )
                        .on_hover_text(format!(
                            "Jouer (touche {})",
                            PAD_LABELS_AZERTY.get(pad).unwrap_or(&"")
                        ));
                    if self.note_repeat {
                        if resp.is_pointer_button_down_on() && self.mouse_repeat != Some(pad) {
                            if let Some(old) = self.mouse_repeat.take() {
                                self.pad_up(old);
                            }
                            self.mouse_repeat = Some(pad);
                            self.pad_down(pad);
                        }
                    } else if resp.clicked() {
                        self.pad_down(pad);
                    }
                    let name = if self.pads[pad].name.is_empty() {
                        "(vide)".to_string()
                    } else {
                        self.pads[pad].name.clone()
                    };
                    let resp = if let Some((_, text)) =
                        self.renaming.as_mut().filter(|(p, _)| *p == pad)
                    {
                        // Renommage : Entrée (ou un clic ailleurs) valide, Échap annule.
                        let edit = ui.add_sized(
                            [123.0, row_h - 2.0],
                            egui::TextEdit::singleline(text)
                                .char_limit(MAX_TRACK_NAME)
                                .hint_text("Nom de la piste"),
                        );
                        if !edit.has_focus() && !edit.lost_focus() {
                            edit.request_focus();
                        }
                        if edit.lost_focus() {
                            let cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
                            if let Some((p, text)) = self.renaming.take() {
                                if !cancel {
                                    self.rename_track(p, &text);
                                }
                            }
                        }
                        edit
                    } else {
                        let resp = ui
                            .add_sized(
                                [123.0, row_h - 2.0],
                                egui::Button::new(name)
                                    .truncate()
                                    .selected(self.selected == pad),
                            )
                            .on_hover_text(
                                "Sélectionner ce pad pour l'éditer (forme d'onde, filtre, effets)\n\
                                 Clic droit : renommer la piste",
                            );
                        if resp.secondary_clicked() {
                            self.renaming = Some((pad, self.pads[pad].name.clone()));
                        }
                        resp
                    };
                    if let Some(c) = self.pads[pad].tag {
                        let at = egui::pos2(resp.rect.left() + 10.0, resp.rect.center().y);
                        ui.painter().circle_filled(at, 4.0, c);
                    }
                    if resp.clicked() {
                        self.selected = pad;
                    }
                    // Son glissé depuis la bibliothèque : il ira sur ce pad.
                    if resp.dnd_hover_payload::<library::LibDrag>().is_some() {
                        ui.painter().rect_stroke(
                            resp.rect,
                            CornerRadius::same(4),
                            Stroke::new(2.0, Color32::from_rgb(0xf0, 0x8a, 0x24)),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if let Some(d) = resp.dnd_release_payload::<library::LibDrag>() {
                        self.library.drop = Some((pad, d.0.clone()));
                    }
                    let can_remove = self.visible_rows.min(NUM_PADS) > 1;
                    let x = ui
                        .add_enabled(
                            can_remove,
                            egui::Button::new(egui::RichText::new("✕").color(Color32::GRAY))
                                .frame(false)
                                .min_size(Vec2::new(16.0, row_h - 2.0)),
                        )
                        .on_hover_text("Retirer cette ligne (une confirmation est demandée)")
                        .on_disabled_hover_text("Il faut garder au moins une ligne");
                    if x.clicked() {
                        self.confirm_remove_row = Some(pad);
                    }
                });
                ui.add_space(2.0);
            }
        });
    }

    /// Grille de la séquence courante. La résolution suit la quantification ; les notes hors
    /// grille sont marquées d'un trait à leur position exacte.
    fn grid_ui(&mut self, ui: &mut egui::Ui) {
        let pal = self.skin.palette();
        let paper = self.skin.is_paper();
        let cell_r = if paper { 0 } else { 2 };
        const ROW_H: f32 = 26.0;
        const HEADER_H: f32 = 18.0;
        let rows = self.visible_rows.min(NUM_PADS);
        let col_ticks = match self.quantize {
            Quantize::Off => TICKS_PER_STEP,
            q => q.ticks(),
        };
        let len = self.seq().length_ticks();
        let cols = (len / col_ticks) as usize;
        let cols_per_beat = (PPQN / col_ticks) as usize;
        let cols_per_bar = cols_per_beat * 4;

        ui.horizontal_top(|ui| {
            self.pad_column(ui, ROW_H, HEADER_H);
            let avail = ui.available_width() - 4.0;
            let cell = (avail / cols as f32).clamp(14.0, 34.0);
            let width = cell * cols as f32;
            let height = HEADER_H + rows as f32 * ROW_H;
            ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
            let mut area = egui::ScrollArea::horizontal();
            if let Some(off) = self.grid_scroll.take() {
                area = area.horizontal_scroll_offset(off);
            }
            area
                .id_salt(("grid", self.current))
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
                    let painter = ui.painter_at(rect);
                    let clip = ui.clip_rect();
                    let first = (((clip.left() - rect.left()) / cell).floor().max(0.0)) as usize;
                    let last = (((clip.right() - rect.left()) / cell).ceil() as usize).min(cols);
                    let x_of_tick = |t: u32| rect.left() + t as f32 / col_ticks as f32 * cell;
                    // En-tête : mesures et temps
                    for c in first..last {
                        let x = rect.left() + c as f32 * cell;
                        if c % cols_per_bar == 0 {
                            painter.text(
                                egui::pos2(x + 2.0, rect.top() + HEADER_H / 2.0),
                                egui::Align2::LEFT_CENTER,
                                format!("{}", c / cols_per_bar + 1),
                                egui::FontId::proportional(12.0),
                                pal.text,
                            );
                        } else if c % cols_per_beat == 0 && cell * cols_per_beat as f32 >= 24.0 {
                            painter.text(
                                egui::pos2(x + 2.0, rect.top() + HEADER_H / 2.0),
                                egui::Align2::LEFT_CENTER,
                                format!(".{}", (c % cols_per_bar) / cols_per_beat + 1),
                                egui::FontId::proportional(10.0),
                                pal.text_dim,
                            );
                        }
                    }
                    // Cases
                    let top = rect.top() + HEADER_H;
                    for r in 0..rows {
                        let y = top + r as f32 * ROW_H;
                        for c in first..last {
                            let x = rect.left() + c as f32 * cell;
                            let shade = if (c / cols_per_beat).is_multiple_of(2) {
                                pal.cell
                            } else {
                                pal.cell_alt
                            };
                            painter.rect_filled(
                                egui::Rect::from_min_size(
                                    egui::pos2(x + 1.0, y + 1.0),
                                    Vec2::new(cell - 2.0, ROW_H - 4.0),
                                ),
                                CornerRadius::same(cell_r),
                                shade,
                            );
                        }
                    }
                    // Notes
                    let (t_from, t_to) = (first as u32 * col_ticks, last as u32 * col_ticks);
                    for n in self
                        .seq()
                        .notes
                        .iter()
                        .filter(|n| n.pad < rows && n.tick >= t_from && n.tick < t_to)
                    {
                        let c = n.tick / col_ticks;
                        let x = rect.left() + c as f32 * cell;
                        let y = top + n.pad as f32 * ROW_H;
                        let v = n.velocity as f32 / 127.0;
                        let fill = if self.silenced(n.pad) {
                            Color32::from_gray(95)
                        } else if paper {
                            // Papier : notes à l'encre (plus pâles si douces), accents en orange.
                            if n.velocity >= 127 {
                                pal.accent
                            } else {
                                let t = 0.45 + 0.55 * v;
                                let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
                                Color32::from_rgb(
                                    mix(pal.cell.r(), pal.ink.r()),
                                    mix(pal.cell.g(), pal.ink.g()),
                                    mix(pal.cell.b(), pal.ink.b()),
                                )
                            }
                        } else if n.velocity >= 127 {
                            Color32::from_rgb(255, 170, 60)
                        } else {
                            Color32::from_rgb(
                                (120.0 + 110.0 * v) as u8,
                                (50.0 + 60.0 * v) as u8,
                                20,
                            )
                        };
                        let cell_rect = egui::Rect::from_min_size(
                            egui::pos2(x + 1.0, y + 1.0),
                            Vec2::new(cell - 2.0, ROW_H - 4.0),
                        );
                        painter.rect_filled(cell_rect, CornerRadius::same(cell_r), fill);
                        // Barre de vélocité
                        let bar_h = (ROW_H - 6.0) * v;
                        let bar_c = if paper {
                            pal.bg.gamma_multiply(0.6)
                        } else {
                            Color32::from_rgba_unmultiplied(255, 255, 255, 170)
                        };
                        painter.rect_filled(
                            egui::Rect::from_min_max(
                                egui::pos2(cell_rect.left() + 1.0, cell_rect.bottom() - 1.0 - bar_h),
                                egui::pos2(cell_rect.left() + 3.0, cell_rect.bottom() - 1.0),
                            ),
                            0.0,
                            bar_c,
                        );
                        if n.tick % col_ticks != 0 {
                            let xt = x_of_tick(n.tick);
                            painter.vline(
                                xt,
                                cell_rect.y_range(),
                                Stroke::new(1.5, Color32::from_rgb(120, 220, 255)),
                            );
                        }
                    }
                    // Hauteur des notes jouées en 16 HAUTEURS (« ×3 » : un accord de trois notes).
                    let mut labels: std::collections::BTreeMap<(usize, u32), (i8, usize)> =
                        Default::default();
                    for n in self.seq().notes.iter().filter(|n| n.pad < rows) {
                        let c = n.tick / col_ticks;
                        if (first as u32..last as u32).contains(&c) {
                            let e = labels.entry((n.pad, c)).or_insert((n.pitch, 0));
                            e.1 += 1;
                        }
                    }
                    for ((pad, c), (pitch, count)) in labels {
                        if (pitch == 0 && count == 1) || cell < 20.0 {
                            continue;
                        }
                        let text = if count > 1 { format!("×{count}") } else { pitch_label(pitch) };
                        let at = egui::pos2(
                            rect.left() + (c as f32 + 0.5) * cell + 1.0,
                            top + (pad as f32 + 0.5) * ROW_H - 1.0,
                        );
                        let ink = if paper { pal.bg } else { Color32::WHITE };
                        painter.text(
                            at,
                            egui::Align2::CENTER_CENTER,
                            text,
                            egui::FontId::proportional(10.0),
                            ink,
                        );
                    }
                    // Barres de mesure
                    for c in (first..=last).filter(|c| c % cols_per_bar == 0) {
                        let x = rect.left() + c as f32 * cell;
                        let bar_line = if paper { pal.text_dim } else { Color32::from_gray(140) };
                        painter.vline(x, rect.y_range(), Stroke::new(1.5, bar_line));
                    }
                    // Tête de lecture
                    let pos = self.position.load(Ordering::Relaxed);
                    if pos != u32::MAX && self.playing_sequence() == Some(self.current) {
                        let x = x_of_tick(pos.min(len));
                        let head = if paper { pal.accent } else { Color32::WHITE };
                        painter.vline(x, rect.y_range(), Stroke::new(2.0, head));
                        // Suivre la tête de lecture quand elle sort de la vue.
                        if !clip.x_range().contains(x) {
                            self.grid_scroll = Some((x - rect.left() - 3.0 * cell).max(0.0));
                        }
                    }
                    // Clics et molette
                    let cell_at = |p: egui::Pos2| {
                        let c = ((p.x - rect.left()) / cell).floor();
                        let r = ((p.y - top) / ROW_H).floor();
                        (c >= 0.0 && r >= 0.0 && (c as usize) < cols && (r as usize) < rows)
                            .then(|| (r as usize, c as u32 * col_ticks))
                    };
                    // Son glissé depuis la bibliothèque : la ligne survolée s'éclaire, le son
                    // va sur son pad au lâcher.
                    if resp.dnd_hover_payload::<library::LibDrag>().is_some() {
                        if let Some((pad, _)) = resp.hover_pos().and_then(cell_at) {
                            let y = top + pad as f32 * ROW_H;
                            painter.rect_stroke(
                                egui::Rect::from_min_max(
                                    egui::pos2(rect.left(), y),
                                    egui::pos2(rect.right(), y + ROW_H),
                                ),
                                CornerRadius::same(3),
                                Stroke::new(2.0, Color32::from_rgb(0xf0, 0x8a, 0x24)),
                                egui::StrokeKind::Inside,
                            );
                        }
                    }
                    if let Some(d) = resp.dnd_release_payload::<library::LibDrag>() {
                        if let Some((pad, _)) = ui.input(|i| i.pointer.hover_pos()).and_then(cell_at) {
                            self.library.drop = Some((pad, d.0.clone()));
                        }
                        return;
                    }
                    let mut changed = false;
                    if let Some((pad, t0)) = resp.interact_pointer_pos().and_then(cell_at) {
                        let t1 = t0 + col_ticks;
                        let v = self.seq().velocity_in(pad, t0, t1);
                        let accent = resp.secondary_clicked()
                            || (resp.clicked() && ui.input(|i| i.modifiers.shift));
                        let dv = self.default_velocity;
                        let cur = self.current;
                        let seq = self.seq_mut();
                        let mut placed = false;
                        if accent {
                            // L'accent garde la hauteur des notes déjà posées.
                            let mut pitches: Vec<i8> =
                                seq.notes_in(pad, t0, t1).map(|n| n.pitch).collect();
                            if pitches.is_empty() {
                                pitches.push(0);
                            }
                            seq.remove_in(pad, t0, t1);
                            if v != 127 {
                                for pitch in pitches {
                                    seq.add(Note { tick: t0, pad, velocity: 127, pitch });
                                }
                                placed = true;
                            }
                            changed = true;
                        } else if resp.clicked() {
                            if v > 0 {
                                seq.remove_in(pad, t0, t1);
                            } else {
                                seq.add(Note { tick: t0, pad, velocity: dv, pitch: 0 });
                                placed = true;
                            }
                            changed = true;
                        }
                        if placed {
                            // La molette de vélocité suit la note qu'on vient de poser.
                            self.vel_target = Some((cur, pad, t0, t1));
                        }
                    }
                    if let Some((pad, t0)) = resp.hover_pos().and_then(cell_at) {
                        let t1 = t0 + col_ticks;
                        let v = self.seq().velocity_in(pad, t0, t1);
                        if v > 0 {
                            let dy = ui.input(|i| i.smooth_scroll_delta.y);
                            if dy != 0.0 {
                                ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
                                self.wheel_acc += dy;
                                let steps = (self.wheel_acc / 12.0).trunc();
                                if steps != 0.0 {
                                    self.wheel_acc -= steps * 12.0;
                                    self.seq_mut().nudge_velocity(pad, t0, t1, steps as i32 * 4);
                                    self.vel_target = Some((self.current, pad, t0, t1));
                                    changed = true;
                                }
                            }
                            let v = self.seq().velocity_in(pad, t0, t1);
                            let pitches: Vec<String> = self
                                .seq()
                                .notes_in(pad, t0, t1)
                                .map(|n| pitch_label(n.pitch))
                                .collect();
                            let pitch = if pitches.iter().all(|p| p == "0") {
                                String::new()
                            } else {
                                format!("Hauteur {} demi-tons · ", pitches.join(", "))
                            };
                            resp.clone().on_hover_text(format!(
                                "{pitch}Vélocité {v} · molette pour la changer · clic : effacer · clic droit : accent"
                            ));
                        }
                    }
                    if changed {
                        self.push_arrangement();
                    }
                });
        });
        if self.visible_rows < NUM_PADS && ui.button("＋ Ajouter une ligne").clicked() {
            self.visible_rows += 1;
        }
    }
}

impl App {
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            pads: self.pads.clone(),
            sequences: self.sequences.clone(),
            current: self.current,
            song: self.song.clone(),
            song_mode: self.song_mode,
            bpm: self.bpm,
            swing: self.swing,
            machine: self.machine,
            skin: self.skin,
            fx: self.fx,
            quantize: self.quantize,
            default_velocity: self.default_velocity,
            repeat_rate: self.repeat_rate,
            visible_rows: self.visible_rows,
        }
    }

    /// L'état actuel diffère-t-il de `s` ?
    fn differs_from(&self, s: &Snapshot) -> bool {
        self.current != s.current
            || self.song_mode != s.song_mode
            || self.bpm != s.bpm
            || self.swing != s.swing
            || self.machine != s.machine
            || self.skin != s.skin
            || self.fx != s.fx
            || self.quantize != s.quantize
            || self.default_velocity != s.default_velocity
            || self.repeat_rate != s.repeat_rate
            || self.visible_rows != s.visible_rows
            || self.song != s.song
            || self.sequences != s.sequences
            || self.pads.len() != s.pads.len()
            || self.pads.iter().zip(&s.pads).any(|(a, b)| !same_pad(a, b))
    }

    /// À la fin de chaque image : si quelque chose a changé (et qu'aucun geste n'est en cours),
    /// l'état précédent part dans la pile Annuler.
    fn track_changes(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        let changed = match &self.last_state {
            Some(last) => self.differs_from(last),
            None => true,
        };
        if !changed {
            return;
        }
        let now = self.snapshot();
        if let Some(prev) = self.last_state.replace(now) {
            self.undo.push(prev);
            if self.undo.len() > UNDO_DEPTH {
                self.undo.remove(0);
            }
            self.redo.clear();
            self.changes += 1;
        }
    }

    /// Écrit la session dans le fichier de secours si elle a changé depuis la dernière fois.
    fn autosave(&mut self, force: bool) {
        if self.changes == self.autosaved_changes
            || (!force && self.last_autosave.elapsed() < AUTOSAVE_EVERY)
        {
            return;
        }
        let Some(path) = autosave_path() else {
            return;
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        self.last_autosave = Instant::now();
        if self.write_project(&path).is_ok() {
            self.autosaved_changes = self.changes;
        }
    }

    /// Fenêtre « Reprendre la session précédente ? » au démarrage.
    fn recovery_window(&mut self, ctx: &egui::Context) {
        let Some(path) = self.recovery.clone() else {
            return;
        };
        egui::Window::new("Session précédente")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label("Une sauvegarde automatique de ta dernière session existe.");
                ui.label("Veux-tu reprendre là où tu en étais ?");
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("↺ Reprendre").clicked() {
                        self.recovery = None;
                        self.open_project(&path);
                        // Le fichier de secours n'est pas « le » projet : Cmd+S demandera où enregistrer.
                        self.project_path = None;
                        self.status = "Session précédente reprise".into();
                    }
                    if ui.button("Nouvelle session").clicked() {
                        self.recovery = None;
                    }
                });
            });
    }

    fn undo(&mut self) {
        let Some(prev) = self.undo.pop() else {
            self.status = "Rien à annuler".into();
            return;
        };
        self.redo.push(self.snapshot());
        self.restore(prev);
        self.status = "Annulé".into();
    }

    fn redo(&mut self) {
        let Some(next) = self.redo.pop() else {
            self.status = "Rien à rétablir".into();
            return;
        };
        self.undo.push(self.snapshot());
        self.restore(next);
        self.status = "Rétabli".into();
    }

    /// Remet l'app dans l'état `s` et renvoie tout au moteur.
    fn restore(&mut self, s: Snapshot) {
        let skin_changed = self.skin != s.skin;
        self.pads = s.pads.clone();
        self.sequences = s.sequences.clone();
        self.current = s.current.min(self.sequences.len().saturating_sub(1));
        self.song = s.song.clone();
        self.song_mode = s.song_mode;
        self.bpm = s.bpm;
        self.swing = s.swing;
        self.machine = s.machine;
        self.skin = s.skin;
        self.fx = s.fx;
        self.quantize = s.quantize;
        self.default_velocity = s.default_velocity;
        self.repeat_rate = s.repeat_rate;
        self.visible_rows = s.visible_rows;
        for pad in 0..self.pads.len() {
            let sample = self.pads[pad]
                .prepared
                .clone()
                .unwrap_or_else(|| Arc::new(Sample::new("", Vec::new())));
            self.ctrl.send(Command::SetSample { pad, sample });
            self.apply_params(pad);
        }
        self.push_all();
        self.push_mutes();
        if skin_changed {
            self.skin.apply(&self.ui_ctx);
        }
        self.save_prefs();
        self.last_state = Some(s);
        self.changes += 1;
    }

    /// Piste réellement coupée : mute, ou une autre piste est en solo.
    fn silenced(&self, pad: usize) -> bool {
        let any_solo = self.pads.iter().any(|p| p.solo);
        self.pads[pad].muted || (any_solo && !self.pads[pad].solo)
    }

    /// Envoie au moteur l'état mute/solo de toutes les pistes.
    fn push_mutes(&mut self) {
        for pad in 0..NUM_PADS {
            let muted = self.silenced(pad);
            self.ctrl.send(Command::SetMute { pad, muted });
        }
    }

    /// Garde skin et machine pour le prochain lancement.
    fn save_prefs(&self) {
        let mut s = skin::Settings {
            skin: self.skin,
            colour_on: self.machine != Machine::Neutre,
            machine: self.machine,
            beat_grid: self.beat_grid,
            stretch_method: self.stretch_method,
            ..Default::default()
        };
        self.library_settings(&mut s);
        s.save();
    }

    /// Molette de vélocité : règle la dernière note posée ou réglée dans la grille, sinon la
    /// vélocité des nouvelles notes.
    fn velocity_knob_ui(&mut self, ui: &mut egui::Ui) {
        let pal = self.skin.palette();
        // La note visée existe-t-elle encore ?
        if let Some((s, pad, t0, t1)) = self.vel_target {
            let alive = s == self.current
                && self
                    .sequences
                    .get(s)
                    .is_some_and(|q| q.velocity_in(pad, t0, t1) > 0);
            if !alive {
                self.vel_target = None;
            }
        }
        let skin = self.skin;
        egui::Frame::new()
            .fill(pal.well)
            .corner_radius(CornerRadius::same(pal.radius))
            .inner_margin(egui::Margin::symmetric(6, 6))
            .show(ui, |ui| {
                ui.set_max_height(87.0);
                match self.vel_target {
                Some((_, pad, t0, t1)) => {
                    let mut v = self.seq().velocity_in(pad, t0, t1);
                    let bar = t0 / (PPQN * 4) + 1;
                    let beat = (t0 % (PPQN * 4)) / PPQN + 1;
                    let caption = format!("Pad {} · {bar}.{beat}", pad + 1);
                    let (resp, changed) =
                        skin::velocity_knob(ui, skin, &mut v, &caption, &mut self.knob_wheel_acc);
                    resp.on_hover_text(
                        "Vélocité de la note choisie : glisser, molette ou trackpad. Poser une note ou tourner la molette sur une note la choisit.",
                    );
                    if changed {
                        let old = self.seq().velocity_in(pad, t0, t1) as i32;
                        self.seq_mut().nudge_velocity(pad, t0, t1, v as i32 - old);
                        self.push_arrangement();
                    }
                }
                None => {
                    let mut v = self.default_velocity;
                    let (resp, changed) = skin::velocity_knob(
                        ui,
                        skin,
                        &mut v,
                        "Nouvelles notes",
                        &mut self.knob_wheel_acc,
                    );
                    resp.on_hover_text(
                        "Vélocité des nouvelles notes : glisser, molette ou trackpad. Pose une note pour la régler ensuite.",
                    );
                    if changed {
                        self.default_velocity = v;
                    }
                }
            }});
    }

    /// Numéro de version (en bas à droite) et bouton de recherche de mise à jour.
    fn version_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let state = self.updater.state();
        match &state {
            UpdateState::Checking => {
                ui.spinner();
            }
            UpdateState::UpToDate => {
                ui.weak("à jour");
            }
            UpdateState::Available(r) => {
                if ui
                    .button(format!("⬆ Version {} disponible", r.version))
                    .clicked()
                {
                    self.update_dismissed = false;
                }
            }
            _ => {
                if ui
                    .small_button("⟳")
                    .on_hover_text("Rechercher une mise à jour")
                    .clicked()
                {
                    self.update_dismissed = false;
                    self.updater.check(&ctx);
                }
            }
        }
        ui.strong(format!("Version {}", update::VERSION));
    }

    /// Fenêtre « Aide » : la recherche et les chapitres à gauche, le texte à droite.
    fn help_window(&mut self, ctx: &egui::Context) {
        if !self.help_open {
            return;
        }
        let mut open = true;
        let chapter = &mut self.help_chapter;
        let query = &mut self.help_query;
        let show_results = &mut self.help_show_results;
        egui::Window::new("❓ Aide")
            .open(&mut open)
            .collapsible(false)
            .default_size([960.0, 660.0])
            .min_size([600.0, 360.0])
            .show(ctx, |ui| {
                let terms = help::query_terms(query);
                let hits = help::search(query);
                let searching = !terms.is_empty();
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(250.0, ui.available_height()),
                        egui::Layout::top_down_justified(egui::Align::Min),
                        |ui| {
                            ui.horizontal(|ui| {
                                let w = ui.available_width()
                                    - if query.is_empty() { 0.0 } else { 28.0 };
                                let field = ui.add(
                                    egui::TextEdit::singleline(query)
                                        .id_salt("help-search")
                                        .hint_text("🔍 Rechercher dans l'aide")
                                        .desired_width(w),
                                );
                                if field.changed() {
                                    *show_results = true;
                                }
                                if ui.input_mut(|i| {
                                    i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)
                                }) {
                                    field.request_focus();
                                }
                                if !query.is_empty()
                                    && ui
                                        .small_button("✕")
                                        .on_hover_text("Effacer la recherche")
                                        .clicked()
                                {
                                    query.clear();
                                    *show_results = false;
                                }
                            });
                            ui.add_space(4.0);
                            if searching {
                                ui.weak(match hits.len() {
                                    0 => "Aucun chapitre trouvé".to_string(),
                                    1 => "1 chapitre trouvé".to_string(),
                                    n => format!("{n} chapitres trouvés"),
                                });
                            }
                            egui::ScrollArea::vertical()
                                .id_salt("help-toc")
                                .show(ui, |ui| {
                                    if searching {
                                        for h in &hits {
                                            let c = &help::CHAPTERS[h.chapter];
                                            let label = format!(
                                                "{}   ({})",
                                                c.title,
                                                h.passages.len().max(1)
                                            );
                                            if ui
                                                .selectable_label(
                                                    !*show_results && *chapter == h.chapter,
                                                    label,
                                                )
                                                .clicked()
                                            {
                                                *chapter = h.chapter;
                                                *show_results = false;
                                            }
                                        }
                                    } else {
                                        for (i, c) in help::CHAPTERS.iter().enumerate() {
                                            if ui.selectable_label(*chapter == i, c.title).clicked()
                                            {
                                                *chapter = i;
                                            }
                                        }
                                    }
                                });
                        },
                    );
                    ui.separator();
                    ui.vertical(|ui| {
                        if searching && *show_results {
                            help_results_ui(ui, query, &terms, &hits, chapter, show_results);
                            return;
                        }
                        let c = &help::CHAPTERS[(*chapter).min(help::CHAPTERS.len() - 1)];
                        ui.horizontal(|ui| {
                            if searching && ui.button("← Résultats").clicked() {
                                *show_results = true;
                            }
                            ui.heading(c.title);
                        });
                        ui.add_space(4.0);
                        egui::ScrollArea::vertical()
                            .id_salt(("help-body", *chapter))
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                help::show_body(ui, c.body, &terms);
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    if *chapter > 0 && ui.button("← Précédent").clicked() {
                                        *chapter -= 1;
                                    }
                                    if *chapter + 1 < help::CHAPTERS.len()
                                        && ui.button("Suivant →").clicked()
                                    {
                                        *chapter += 1;
                                    }
                                });
                            });
                    });
                });
            });
        self.help_open = open;
        if open {
            help::zoom_window(ctx);
        }
    }

    /// Fenêtre « Nouvelle version disponible ».
    fn update_window(&mut self, ctx: &egui::Context) {
        let state = self.updater.state();
        if self.update_dismissed
            || matches!(
                state,
                UpdateState::Idle | UpdateState::Checking | UpdateState::UpToDate
            )
        {
            return;
        }
        let mut open = true;
        egui::Window::new("Mise à jour")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_max_width(420.0);
                match state {
                    UpdateState::Available(r) => {
                        ui.heading(format!("Nouvelle version {}", r.version));
                        ui.label(format!("Tu as la version {}.", update::VERSION));
                        if !r.notes.trim().is_empty() {
                            ui.add_space(4.0);
                            egui::ScrollArea::vertical()
                                .max_height(160.0)
                                .show(ui, |ui| {
                                    ui.label(r.notes.trim());
                                });
                        }
                        ui.add_space(6.0);
                        match update::can_install() {
                            Ok(_) if r.zip_url.is_some() => {
                                ui.horizontal(|ui| {
                                    if ui.button("⬆ Mettre à jour et relancer").clicked() {
                                        self.updater.install(r.clone(), ctx);
                                    }
                                    if ui.button("Plus tard").clicked() {
                                        self.update_dismissed = true;
                                    }
                                });
                            }
                            other => {
                                if let Err(why) = other {
                                    ui.label(format!(
                                        "Installation automatique impossible : {why}."
                                    ));
                                }
                                ui.horizontal(|ui| {
                                    ui.hyperlink_to("Télécharger depuis GitHub", &r.page);
                                    if ui.button("Plus tard").clicked() {
                                        self.update_dismissed = true;
                                    }
                                });
                            }
                        }
                    }
                    UpdateState::Downloading(r) => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(format!("Téléchargement de la version {}…", r.version));
                        });
                    }
                    UpdateState::Installed(v) => {
                        ui.label(format!("La version {v} est installée."));
                        ui.label("Pense à enregistrer ton projet avant de relancer.");
                        ui.horizontal(|ui| {
                            if ui.button("Relancer maintenant").clicked() {
                                match update::relaunch() {
                                    Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                                    Err(e) => self.status = format!("Erreur : {e:#}"),
                                }
                            }
                            if ui.button("Plus tard").clicked() {
                                self.update_dismissed = true;
                            }
                        });
                    }
                    UpdateState::Failed(e) => {
                        ui.label(format!("La mise à jour a échoué : {e}"));
                        if ui.button("Fermer").clicked() {
                            self.updater.dismiss();
                        }
                    }
                    _ => {}
                }
            });
        if !open {
            self.update_dismissed = true;
            if matches!(self.updater.state(), UpdateState::Failed(_)) {
                self.updater.dismiss();
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Échap ferme la fenêtre « Retirer la ligne ? » sans rien supprimer (et ne fait rien d'autre).
        if self.confirm_remove_row.is_some()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.confirm_remove_row = None;
        }
        if !ctx.egui_wants_keyboard_input() {
            let mut down: Vec<usize> = Vec::new();
            let mut up: Vec<usize> = Vec::new();
            let mut space = false;
            let mut save = false;
            let (mut save_as, mut new_key, mut open_key) = (false, false, false);
            let (mut undo_key, mut redo_key) = (false, false);
            ctx.input(|i| {
                for ev in &i.events {
                    if let egui::Event::Key {
                        key,
                        physical_key,
                        pressed,
                        repeat: false,
                        modifiers,
                        ..
                    } = ev
                    {
                        if modifiers.command || modifiers.ctrl {
                            if *pressed && *key == egui::Key::S {
                                if modifiers.shift {
                                    save_as = true;
                                } else {
                                    save = true;
                                }
                            }
                            new_key |= *pressed && *key == egui::Key::N;
                            open_key |= *pressed && *key == egui::Key::O;
                            if *pressed && *key == egui::Key::Z {
                                if modifiers.shift {
                                    redo_key = true;
                                } else {
                                    undo_key = true;
                                }
                            }
                            redo_key |= *pressed && *key == egui::Key::Y;
                            continue;
                        }
                        if *key == egui::Key::Space {
                            space |= *pressed;
                        } else if let Some(pad) = PAD_KEYS
                            .iter()
                            .position(|k| *k == physical_key.unwrap_or(*key))
                        {
                            if *pressed {
                                down.push(pad);
                            } else {
                                up.push(pad);
                            }
                        }
                    }
                }
            });
            if space {
                self.toggle_play();
            }
            if save || save_as {
                self.save_project_dialog(save_as);
            }
            if new_key {
                self.new_project();
            }
            if open_key {
                self.open_project_dialog();
            }
            if undo_key {
                self.undo();
            }
            if redo_key {
                self.redo();
            }
            for pad in down {
                if !self.held[pad] {
                    self.held[pad] = true;
                    self.pad_down(pad);
                }
            }
            for pad in up {
                self.held[pad] = false;
                self.pad_up(pad);
            }
        }
        if let Some(pad) = self.mouse_repeat {
            if !ctx.input(|i| i.pointer.primary_down()) {
                self.mouse_repeat = None;
                self.pad_up(pad);
            }
        }
        while let Ok(h) = self.midi_rx.try_recv() {
            // En 16 HAUTEURS, le pad qui correspond à la note s'allume (s'il est à l'écran).
            if let Some(key) = midi::note_to_pad(h.note).filter(|_| self.sixteen_pitches.is_some())
            {
                self.pad_lit[key] = Some(Instant::now());
            }
            if self.note_repeat {
                self.flash[h.pad] = Some(Instant::now());
            } else {
                self.pad_hit(h.pad, h.velocity, h.pitch, true);
            }
        }
        // Coups du Note Repeat : on les allume et, en enregistrement, on les inscrit.
        let mut hits = Vec::new();
        while let Ok(h) = self.repeat_rx.pop() {
            hits.push(h);
        }
        for h in hits {
            self.flash[h.pad] = Some(Instant::now());
            if self.recording && self.playing {
                self.record_note((h.pad, h.velocity, h.pitch), h.section, h.tick, false);
            }
        }
        if self.note_repeat
            || self
                .flash
                .iter()
                .any(|f| f.is_some_and(|t| t.elapsed().as_millis() < 120))
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
        // Séparation et pose des stems : résultats des threads, même hors de l'onglet.
        #[cfg(feature = "stems")]
        {
            self.poll_stems();
            self.poll_placing();
        }
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!("{}   ·   Clic : coup   ·   Clic droit : accent   ·   Molette : vélocité   ·   Espace : lecture   ·   Pads : WXCV / QSDF / AZER / 1234", self.status));
            });
        });
        self.update_window(&ctx);
        self.help_window(&ctx);
        // Échap quitte le plein écran, sauf si un champ de texte a la main (il s'en sert).
        if (self.sample_open || self.mixer_open || self.autotune_open || self.harmonie_open)
            && !ctx.egui_wants_keyboard_input()
            && ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            if self.harmonie_open {
                self.harmonie_open = false;
            } else if self.autotune_open {
                self.autotune_open = false;
            } else if self.mixer_open {
                self.mixer_open = false;
            } else {
                self.sample_open = false;
            }
        }
        self.poll_meters(&ctx);
        if self.mixer_open {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .id_salt("mixer-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.mixer_ui(ui));
            });
        } else if self.autotune_open {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.add_space(4.0);
                self.autotune_screen_ui(ui);
            });
        } else if self.harmonie_open {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .id_salt("harmonie-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.harmonie_screen_ui(ui));
            });
        } else {
            egui::Panel::top("topbar")
                .frame(egui::Frame::new().fill(self.skin.palette().deck))
                .show(ui, |ui| self.top_bar_ui(ui));
            if self.sample_open {
                // Page Sample : les petits pads pour choisir, l'éditeur, les réglages du pad.
                egui::Panel::left("sample-pads")
                    .resizable(false)
                    .exact_size(232.0)
                    .show(ui, |ui| {
                        ui.add_space(52.0);
                        self.pad_picker_ui(ui);
                    });
                egui::Panel::right("inspector")
                    .resizable(true)
                    .default_size(320.0)
                    .min_size(270.0)
                    .max_size(520.0)
                    .show(ui, |ui| self.inspector_ui(ui));
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .id_salt("editor-scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.editor_ui(ui));
                });
            } else {
                // Écran principal : bibliothèque à gauche, séquenceur en haut, pads en bas.
                if self.library.open {
                    egui::Panel::left("library")
                        .resizable(true)
                        .default_size(250.0)
                        .min_size(200.0)
                        .max_size(460.0)
                        .show(ui, |ui| self.library_ui(ui));
                } else {
                    egui::Panel::left("library-closed")
                        .resizable(false)
                        .exact_size(30.0)
                        .show(ui, |ui| {
                            ui.add_space(8.0);
                            if ui
                                .button("▶")
                                .on_hover_text("Afficher la bibliothèque : sons, kits, projets")
                                .clicked()
                            {
                                self.library.open = true;
                                self.save_prefs();
                            }
                        });
                }
                let pads_h = pads::panel_height(ui.available_height());
                egui::Panel::bottom("pads")
                    .resizable(false)
                    .exact_size(pads_h)
                    .show(ui, |ui| {
                        ui.add_space(8.0);
                        self.pads_panel_ui(ui);
                    });
                egui::CentralPanel::default().show(ui, |ui| {
                    self.sequence_bar(ui);
                    self.long_sound_hint(ui);
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .id_salt("grid-v")
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.grid_ui(ui));
                });
            }
        }
        // Un son de la bibliothèque lâché sur une piste pendant cette image.
        self.apply_library_drop();
        if self.playing {
            ctx.request_repaint();
        }
        self.recovery_window(&ctx);
        self.confirm_remove_row_window(&ctx);
        self.track_changes(&ctx);
        let closing = ctx.input(|i| i.viewport().close_requested());
        self.autosave(closing);
        if self.changes != self.autosaved_changes {
            ctx.request_repaint_after(AUTOSAVE_EVERY);
        }
    }
}

/// Chemin de `f` relatif à `dir` si `f` est dedans, sinon absolu.
fn relative_to(f: &Path, dir: &Path) -> String {
    let abs = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let (f, dir) = (abs(f), abs(dir));
    f.strip_prefix(&dir)
        .map(|r| r.to_path_buf())
        .unwrap_or(f)
        .to_string_lossy()
        .into_owned()
}

/// `dest` est déjà une copie à jour de `src` : même taille et copiée après la dernière
/// modification de `src`.
fn already_copied(src: &Path, dest: &Path) -> bool {
    let (Ok(s), Ok(d)) = (std::fs::metadata(src), std::fs::metadata(dest)) else {
        return false;
    };
    match (s.modified(), d.modified()) {
        (Ok(sm), Ok(dm)) => s.len() == d.len() && dm >= sm,
        _ => false,
    }
}

/// Nom de fichier sûr à partir d'un nom de pad.
fn safe_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() {
        "son".into()
    } else {
        s
    }
}

/// Liste des résultats d'une recherche dans l'aide : pour chaque chapitre,
/// les paragraphes qui contiennent les mots cherchés, surlignés.
fn help_results_ui(
    ui: &mut egui::Ui,
    query: &str,
    terms: &[String],
    hits: &[help::SearchHit],
    chapter: &mut usize,
    show_results: &mut bool,
) {
    const MAX_PASSAGES: usize = 4;
    let n: usize = hits.iter().map(|h| h.passages.len().max(1)).sum();
    ui.heading(if hits.is_empty() {
        format!("Aucun résultat pour « {} »", query.trim())
    } else {
        format!(
            "{n} résultat{} pour « {} »",
            if n > 1 { "s" } else { "" },
            query.trim()
        )
    });
    ui.add_space(4.0);
    egui::ScrollArea::vertical()
        .id_salt("help-results")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if hits.is_empty() {
                ui.label("Essaie un autre mot, ou un mot plus court (« tempo », « boucle », « export »…).");
                ui.label("Les accents et les majuscules ne comptent pas.");
                return;
            }
            for h in hits {
                let c = &help::CHAPTERS[h.chapter];
                let title = help::highlighted(
                    ui,
                    c.title,
                    terms,
                    egui::TextFormat::simple(
                        egui::FontId::proportional(15.0),
                        ui.visuals().hyperlink_color,
                    ),
                );
                if ui
                    .add(egui::Label::new(title).sense(egui::Sense::click()))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Ouvrir le chapitre")
                    .clicked()
                {
                    *chapter = h.chapter;
                    *show_results = false;
                }
                let mut last_section = "";
                for p in h.passages.iter().take(MAX_PASSAGES) {
                    if !p.section.is_empty() && p.section != last_section && !p.line.starts_with("# ") {
                        ui.horizontal(|ui| {
                            ui.add_space(12.0);
                            ui.weak(format!("› {}", p.section));
                        });
                    }
                    last_section = p.section;
                    let is_heading = p.line.starts_with("# ");
                    let text = if is_heading {
                        format!("› {}", help::plain_line(p.line))
                    } else {
                        help::plain_line(p.line)
                    };
                    let mut fmt = help::body_format(ui);
                    if is_heading {
                        fmt.color = ui.visuals().weak_text_color();
                    }
                    ui.horizontal_top(|ui| {
                        ui.add_space(12.0);
                        let job = help::highlighted(ui, &text, terms, fmt);
                        if ui
                            .add(egui::Label::new(job).wrap().sense(egui::Sense::click()))
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            *chapter = h.chapter;
                            *show_results = false;
                        }
                    });
                }
                if h.passages.len() > MAX_PASSAGES {
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        if ui
                            .link(format!("+ {} autres passages dans ce chapitre", h.passages.len() - MAX_PASSAGES))
                            .clicked()
                        {
                            *chapter = h.chapter;
                            *show_results = false;
                        }
                    });
                }
                ui.add_space(10.0);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Les tests qui ouvrent la sortie audio (App::new) passent un par un : sur les runners
    /// macOS, CoreAudio refuse d'ouvrir plusieurs sorties en même temps (OSStatus « !obj »).
    pub(super) fn audio_lock() -> std::sync::MutexGuard<'static, ()> {
        static AUDIO: std::sync::Mutex<()> = std::sync::Mutex::new(());
        AUDIO.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn wave_zoom_keeps_the_point_under_the_pointer_and_stays_inside_the_sound() {
        let mut v = WaveView::default();
        v.for_sound(0, 10_000);
        assert_eq!((v.start, v.span), (0.0, 10_000.0));
        // Zoom ×4 autour du quart du son : l'échantillon 2500 reste au même endroit.
        v.zoom_by(4.0, 0.25);
        assert_eq!(v.span, 2_500.0);
        assert!((v.start + 0.25 * v.span - 2_500.0).abs() < 1e-6);
        // On ne descend pas sous le zoom maximum et on ne sort jamais du son.
        v.zoom_by(1e9, 1.0);
        assert_eq!(v.span, WaveView::MIN_SPAN);
        assert!(v.start + v.span <= 10_000.0);
        v.zoom_by(1e-9, 0.0);
        assert_eq!((v.start, v.span), (0.0, 10_000.0));
        // « Zone » montre DÉBUT..FIN avec une marge, et un autre son remet la vue à zéro.
        v.show(4_000, 5_000);
        assert!(v.start < 4_000.0 && v.start + v.span > 5_000.0 && v.span < 1_200.0);
        v.for_sound(1, 10_000);
        assert_eq!((v.start, v.span), (0.0, 10_000.0));
    }

    #[test]
    fn project_file_round_trips() {
        let mut seq = Sequence::empty(2);
        seq.name = "Couplet".into();
        seq.add(Note {
            tick: 37,
            pad: 3,
            velocity: 88,
            pitch: 0,
        });
        let project = ProjectFile {
            version: 1,
            bpm: 94.0,
            swing: 62.0,
            colour_on: true,
            machine: Machine::Sp1200,
            sequences: vec![seq.clone(), Sequence::empty(8)],
            current: 1,
            song: vec![
                SongStep {
                    sequence: 0,
                    repeats: 4,
                },
                SongStep {
                    sequence: 1,
                    repeats: 1,
                },
            ],
            song_mode: true,
            fx: FxParams::default(),
            pads: vec![PadFile {
                name: "kick".into(),
                file: Some("sons/kick.wav".into()),
                ..Default::default()
            }],
        };
        let json = serde_json::to_string(&project).unwrap();
        let back: ProjectFile = serde_json::from_str(&json).unwrap();
        assert_eq!(back.sequences[0], seq);
        assert_eq!(back.song, project.song);
        assert_eq!(back.pads[0].file.as_deref(), Some("sons/kick.wav"));
        assert_eq!(
            song_order(&back.song, back.sequences.len()),
            vec![0, 0, 0, 0, 1]
        );
    }

    #[test]
    fn paths_are_stored_relative_to_the_project() {
        let dir = std::env::temp_dir().join("mpc-sampler-rel-test");
        std::fs::create_dir_all(dir.join("sons")).unwrap();
        let f = dir.join("sons/a.wav");
        std::fs::write(&f, b"x").unwrap();
        assert_eq!(relative_to(&f, &dir), "sons/a.wav");
        assert_eq!(safe_name("Caisse claire/2"), "Caisse_claire_2");
        assert_eq!(safe_name(""), "son");
    }

    /// « Caler le son sur le projet » : le son et ses tranches sont étirés, les zones suivent,
    /// le tempo du projet ne bouge pas et Cmd+Z rend le son d'origine.
    /// Demande une sortie audio : `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn stretch_to_project_follows_slices_and_undoes() {
        let _audio = audio_lock();
        let mut app = App::new(None, egui::Context::default()).unwrap();
        // Un clic toutes les 0,5 s pendant 8 s : 120 BPM.
        let sr = 44_100;
        let mut clicks = vec![0.0f32; sr as usize * 8];
        for k in 0..16 {
            for i in 0..400 {
                clicks[k * sr as usize / 2 + i] = (1.0 - i as f32 / 400.0) * 0.8;
            }
        }
        app.set_source(0, "clics".into(), clicks, sr);
        app.selected = 0;
        app.chop(vec![0, app.pads[0].end / 2]);
        let before = app.snapshot();
        let (len0, mid0) = (
            app.pads[0].full.as_ref().unwrap().data.len(),
            app.pads[1].start,
        );
        app.bpm = 100.0;
        app.stretch_to_project(0, 120.0, 1.0);
        let len1 = app.pads[0].full.as_ref().unwrap().data.len();
        assert!((len1 as f64 / len0 as f64 - 1.2).abs() < 0.001);
        assert!(same_arc(&app.pads[0].source, &app.pads[1].source));
        assert_eq!(app.pads[1].start, stretch::map_position(mid0, 1.2));
        assert!(app.pads[0].path.is_none());
        assert_eq!(app.bpm, 100.0);
        let (s, e) = (app.pads[0].start, app.pads[0].end);
        let est = tempo::estimate_bpm(
            &app.pads[0].full.as_ref().unwrap().data[s..e],
            app.sample_rate,
        )
        .unwrap();
        assert!((est.bpm - 100.0).abs() < 1.0, "{}", est.bpm);
        app.restore(before);
        assert_eq!(app.pads[0].full.as_ref().unwrap().data.len(), len0);
    }

    #[test]
    fn zone_du_pad_dans_le_son_d_origine() {
        // Son préparé à 40 kHz, d'origine à 44,1 kHz : même durée, positions proportionnelles.
        assert_eq!(zone_in_source(0, 40_000, 40_000, 44_100), (0, 44_100));
        assert_eq!(
            zone_in_source(10_000, 20_000, 40_000, 44_100),
            (11_025, 22_050)
        );
        // Fin au-delà du son : bornée.
        assert_eq!(zone_in_source(0, 50_000, 40_000, 44_100), (0, 44_100));
        assert_eq!(zone_in_source(0, 10, 0, 10), (0, 0));
    }

    /// La croix d'une ligne ne supprime rien sans confirmation ; « Retirer » enlève le son et
    /// les coups du pad, fait remonter les lignes suivantes, et Cmd+Z remet tout.
    #[test]
    fn remove_row_shifts_the_next_tracks_up_and_undo_restores_it() {
        let _audio = audio_lock();
        let mut app = App::new(None, egui::Context::default()).unwrap();
        for i in 0..NUM_PADS {
            app.clear_pad(i);
        }
        let sr = app.sample_rate;
        for (pad, name) in ["kick", "snare", "hat"].iter().enumerate() {
            app.set_source(pad, (*name).into(), vec![0.5; 1000], sr);
        }
        app.visible_rows = 3;
        app.sequences = vec![Sequence::empty(1), Sequence::empty(1)];
        app.sequences[0].set(0, 0, 100);
        app.sequences[0].set(1, 4, 100);
        app.sequences[0].set(2, 8, 100);
        app.sequences[1].set(1, 2, 100);
        app.sequences[1].set(2, 6, 100);
        app.pads[2].muted = true;
        app.selected = 2;
        app.track_changes(&egui::Context::default());
        // Demander la suppression n'enlève rien.
        app.confirm_remove_row = Some(1);
        assert_eq!(app.pads[1].name, "snare");
        assert_eq!(app.visible_rows, 3);
        app.confirm_remove_row = None;
        app.remove_row(1);
        assert_eq!(app.visible_rows, 2);
        assert_eq!(app.pads[0].name, "kick");
        assert_eq!(app.pads[1].name, "hat");
        assert!(app.pads[1].muted);
        assert!(app.pads[2].full.is_none());
        assert_eq!(app.selected, 1);
        assert_eq!(app.sequences[0].get(0, 0), 100);
        assert_eq!(app.sequences[0].get(1, 8), 100);
        assert_eq!(app.sequences[0].get(1, 4), 0);
        assert_eq!(app.sequences[1].get(1, 6), 100);
        assert_eq!(app.sequences[1].notes.len(), 1);
        app.track_changes(&egui::Context::default());
        app.undo();
        assert_eq!(app.visible_rows, 3);
        assert_eq!(app.pads[1].name, "snare");
        assert_eq!(app.sequences[0].get(1, 4), 100);
        // Renommer (clic droit) : espaces retirés, nom vide refusé, Cmd+Z remet l'ancien.
        app.rename_track(0, "  Grosse caisse ");
        assert_eq!(app.pads[0].name, "Grosse caisse");
        app.rename_track(0, "   ");
        assert_eq!(app.pads[0].name, "Grosse caisse");
        app.track_changes(&egui::Context::default());
        app.undo();
        assert_eq!(app.pads[0].name, "kick");
        // On garde toujours au moins une ligne.
        app.visible_rows = 1;
        app.remove_row(0);
        assert_eq!(app.visible_rows, 1);
        assert_eq!(app.pads[0].name, "kick");
    }

    /// « Caler et découper » : le son passe au tempo du projet, la boucle part du premier coup,
    /// chaque temps a son pad et la séquence rejoue les tranches dans l'ordre sur chaque temps.
    #[test]
    fn lock_and_slice_stretches_chops_and_writes_the_sequence() {
        let _audio = audio_lock();
        let mut app = App::new(None, egui::Context::default()).unwrap();
        for i in 0..NUM_PADS {
            app.clear_pad(i);
        }
        let sr = app.sample_rate;
        // Un coup par temps à 100 BPM pendant 3 mesures, après 0,3 s de silence.
        let beat = 60.0 * sr as f64 / 100.0;
        let lead = (0.3 * sr as f64) as usize;
        let mut clicks = vec![0.0f32; lead + (beat * 12.5) as usize];
        for k in 0..12 {
            let at = lead + (k as f64 * beat) as usize;
            for i in 0..300 {
                clicks[at + i] = (1.0 - i as f32 / 300.0) * if k % 4 == 0 { 0.9 } else { 0.5 };
            }
        }
        app.set_source(2, "boucle".into(), clicks, sr);
        app.selected = 2;
        app.bpm = 120.0;
        app.sequences[app.current] = Sequence::empty(1);
        // Trop de pads demandés depuis le pad 3 pour 4 mesures (16 temps).
        assert!(app.lock_and_slice(2, 4, Some((100.0, 1.0))).is_err());
        let msg = app.lock_and_slice(2, 2, Some((100.0, 1.0))).unwrap();
        assert!(msg.contains("100.0 à 120.0"), "{msg}");
        // Son étiré ×100/120, tempo du projet inchangé.
        assert_eq!(app.bpm, 120.0);
        let new_beat = 60.0 * sr as f64 / 120.0;
        let first = stretch::map_position(lead, 100.0 / 120.0);
        // 8 tranches d'un temps chacune, sur les pads 3 à 10, à partir du premier coup.
        for i in 0..8 {
            let p = &app.pads[2 + i];
            assert!(same_arc(&p.source, &app.pads[2].source));
            let want = first as f64 + i as f64 * new_beat;
            assert!(
                (p.start as f64 - want).abs() < 0.01 * sr as f64,
                "pad {} : {} au lieu de {want}",
                3 + i,
                p.start
            );
            assert!((((p.end - p.start) as f64) - new_beat).abs() <= 1.0);
        }
        // Séquence allongée à 2 mesures, une note par temps, tranche i sur le temps i.
        let seq = app.seq();
        assert_eq!(seq.bars, 2);
        assert_eq!(seq.notes.len(), 8);
        for (i, n) in seq.notes.iter().enumerate() {
            assert_eq!((n.tick, n.pad), (i as u32 * PPQN, 2 + i));
        }
        // Séquence de 4 mesures : la boucle d'une mesure est rejouée 4 fois, les autres pistes
        // ne bougent pas.
        app.set_source(0, "boucle".into(), vec![0.0; sr as usize * 4], sr);
        app.sequences[app.current] = Sequence::empty(4);
        app.seq_mut().set(15, 0, 100);
        app.lock_and_slice(0, 1, None).unwrap();
        let seq = app.seq();
        assert_eq!(seq.bars, 4);
        assert_eq!(seq.notes.iter().filter(|n| n.pad < 4).count(), 16);
        assert_eq!(seq.get(15, 0), 100);
        assert!(seq
            .notes
            .iter()
            .any(|n| n.pad == 3 && n.tick == 3 * TICKS_PER_BAR + 3 * PPQN));
    }

    /// « ✂ Aux mesures » / « ✂ Aux temps » : les tranches suivent la grille, et le « 1 »
    /// déplacé à la main est gardé dans le projet.
    #[test]
    fn chop_on_grid_follows_beats_and_anchor_is_saved() {
        let _audio = audio_lock();
        let mut app = App::new(None, egui::Context::default()).unwrap();
        for i in 0..NUM_PADS {
            app.clear_pad(i);
        }
        app.bpm = 120.0;
        let sr = app.sample_rate as usize;
        // 4 mesures de silence : pas de tempo dans le son, la grille prend celui du projet.
        app.set_source(0, "silence".into(), vec![0.0; sr * 8], sr as u32);
        app.selected = 0;
        let len = app.pads[0].end;
        let (anchor, bpm, from_sound) = app.beat_grid_of(0).unwrap();
        assert_eq!((anchor, bpm, from_sound), (0, 120.0, false));
        app.chop_on_grid(4);
        let bar = 2 * sr;
        for i in 0..4 {
            assert!(app.pads[i].start.abs_diff(i * bar) <= 1, "pad {i}");
        }
        assert_eq!(app.pads[3].end, len);
        // « 1 » déplacé d'un temps : une levée d'un temps a sa tranche.
        app.set_source(0, "silence".into(), vec![0.0; sr * 8], sr as u32);
        app.pads[0].beat_anchor = Some(sr / 2);
        app.chop_on_grid(4);
        assert_eq!(app.pads[0].start, 0);
        assert!(app.pads[1].start.abs_diff(sr / 2) <= 1);
        // Sauvegarde / ouverture.
        app.set_source(0, "silence".into(), vec![0.0; sr * 8], sr as u32);
        app.pads[0].beat_anchor = Some(1234);
        let dir = std::env::temp_dir().join(format!("grille-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("p.mpcproj");
        app.save_project(&path);
        // Une seule sortie audio ouverte à la fois : on ferme la première app avant la seconde.
        drop(app);
        let mut other = App::new(None, egui::Context::default()).unwrap();
        other.open_project(&path);
        assert_eq!(other.pads[0].beat_anchor, Some(1234));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// « Copier la zone » : la copie ne garde que DÉBUT..FIN, l'original ne bouge pas.
    #[test]
    fn copy_zone_keeps_only_between_markers() {
        let _audio = audio_lock();
        let mut app = App::new(None, egui::Context::default()).unwrap();
        for i in 0..NUM_PADS {
            app.clear_pad(i);
        }
        let sr = 44_100;
        // Rampe : la valeur dit d'où vient chaque échantillon.
        let ramp: Vec<f32> = (0..sr).map(|i| i as f32 / sr as f32).collect();
        app.set_source(2, "rampe".into(), ramp, sr as u32);
        let len = app.pads[2].full.as_ref().unwrap().data.len();
        app.pads[2].start = len / 4;
        app.pads[2].end = len * 3 / 4;
        app.pads[2].params.tune = 3.0;
        app.apply_region(2);
        let before = app.snapshot();
        app.copy_zone(2);
        assert_eq!(app.selected, 3);
        let c = &app.pads[3];
        let src = &c.source.as_ref().unwrap().0;
        assert!(
            (src.len() as i64 - sr as i64 / 2).abs() <= 2,
            "{}",
            src.len()
        );
        assert!((src[0] - 0.25).abs() < 0.001);
        assert!((src[src.len() - 1] - 0.75).abs() < 0.001);
        assert_eq!((c.start, c.end), (0, c.full.as_ref().unwrap().data.len()));
        assert_eq!(c.params.tune, 3.0);
        assert_eq!(c.name, "rampe (zone)");
        // L'original n'a pas changé.
        assert_eq!((app.pads[2].start, app.pads[2].end), (len / 4, len * 3 / 4));
        assert_eq!(app.pads[2].source.as_ref().unwrap().0.len(), sr);
        // Pad vide suivant ; quand il n'y en a plus, rien ne change.
        app.copy_zone(2);
        assert!(app.pads[4].full.is_some());
        app.restore(before);
        assert!(app.pads[3].full.is_none());
    }

    /// « Inverser » : seule la zone est retournée, les tranches sœurs gardent l'original,
    /// rappuyer remet le son à l'endroit et Cmd+Z annule.
    #[test]
    fn trim_zone_keeps_only_the_zone_on_the_same_pad() {
        let _audio = audio_lock();
        let mut app = App::new(None, egui::Context::default()).unwrap();
        for i in 0..NUM_PADS {
            app.clear_pad(i);
        }
        let sr = 44_100;
        let ramp: Vec<f32> = (0..sr).map(|i| i as f32 / sr as f32).collect();
        app.set_source(0, "rampe".into(), ramp.clone(), sr as u32);
        let len = app.pads[0].end;
        // Deux tranches partagent le son : seule la première est rognée.
        app.chop(vec![0, len / 2]);
        app.pads[0].start = len / 8;
        app.pads[0].end = len / 4;
        app.track_changes(&egui::Context::default());
        app.trim_zone(0);
        let src = &app.pads[0].source.as_ref().unwrap().0;
        let (a, b) = zone_in_source(len / 8, len / 4, len, sr);
        assert_eq!(src.len(), b - a);
        assert_eq!(src[0], ramp[a]);
        assert_eq!(app.pads[0].start, 0);
        assert_eq!(
            app.pads[0].end,
            app.pads[0].full.as_ref().unwrap().data.len()
        );
        assert!(app.pads[0].path.is_none());
        assert_eq!(app.pads[1].source.as_ref().unwrap().0.len(), sr);
        // Rien à rogner quand la zone est déjà le son entier.
        let before = app.pads[0].source.clone();
        app.trim_zone(0);
        assert!(same_arc(&app.pads[0].source, &before));
        app.track_changes(&egui::Context::default());
        app.undo();
        assert_eq!(app.pads[0].source.as_ref().unwrap().0.len(), sr);
        assert_eq!(app.pads[0].start, len / 8);
    }

    #[test]
    fn reverse_zone_flips_only_the_zone_of_this_pad() {
        let _audio = audio_lock();
        let mut app = App::new(None, egui::Context::default()).unwrap();
        for i in 0..NUM_PADS {
            app.clear_pad(i);
        }
        let sr = 44_100;
        let ramp: Vec<f32> = (0..sr).map(|i| i as f32 / sr as f32).collect();
        app.set_source(0, "rampe".into(), ramp.clone(), sr as u32);
        app.selected = 0;
        let len = app.pads[0].end;
        app.chop(vec![0, len / 2]);
        let (start, end) = (app.pads[0].start, app.pads[0].end);
        assert_eq!((start, end), (0, len / 2));
        let before = app.snapshot();
        app.reverse_zone(0);
        let src = &app.pads[0].source.as_ref().unwrap().0;
        assert_eq!(src.len(), sr);
        // Début de zone = ancienne fin ; hors zone, rien ne bouge.
        assert!((src[0] - 0.5).abs() < 0.001, "{}", src[0]);
        assert!((src[sr / 2 - 1] - 0.0).abs() < 0.001);
        assert_eq!(src[sr / 2..], ramp[sr / 2..]);
        assert_eq!((app.pads[0].start, app.pads[0].end), (start, end));
        assert!(app.pads[0].path.is_none());
        // La tranche sœur garde le son d'origine.
        assert_eq!(app.pads[1].source.as_ref().unwrap().0, ramp);
        assert!(!same_arc(&app.pads[0].source, &app.pads[1].source));
        // Deux fois = à l'endroit.
        app.reverse_zone(0);
        assert_eq!(app.pads[0].source.as_ref().unwrap().0, ramp);
        app.reverse_zone(0);
        app.restore(before);
        assert_eq!(app.pads[0].source.as_ref().unwrap().0, ramp);
    }

    #[test]
    fn autotune_track_corrects_the_whole_sound_of_this_track() {
        let _audio = audio_lock();
        let mut app = App::new(None, egui::Context::default()).unwrap();
        for i in 0..NUM_PADS {
            app.clear_pad(i);
        }
        // « Voix » à 230 Hz (entre La et La#) pendant 1 s.
        let sr = 44_100usize;
        let mut phase = 0.0f32;
        let voice: Vec<f32> = (0..sr)
            .map(|_| {
                phase = (phase + 230.0 / sr as f32).fract();
                0.3 * (2.0 * phase - 1.0)
            })
            .collect();
        app.set_source(0, "voix".into(), voice.clone(), sr as u32);
        app.selected = 0;
        let len = app.pads[0].end;
        app.chop(vec![0, len / 2]);
        let (start, end) = (app.pads[0].start, app.pads[0].end);
        app.autotune = crate::autotune::Reglages {
            vitesse_ms: 0.0,
            ..Default::default()
        };
        let before = app.snapshot();
        app.autotune_track(0);
        let src = app.pads[0].source.as_ref().unwrap().0.clone();
        assert_eq!(src.len(), sr);
        // Tout le son de la piste est corrigé, au-delà de sa zone DÉBUT–FIN.
        let chromatic = crate::autotune::Gamme::Chromatique;
        for part in [
            &src[2_000..sr / 2 - 2_000],
            &src[sr / 2 + 2_000..sr - 2_000],
        ] {
            let an = crate::autotune::analyser(part, sr as u32);
            let cents = crate::autotune::ecart_moyen_cents(&an, 0, chromatic);
            assert!(cents.unwrap() < 5.0, "{cents:?}");
        }
        // Marqueurs inchangés ; l'autre piste du même son garde l'original.
        assert_eq!((app.pads[0].start, app.pads[0].end), (start, end));
        assert!(app.pads[0].path.is_none());
        assert_eq!(app.pads[1].source.as_ref().unwrap().0, voice);
        assert!(app.status.contains("toute la piste 1"), "{}", app.status);
        app.restore(before);
        assert_eq!(app.pads[0].source.as_ref().unwrap().0, voice);
    }

    #[test]
    fn autotune_screen_closes_the_other_screens() {
        let _audio = audio_lock();
        let mut app = App::new(None, egui::Context::default()).unwrap();
        app.mixer_open = true;
        app.sample_open = true;
        app.open_autotune();
        assert!(app.autotune_open && !app.mixer_open && !app.sample_open);
    }

    /// Accords plaqués à chaque temps (harmoniques comprises), sur 8 temps.
    fn chord_loop(bpm: f32, transpose: f32, sr: usize) -> Vec<f32> {
        let chords = [
            [45, 57, 60, 64],
            [50, 57, 62, 65],
            [52, 59, 64, 67],
            [45, 57, 60, 64],
        ];
        let beat = 60.0 / bpm * sr as f32;
        (0..(beat * 8.0).round() as usize)
            .map(|i| {
                let b = ((i as f32 / beat) as usize).min(7);
                let t = (i as f32 - b as f32 * beat).max(0.0) / sr as f32;
                let env = (t / 0.004).min(1.0) * (-2.5 * t).exp();
                chords[b / 2]
                    .iter()
                    .map(|&n| {
                        let f = 440.0 * 2f32.powf((n as f32 - 69.0 + transpose) / 12.0);
                        let w = std::f32::consts::TAU * f * t;
                        env * (0.12 * w.sin() + 0.05 * (2.0 * w).sin())
                    })
                    .sum()
            })
            .collect()
    }

    #[test]
    fn harmoniser_brings_the_second_pad_onto_the_first() {
        let _audio = audio_lock();
        let mut app = App::new(None, egui::Context::default()).unwrap();
        for i in 0..NUM_PADS {
            app.clear_pad(i);
        }
        let sr = 44_100;
        let reference = chord_loop(90.0, 0.0, sr);
        let second = chord_loop(100.0, 2.3, sr);
        app.set_source(2, "ref".into(), reference.clone(), sr as u32);
        app.set_source(5, "second".into(), second.clone(), sr as u32);
        // Une tranche du même son sur un autre pad garde l'original.
        app.pads[6] = app.pads[5].clone();
        // L'accord du pad compte : +1 demi-ton, donc plus rapide et plus haut.
        app.pads[5].params.tune = 1.0;
        app.selected = 5;
        app.mixer_open = true;
        app.open_harmonie();
        assert!(app.harmonie_open && !app.mixer_open);
        assert_eq!(app.harmonie.paire, [Some(2), Some(5)]);
        app.harmonie.projet = true;
        let before = app.snapshot();
        let plan = app.harmonie_plan().unwrap();
        assert!((plan.demi_tons + 3.3).abs() < 0.1, "{plan:?}");
        app.harmoniser();
        assert!(app.status.contains("harmonisé"), "{}", app.status);
        assert!((app.bpm - 90.0).abs() < 0.1, "{}", app.bpm);
        // Ce qu'on entend (accord compris) dure comme la référence et a sa tonalité.
        let p = &app.pads[5];
        let heard =
            (p.end - p.start) as f64 / app.sample_rate as f64 / engine::speed_ratio(&p.params);
        let want = reference.len() as f64 / sr as f64;
        assert!((heard - want).abs() < 0.003, "{heard} s, attendu {want}");
        assert!(p.path.is_none());
        let src = p.source.clone().unwrap();
        let real =
            crate::harmonie::analyser(&src.0, src.1).a_la_vitesse(engine::speed_ratio(&p.params));
        let r = app.harmonie_analysis(0).unwrap().tonalite.unwrap();
        let gap = crate::harmonie::ecart_demi_tons(&r, &real.tonalite.unwrap());
        assert!(gap.abs() < 0.1, "{gap}");
        // Plus rien à faire ensuite ; la référence et l'autre tranche n'ont pas bougé.
        assert!(app.harmonie_plan().unwrap().rien_a_faire());
        assert_eq!(app.pads[2].source.as_ref().unwrap().0, reference);
        assert_eq!(app.pads[6].source.as_ref().unwrap().0, second);
        app.restore(before);
        assert_eq!(app.pads[5].source.as_ref().unwrap().0, second);
        assert!(!app.harmonie_plan().unwrap().rien_a_faire());
    }

    #[test]
    fn harmoniser_aligns_the_first_hits() {
        let _audio = audio_lock();
        let mut app = App::new(None, egui::Context::default()).unwrap();
        for i in 0..NUM_PADS {
            app.clear_pad(i);
        }
        let sr = 44_100;
        // 0,1 s de silence devant la référence, 0,37 s devant le second (et une fin qui traîne).
        let with_lead = |lead: f32, x: Vec<f32>, tail: f32| {
            let mut v = vec![0.0; (lead * sr as f32) as usize];
            v.extend(x);
            v.resize(v.len() + (tail * sr as f32) as usize, 0.0);
            v
        };
        let reference = with_lead(0.1, chord_loop(90.0, 0.0, sr), 0.0);
        let second = with_lead(0.37, chord_loop(100.0, 0.0, sr), 0.3);
        app.set_source(0, "ref".into(), reference, sr as u32);
        app.set_source(1, "second".into(), second, sr as u32);
        app.harmonie.paire = [Some(0), Some(1)];
        app.harmoniser();
        assert!(app.status.contains("départs alignés"), "{}", app.status);
        let wait = |app: &App, pad: usize| {
            let p = &app.pads[pad];
            let zone = &p.full.as_ref().unwrap().data[p.start..p.end];
            tempo::first_hit(zone, app.sample_rate).unwrap() as f32 / app.sample_rate as f32
        };
        let (a, b) = (wait(&app, 0), wait(&app, 1));
        assert!((a - b).abs() < 0.012, "{a} s et {b} s");
        let plan = app.harmonie_plan().unwrap();
        assert!(!app.harmonie_ready(&plan), "tout est en place");
        // Seul le tempo du projet reste à régler : le bouton redevient actif et ne touche pas
        // au son.
        app.harmonie.projet = true;
        assert!(app.harmonie_ready(&plan));
        let source = app.pads[1].source.clone();
        app.harmoniser();
        assert!((app.bpm - 90.0).abs() < 0.5, "{}", app.bpm);
        assert!(same_arc(&source, &app.pads[1].source));
        assert!(!app.harmonie_ready(&plan));
    }

    #[test]
    fn harmoniser_pair_and_manual_corrections() {
        let _audio = audio_lock();
        let mut app = App::new(None, egui::Context::default()).unwrap();
        for i in 0..NUM_PADS {
            app.clear_pad(i);
        }
        app.open_harmonie();
        assert_eq!(app.harmonie.paire, [None, None]);
        app.harmoniser(); // sans effet, sans plantage
        let sr = 44_100;
        app.set_source(0, "a".into(), chord_loop(90.0, 0.0, sr), sr as u32);
        app.set_source(1, "b".into(), chord_loop(90.0, 0.0, sr), sr as u32);
        app.open_harmonie();
        assert_eq!(app.harmonie.paire, [Some(0), Some(1)]);
        // Choisir à droite le pad de gauche échange les deux.
        app.harmonie_choose(1, 0);
        assert_eq!(app.harmonie.paire, [Some(1), Some(0)]);
        assert!(app.harmonie_plan().unwrap().rien_a_faire());
        // Tempo corrigé à la main : c'est lui qui compte.
        let mut a = app.harmonie_analysis(1).unwrap();
        a.tempo = Some(80.0);
        app.harmonie_correct(1, a);
        let plan = app.harmonie_plan().unwrap();
        assert!((plan.ratio - 80.0 / 90.0).abs() < 0.002, "{plan:?}");
        // Un pad vidé quitte la paire à l'ouverture suivante.
        app.clear_pad(1);
        app.open_harmonie();
        assert_eq!(app.harmonie.paire, [Some(0), None]);
    }

    #[test]
    fn sixteen_pitches_climb_by_semitones() {
        assert_eq!(sixteen_pitch(0, 0), 0);
        assert_eq!(sixteen_pitch(15, 1), 27);
        assert_eq!(sixteen_pitch(0, -2), -24);
        assert_eq!(pitch_label(3), "+3");
        assert_eq!(pitch_label(-5), "−5");
        assert_eq!(pitch_label(0), "0");
    }

    /// 16 HAUTEURS : les pads jouent le son choisi, et les notes enregistrées gardent leur
    /// hauteur. Demande une sortie audio : `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn sixteen_pitches_play_and_record_the_chosen_pad() {
        let _audio = audio_lock();
        let mut app = App::new(None, egui::Context::default()).unwrap();
        app.set_source(6, "basse".into(), vec![0.5; 4000], 44_100);
        app.selected = 6;
        app.set_sixteen_levels(true);
        app.set_sixteen_pitches(true);
        assert_eq!(app.sixteen_levels, None);
        assert_eq!(app.pad_target(3), (6, app.default_velocity, 3));
        app.set_pitch_octave(-1);
        app.set_full_level(true);
        assert_eq!(app.pad_target(3), (6, 127, -9));
        assert_eq!(app.pitch_keys.target(midi::FIRST_NOTE), Some((6, -12)));
        // Un accord enregistré : trois notes sur la ligne du son.
        app.quantize = Quantize::Sixteenth;
        let before = app.seq().notes_in(6, 0, 24).count();
        for pad in [0, 4, 7] {
            let target = app.pad_target(pad);
            app.record_note(target, 0, 2, true);
        }
        let pitches: Vec<i8> = app.seq().notes_in(6, 0, 24).map(|n| n.pitch).collect();
        assert_eq!(before, 0);
        assert_eq!(pitches, vec![-12, -8, -5]);
        app.set_sixteen_pitches(false);
        assert_eq!(app.pad_target(3), (3, 127, 0));
        assert_eq!(app.pitch_keys.target(midi::FIRST_NOTE), Some((0, 0)));
    }

    /// Aller-retour complet d'un projet. Demande une sortie audio : `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn project_save_and_open_restore_everything() {
        let _audio = audio_lock();
        let mut app = App::new(None, egui::Context::default()).unwrap();
        let dir = std::env::temp_dir().join("mpc-sampler-proj-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Un son sans fichier (comme un enregistrement) sur le pad 7.
        app.set_source(6, "enregistrement".into(), vec![0.5; 4000], 44_100);
        app.pads[6].start = 100;
        app.pads[6].end = 3000;
        app.pads[6].params.cutoff_hz = 1234.0;
        app.selected = 0;
        app.chop(vec![0, 5000]);
        let mut s = Sequence::empty(16);
        s.name = "Refrain".into();
        s.add(Note {
            tick: 1000,
            pad: 6,
            velocity: 77,
            pitch: 0,
        });
        app.sequences.push(s);
        app.song = vec![SongStep {
            sequence: 1,
            repeats: 3,
        }];
        app.song_mode = true;
        app.bpm = 101.0;
        // Un son chargé depuis un fichier hors du dossier du projet, sur le pad 4.
        let outside = std::env::temp_dir().join("mpc-sampler-proj-test-ext");
        let _ = std::fs::remove_dir_all(&outside);
        std::fs::create_dir_all(&outside).unwrap();
        let ext = outside.join("caisse.wav");
        sample::write_wav_mono(&ext, &vec![0.25; 3000], 44_100).unwrap();
        app.load_file(3, &ext);
        assert_eq!(app.pads[3].path.as_deref(), Some(ext.as_path()));
        let path = dir.join("essai.mpcproj");
        // L'enregistrement, le son externe et les sons du kit de démo sont tous copiés.
        let copied = app.write_project(&path).unwrap();
        assert!(copied >= 2, "{copied}");
        let files = || dir.join("essai_sons").read_dir().unwrap().count();
        assert_eq!(files(), copied);
        assert!(dir.join("essai_sons").join("pad04-caisse.wav").exists());
        // Deuxième sauvegarde (comme la sauvegarde automatique) : rien de plus.
        assert_eq!(app.write_project(&path).unwrap(), copied);
        assert_eq!(files(), copied);
        // Le fichier d'origine disparaît : le projet reste complet.
        std::fs::remove_dir_all(&outside).unwrap();

        let mut other = App::new(None, egui::Context::default()).unwrap();
        other.open_project(&path);
        assert!(
            other.status.starts_with("Projet ouvert :"),
            "{}",
            other.status
        );
        assert_eq!(other.bpm, 101.0);
        assert_eq!(other.sequences.len(), 2);
        assert_eq!(other.sequences[1].name, "Refrain");
        assert_eq!(other.sequences[1].bars, 16);
        assert_eq!(other.order, vec![1, 1, 1]);
        assert_eq!(other.pads[6].name, "enregistrement");
        assert_eq!((other.pads[6].start, other.pads[6].end), (100, 3000));
        assert_eq!(other.pads[6].params.cutoff_hz, 1234.0);
        // Le son externe est relu depuis la copie du projet.
        assert!(other.pads[3]
            .full
            .as_ref()
            .is_some_and(|f| !f.data.is_empty()));
        assert!(other.pads[3]
            .path
            .as_ref()
            .unwrap()
            .starts_with(dir.join("essai_sons")));
        // Les deux tranches du pad 1 partagent le même fichier.
        assert_eq!(other.pads[0].path, other.pads[1].path);
        assert!(Arc::ptr_eq(
            other.pads[0].source.as_ref().unwrap(),
            other.pads[1].source.as_ref().unwrap()
        ));
    }
}

/// Ligne « Fondu … » de l'onglet de mixage : curseur logarithmique 0–5 s et bouton « 0 ».
fn fade_row(ui: &mut egui::Ui, label: &str, ms: &mut f32, hover: &str) {
    ui.label(label);
    ui.horizontal(|ui| {
        ui.add(
            egui::Slider::new(ms, 0.0..=crate::engine::FADE_MAX_MS)
                .logarithmic(true)
                .smallest_positive(1.0)
                .custom_formatter(|v, _| {
                    if v < 0.5 {
                        "aucun".into()
                    } else if v < 1000.0 {
                        format!("{v:.0} ms")
                    } else {
                        format!("{:.2} s", v / 1000.0)
                    }
                }),
        )
        .on_hover_text(hover);
        if ui.small_button("0").on_hover_text("Pas de fondu").clicked() {
            *ms = 0.0;
        }
    });
}

/// Bouton « Boucle » à LED, entre « Écouter » et « Stop » : la LED et le bouton s'allument
/// (vert, comme la lumière de PLAY) quand la boucle est active.
fn loop_button(ui: &mut egui::Ui, on: bool) -> egui::Response {
    let green = Color32::from_rgb(90, 230, 110);
    let mut text = egui::RichText::new("   Boucle");
    let mut button = egui::Button::new(if on {
        text = text.strong().color(Color32::from_rgb(20, 40, 24));
        text
    } else {
        text
    });
    if on {
        button = button
            .fill(green)
            .stroke(egui::Stroke::new(1.0, Color32::from_rgb(170, 255, 185)));
    }
    let resp = ui.add(button);
    let painter = ui.painter();
    let c = egui::pos2(resp.rect.left() + 12.0, resp.rect.center().y);
    if on {
        // Halo autour du bouton et LED blanche-verte au centre.
        painter.rect_stroke(
            resp.rect.expand(2.0),
            CornerRadius::same(4),
            egui::Stroke::new(3.0, green.gamma_multiply(0.35)),
            egui::StrokeKind::Outside,
        );
        painter.circle_filled(c, 5.0, Color32::from_rgb(230, 255, 235));
        painter.circle_stroke(
            c,
            5.0,
            egui::Stroke::new(1.0, Color32::from_rgb(30, 110, 50)),
        );
    } else {
        painter.circle_filled(c, 5.0, Color32::from_rgb(30, 60, 35));
        painter.circle_stroke(c, 5.0, egui::Stroke::new(1.0, Color32::from_gray(90)));
    }
    resp
}

/// Choix de la méthode d'étirement (« Tempo du son »).
fn stretch_method_combo(ui: &mut egui::Ui, method: &mut stretch::Methode) {
    ui.label("méthode");
    egui::ComboBox::from_id_salt("stretch_method")
        .selected_text(method.label())
        .show_ui(ui, |ui| {
            for m in stretch::Methode::ALL {
                ui.selectable_value(method, m, m.label())
                    .on_hover_text(m.help());
            }
        })
        .response
        .on_hover_text(format!("Méthode d'étirement : {}", method.help()));
}
