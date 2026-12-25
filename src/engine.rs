//! Moteur temps réel : 16 pads, 16 voix de polyphonie, transport du séquenceur.
//!
//! Le thread audio possède l'[`Engine`] et appelle [`Engine::process`]. Les autres threads
//! (interface, ligne de commande) lui parlent par une file sans verrou ([`rtrb`]) via un
//! [`Controller`], pour ne jamais bloquer le son.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use crate::fx::{Delay, DelayDivision, Eq, EqParams, FilterType, Reverb, Svf};
use crate::machine::Machine;
use crate::sample::Sample;
use crate::sequencer::{
    samples_per_tick, Event, Pattern, Sequence, NUM_PADS, SWING_MAX, SWING_MIN,
};

/// Polyphonie de la MPC60 (machine par défaut).
pub const MAX_VOICES: usize = 16;

/// Fondu le plus long proposé, en millisecondes.
pub const FADE_MAX_MS: f32 = 5_000.0;

/// Durée du mini-fondu qui éteint une voix coupée (vol de voix, son en boucle relancé, STOP)
/// pour éviter le clic.
const CHOKE_MS: u32 = 5;

/// Réglages de mixage d'un pad.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PadParams {
    /// Gain d'entrée en dB (0 à +24), appliqué au son avant l'égaliseur et le filtre : remonte
    /// un sample enregistré trop faiblement (source de mauvaise qualité).
    pub gain_db: f32,
    /// 0 à 2 (1 = niveau d'origine).
    pub volume: f32,
    /// -1 (gauche) à 1 (droite).
    pub pan: f32,
    pub filter: FilterType,
    pub cutoff_hz: f32,
    /// 0 à 1.
    pub resonance: f32,
    /// Envois vers la réverbération et le delay, 0 à 1.
    pub reverb_send: f32,
    pub delay_send: f32,
    /// Accord en demi-tons (-24 à +24). Comme sur les machines d'origine, le son est relu plus
    /// vite ou plus lentement : il change aussi de durée.
    pub tune: f32,
    /// Réglette de vitesse façon platine (« pitch ») en pour cent, de −8 à +8 : le son tourne
    /// plus vite ou plus lentement, sa hauteur et sa durée changent ensemble. S'ajoute à
    /// l'accord et s'entend tout de suite sur un son en cours de lecture.
    pub pitch_pct: f32,
    /// Fondu d'entrée en millisecondes (0 = attaque d'origine).
    pub fade_in_ms: f32,
    /// Fondu de sortie en millisecondes : le son s'éteint en douceur avant la fin de sa zone
    /// (et, pour un son en boucle, après STOP). 0 = coupure d'origine.
    pub fade_out_ms: f32,
    /// Égaliseur 4 bandes, appliqué avant le filtre.
    pub eq: EqParams,
}

impl Default for PadParams {
    fn default() -> Self {
        Self {
            gain_db: 0.0,
            volume: 1.0,
            pan: 0.0,
            filter: FilterType::Off,
            cutoff_hz: 2_000.0,
            resonance: 0.2,
            reverb_send: 0.0,
            delay_send: 0.0,
            tune: 0.0,
            pitch_pct: 0.0,
            fade_in_ms: 0.0,
            fade_out_ms: 0.0,
            eq: EqParams::default(),
        }
    }
}

/// Nombre de vu-mètres : un par pad, plus master gauche et droite.
pub const METERS: usize = NUM_PADS + 2;

/// Réglages des effets globaux.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct FxParams {
    pub reverb_size: f32,
    pub reverb_damp: f32,
    /// Niveau de retour de la réverbération, 0 à 1.
    pub reverb_level: f32,
    pub delay_division: DelayDivision,
    pub delay_feedback: f32,
    pub delay_level: f32,
    /// Volume général (fader MASTER de la table de mixage), 0 à 2 (1 = 0 dB).
    pub master: f32,
}

impl Default for FxParams {
    fn default() -> Self {
        Self {
            reverb_size: 0.6,
            reverb_damp: 0.5,
            reverb_level: 0.8,
            delay_division: DelayDivision::DottedEighth,
            delay_feedback: 0.35,
            delay_level: 0.6,
            master: 1.0,
        }
    }
}

/// Touches qui peuvent tenir un Note Repeat : les 128 notes MIDI, puis les 16 pads de l'écran.
pub const REPEAT_SLOTS: usize = MIDI_SLOTS + NUM_PADS;
/// Premier emplacement des pads de l'écran (les notes MIDI occupent 0 à 127).
pub const MIDI_SLOTS: usize = 128;
/// Coups enregistrés d'avance qu'on peut retenir en même temps (accords compris).
const MAX_SKIPS: usize = 64;

/// Un Note Repeat tenu (vélocité 0 = aucun).
#[derive(Clone, Copy, Default)]
struct Repeat {
    pad: usize,
    velocity: u8,
    pitch: i8,
}

pub enum Command {
    SetPadParams {
        pad: usize,
        params: PadParams,
    },
    SetFx(FxParams),
    /// `pitch` : hauteur du coup en demi-tons, ajoutée à l'accord du pad.
    Trigger {
        pad: usize,
        velocity: u8,
        pitch: i8,
    },
    SetSample {
        pad: usize,
        sample: Arc<Sample>,
    },
    SetPattern(Box<Pattern>),
    /// Séquences à enchaîner (mode Song) ; une seule = boucle simple.
    SetArrangement(Box<Vec<Sequence>>),
    /// Note Repeat : vélocité > 0 = le pad se répète, 0 = arrêt. `slot` désigne la touche tenue
    /// (voir [`REPEAT_SLOTS`]) : plusieurs touches peuvent répéter le même pad à des hauteurs
    /// différentes.
    NoteRepeat {
        slot: usize,
        pad: usize,
        velocity: u8,
        pitch: i8,
    },
    /// Arrête tous les Note Repeat en cours.
    StopRepeats,
    /// Intervalle du Note Repeat en ticks (ex. 24 = double-croche).
    SetRepeatRate(u32),
    /// Ne pas rejouer la note (pad, tick, hauteur) au prochain passage : elle vient d'être jouée en direct.
    SkipOnce {
        pad: usize,
        tick: u32,
        pitch: i8,
    },
    /// Coupe (ou rétablit) une piste : le séquenceur ne joue plus ses notes.
    SetMute {
        pad: usize,
        muted: bool,
    },
    SetTempo(f32),
    SetSwing(f32),
    /// Polyphonie et horloge d'une autre machine (la couleur, elle, est appliquée aux sons).
    SetMachine(Machine),
    Play,
    /// Arrête la lecture sans revenir au début : `Play` repart du même endroit.
    Pause,
    Stop,
    /// Écoute d'un son hors pads (stems d'un morceau…), sans effets ; `None` l'arrête.
    Preview(Option<Arc<Sample>>),
    /// Coupe les sons d'un pad (bouton STOP de l'écoute du sample), avec un mini-fondu anti-clic.
    StopPad(usize),
}

/// Côté contrôle : envoie des commandes au moteur.
pub struct Controller {
    tx: rtrb::Producer<Command>,
}

impl Controller {
    /// Envoie une commande. Renvoie `false` si la file est pleine (commande ignorée).
    pub fn send(&mut self, cmd: Command) -> bool {
        self.tx.push(cmd).is_ok()
    }
}

/// Un coup joué par le Note Repeat, signalé à l'interface pour l'enregistrement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RepeatHit {
    pub pad: usize,
    pub velocity: u8,
    pub pitch: i8,
    pub tick: u32,
    pub section: u32,
}

struct Voice {
    pad: usize,
    sample: Arc<Sample>,
    pos: usize,
    /// Partie fractionnaire de la position de lecture.
    frac: f64,
    /// Pas de lecture : 1 = hauteur d'origine, 2 = une octave plus haut.
    step: f64,
    /// Hauteur du coup en demi-tons, ajoutée à l'accord du pad.
    pitch: i8,
    gain: f32,
    age: u64,
    /// Images de sortie déjà jouées (pour le fondu d'entrée).
    played: u32,
    /// Extinction en cours : (images restantes, durée totale).
    release: Option<(u32, u32)>,
}

impl Voice {
    fn releasing(&self) -> bool {
        self.release.is_some()
    }

    /// Lance l'extinction de la voix sur `frames` images (garde la plus courte si déjà lancée).
    fn release(&mut self, frames: u32) {
        let frames = frames.max(1);
        match self.release {
            Some((left, _)) if left <= frames => {}
            _ => self.release = Some((frames, frames)),
        }
    }
}

/// Gain d'entrée le plus fort proposé, en dB.
pub const GAIN_MAX_DB: f32 = 24.0;

/// Crête visée par « Auto » (normalisation), en dBFS : un peu de marge sous 0 dB.
pub const NORMALIZE_TARGET_DB: f32 = -1.0;

impl PadParams {
    /// Gain d'entrée en facteur linéaire (1 = inchangé).
    pub fn input_gain(&self) -> f32 {
        if self.gain_db.abs() < 1e-3 {
            1.0
        } else {
            10f32.powf(self.gain_db.clamp(0.0, GAIN_MAX_DB) / 20.0)
        }
    }
}

/// Gain d'entrée (dB, 0 à [`GAIN_MAX_DB`]) qui amène la crête de `data` à
/// [`NORMALIZE_TARGET_DB`]. Un son déjà assez fort ou silencieux donne 0.
pub fn normalize_gain_db(data: &[f32]) -> f32 {
    let peak = data.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
    if peak < 1e-6 {
        return 0.0;
    }
    let db = NORMALIZE_TARGET_DB - 20.0 * peak.log10();
    // Arrondi au dixième de dB vers le bas : on ne dépasse jamais la cible.
    ((db * 10.0).floor() / 10.0).clamp(0.0, GAIN_MAX_DB)
}

fn ms_to_frames(ms: f32, sample_rate: u32) -> u32 {
    (ms.clamp(0.0, FADE_MAX_MS) * sample_rate as f32 / 1000.0) as u32
}

/// Rapport de vitesse de lecture pour un accord en demi-tons.
pub fn tune_ratio(semitones: f32) -> f64 {
    2f64.powf(semitones.clamp(-24.0, 24.0) as f64 / 12.0)
}

/// Écart le plus grand de la réglette de vitesse, en pour cent (comme une platine Technics MK2).
pub const PITCH_RANGE_PCT: f32 = 8.0;

/// Rapport de vitesse de la réglette seule : +8 % → 1,08.
pub fn pitch_ratio(pct: f32) -> f64 {
    1.0 + pct.clamp(-PITCH_RANGE_PCT, PITCH_RANGE_PCT) as f64 / 100.0
}

/// Vitesse de lecture d'un pad : accord et réglette de vitesse réunis.
pub fn speed_ratio(params: &PadParams) -> f64 {
    tune_ratio(params.tune) * pitch_ratio(params.pitch_pct)
}

/// Rapport de vitesse d'un coup joué `pitch` demi-tons au-dessus de l'accord du pad.
pub fn note_ratio(pitch: i8) -> f64 {
    2f64.powf(pitch as f64 / 12.0)
}

pub struct Engine {
    sample_rate: u32,
    rx: Vec<rtrb::Consumer<Command>>,
    pads: [Option<Arc<Sample>>; NUM_PADS],
    voices: Vec<Voice>,
    voice_counter: u64,
    sections: Vec<Sequence>,
    section_events: Vec<Vec<Event>>,
    section: usize,
    next_event: usize,
    section_pos: Arc<AtomicU32>,
    /// Position de lecture de chaque pad (index d'échantillon + 1 ; 0 = silencieux),
    /// pour la tête de lecture de la forme d'onde.
    pad_pos: Arc<[AtomicU32; NUM_PADS]>,
    repeats: [Repeat; REPEAT_SLOTS],
    repeat_rate: u32,
    /// Notes tout juste enregistrées (pad, tick, hauteur) déjà entendues en direct : à ne pas
    /// rejouer dans ce tour.
    skip_once: Vec<(usize, u32, i8)>,
    /// Pistes coupées : leurs notes de séquence sont ignorées (le jeu en direct reste audible).
    muted: [bool; NUM_PADS],
    free_tick: u32,
    midi_tx: Option<rtrb::Producer<(usize, u8)>>,
    rec_tx: Option<rtrb::Producer<RepeatHit>>,
    bpm: f32,
    swing: f32,
    machine: Machine,
    playing: bool,
    tick: u32,
    tick_frac: f64,
    tick_pending: bool,
    /// En pause : la position reste affichée.
    paused: bool,
    position: Arc<AtomicU32>,
    pad_params: [PadParams; NUM_PADS],
    filters: [Svf; NUM_PADS],
    eqs: [Eq; NUM_PADS],
    fx: FxParams,
    reverb: Reverb,
    delay: Delay,
    pub master_gain: f32,
    /// Crêtes depuis la dernière lecture : une par pad (après fader), puis master gauche et
    /// droite. Bits d'un `f32` positif, que l'interface lit et remet à zéro (vu-mètres).
    meters: Arc<[AtomicU32; METERS]>,
    /// Son en écoute ([`Command::Preview`]) et position de lecture.
    preview: Option<(Arc<Sample>, usize)>,
}

impl Engine {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate,
            rx: Vec::new(),
            pads: Default::default(),
            // Capacité de la machine la plus polyphonique : pas d'allocation dans le thread audio.
            voices: Vec::with_capacity(2 * Machine::Mpc3000.voices()),
            voice_counter: 0,
            sections: vec![Sequence::empty(1)],
            section_events: vec![Vec::new()],
            section: 0,
            next_event: 0,
            section_pos: Arc::new(AtomicU32::new(0)),
            pad_pos: Arc::new(std::array::from_fn(|_| AtomicU32::new(0))),
            repeats: [Repeat::default(); REPEAT_SLOTS],
            repeat_rate: 24,
            skip_once: Vec::with_capacity(MAX_SKIPS),
            muted: [false; NUM_PADS],
            free_tick: 0,
            midi_tx: None,
            rec_tx: None,
            bpm: 90.0,
            swing: 50.0,
            machine: Machine::default(),
            playing: false,
            tick: 0,
            tick_frac: 0.0,
            tick_pending: true,
            paused: false,
            position: Arc::new(AtomicU32::new(u32::MAX)),
            pad_params: [PadParams::default(); NUM_PADS],
            filters: [Svf::default(); NUM_PADS],
            eqs: [Eq::default(); NUM_PADS],
            fx: FxParams::default(),
            reverb: Reverb::new(sample_rate),
            delay: Delay::new(sample_rate),
            master_gain: 0.7,
            meters: Arc::new(std::array::from_fn(|_| AtomicU32::new(0))),
            preview: None,
        }
    }

    /// Crée une file de commandes et renvoie le [`Controller`] associé. On peut en créer
    /// plusieurs (interface, chaque entrée MIDI…), mais avant de confier le moteur au thread audio.
    pub fn controller(&mut self) -> Controller {
        let (tx, rx) = rtrb::RingBuffer::new(256);
        self.rx.push(rx);
        Controller { tx }
    }

    /// Position de lecture partagée, en ticks (`u32::MAX` à l'arrêt, figée en pause), pour afficher la tête de lecture.
    pub fn position_handle(&self) -> Arc<AtomicU32> {
        self.position.clone()
    }

    /// Position de lecture de chaque pad (index d'échantillon + 1, 0 = silencieux).
    pub fn pad_positions(&self) -> Arc<[AtomicU32; NUM_PADS]> {
        self.pad_pos.clone()
    }

    /// Crêtes pour les vu-mètres de la table de mixage : [`NUM_PADS`] pistes puis master G et D.
    /// Chaque valeur (bits d'un `f32`) est la plus forte depuis la dernière remise à zéro.
    pub fn meters(&self) -> Arc<[AtomicU32; METERS]> {
        self.meters.clone()
    }

    /// Index de la séquence en cours dans l'enchaînement (mode Song).
    pub fn section_handle(&self) -> Arc<AtomicU32> {
        self.section_pos.clone()
    }

    /// File des coups joués (pad, vélocité), pour la sortie MIDI.
    pub fn midi_output(&mut self) -> rtrb::Consumer<(usize, u8)> {
        let (tx, rx) = rtrb::RingBuffer::new(1024);
        self.midi_tx = Some(tx);
        rx
    }

    /// File des coups du Note Repeat, pour les enregistrer dans la séquence.
    pub fn repeat_output(&mut self) -> rtrb::Consumer<RepeatHit> {
        let (tx, rx) = rtrb::RingBuffer::new(1024);
        self.rec_tx = Some(tx);
        rx
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn set_sample(&mut self, pad: usize, sample: Arc<Sample>) {
        if pad < NUM_PADS {
            self.pads[pad] = Some(sample);
        }
    }

    pub fn set_pattern(&mut self, pattern: Pattern) {
        self.set_arrangement(vec![pattern]);
    }

    /// Joue ces séquences l'une après l'autre, en boucle.
    pub fn set_arrangement(&mut self, mut sections: Vec<Sequence>) {
        if sections.is_empty() {
            sections.push(Sequence::empty(1));
        }
        self.sections = sections;
        if self.section >= self.sections.len() {
            self.section = 0;
            self.tick = 0;
            self.tick_pending = true;
        }
        if self.tick >= self.sections[self.section].length_ticks() {
            self.tick = 0;
            self.tick_pending = true;
        }
        self.rebuild_events();
    }

    /// Durée totale de l'enchaînement en ticks.
    pub fn arrangement_ticks(&self) -> u64 {
        self.sections.iter().map(|s| s.length_ticks() as u64).sum()
    }

    pub fn set_pad_params(&mut self, pad: usize, params: PadParams) {
        if pad < NUM_PADS {
            self.pad_params[pad] = params;
            self.filters[pad].set(
                params.filter,
                params.cutoff_hz,
                params.resonance,
                self.sample_rate,
            );
            self.eqs[pad].set(&params.eq, self.sample_rate);
            // Comme sur une platine, la vitesse change pendant que le son tourne.
            let step = speed_ratio(&params);
            for v in self.voices.iter_mut().filter(|v| v.pad == pad) {
                v.step = step * note_ratio(v.pitch);
            }
        }
    }

    pub fn set_fx(&mut self, fx: FxParams) {
        self.fx = fx;
    }

    /// Coupe ou rétablit une piste du séquenceur.
    pub fn set_mute(&mut self, pad: usize, muted: bool) {
        if pad < NUM_PADS {
            self.muted[pad] = muted;
        }
    }

    pub fn set_tempo(&mut self, bpm: f32) {
        self.bpm = bpm.clamp(30.0, 300.0);
    }

    pub fn set_swing(&mut self, swing: f32) {
        self.swing = self
            .machine
            .clock()
            .snap_swing(swing.clamp(SWING_MIN, SWING_MAX));
        self.rebuild_events();
    }

    /// Adopte la polyphonie et l'horloge (résolution, valeurs de swing) d'une machine.
    pub fn set_machine(&mut self, machine: Machine) {
        self.machine = machine;
        let max = machine.voices();
        if self.voices.len() > max {
            // On garde les voix les plus récentes.
            self.voices
                .sort_unstable_by_key(|v| std::cmp::Reverse(v.age));
            self.voices.truncate(max);
        }
        self.swing = machine.clock().snap_swing(self.swing);
        self.rebuild_events();
    }

    pub fn machine(&self) -> Machine {
        self.machine
    }

    pub fn play(&mut self) {
        if !self.playing {
            self.tick_frac = 0.0;
            self.tick_pending = true;
        }
        self.playing = true;
        self.paused = false;
    }

    /// Fige la position : les notes déjà lancées finissent de sonner.
    pub fn pause(&mut self) {
        self.paused = self.playing || self.paused;
        self.playing = false;
    }

    /// Éteint en quelques millisecondes toutes les voix d'un pad (le séquenceur continue).
    pub fn stop_pad(&mut self, pad: usize) {
        let choke = ms_to_frames(CHOKE_MS as f32, self.sample_rate);
        for v in self.voices.iter_mut().filter(|v| v.pad == pad) {
            v.release(choke);
        }
    }

    pub fn stop(&mut self) {
        self.playing = false;
        self.paused = false;
        self.section = 0;
        // Les sons en boucle s'éteignent avec leur fondu de sortie (au moins un mini-fondu).
        let choke = ms_to_frames(CHOKE_MS as f32, self.sample_rate);
        for v in self.voices.iter_mut().filter(|v| v.sample.looping) {
            let fade = ms_to_frames(self.pad_params[v.pad].fade_out_ms, self.sample_rate);
            v.release(fade.max(choke));
        }
        self.tick = 0;
        self.tick_frac = 0.0;
        self.tick_pending = true;
        self.next_event = 0;
        self.skip_once.clear();
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// Déclenche un pad (vélocité 1..=127) à sa hauteur.
    pub fn trigger(&mut self, pad: usize, velocity: u8) {
        self.trigger_pitched(pad, velocity, 0);
    }

    /// Déclenche un pad `pitch` demi-tons au-dessus (ou au-dessous) de son accord.
    pub fn trigger_pitched(&mut self, pad: usize, velocity: u8, pitch: i8) {
        if pad < NUM_PADS {
            if let Some(tx) = self.midi_tx.as_mut() {
                let _ = tx.push((pad, velocity));
            }
        }
        let Some(sample) = self.pads.get(pad).and_then(|s| s.clone()) else {
            return;
        };
        let gain = velocity.min(127) as f32 / 127.0;
        self.voice_counter += 1;
        let voice = Voice {
            pad,
            pos: sample.start,
            frac: 0.0,
            step: self.pad_params.get(pad).map_or(1.0, speed_ratio) * note_ratio(pitch),
            pitch,
            sample,
            gain,
            age: self.voice_counter,
            played: 0,
            release: None,
        };
        let choke = ms_to_frames(CHOKE_MS as f32, self.sample_rate);
        if voice.sample.looping {
            // Un son en boucle ne se superpose pas à lui-même : le nouveau coup remplace l'ancien
            // (qui s'éteint en quelques millisecondes, sans clic).
            for v in self.voices.iter_mut().filter(|v| v.pad == pad) {
                v.release(choke);
            }
        }
        let max = self.machine.voices();
        if self.voices.iter().filter(|v| !v.releasing()).count() >= max {
            // Vol de voix : la plus ancienne s'éteint en quelques millisecondes.
            if let Some(oldest) = self
                .voices
                .iter_mut()
                .filter(|v| !v.releasing())
                .min_by_key(|v| v.age)
            {
                oldest.release(choke);
            }
        }
        if self.voices.len() < 2 * max {
            self.voices.push(voice);
        } else if let Some(oldest) = self.voices.iter_mut().min_by_key(|v| v.age) {
            *oldest = voice; // trop de voix en extinction : on remplace la plus ancienne
        }
    }

    fn rebuild_events(&mut self) {
        let clock = self.machine.clock();
        self.section_events = self
            .sections
            .iter()
            .map(|s| s.events_on_clock(self.swing, &clock))
            .collect();
        let ev = &self.section_events[self.section];
        self.next_event = if self.tick_pending {
            ev.partition_point(|e| e.tick < self.tick)
        } else {
            ev.partition_point(|e| e.tick <= self.tick)
        };
    }

    fn drain_commands(&mut self) {
        let mut queues = std::mem::take(&mut self.rx);
        for rx in queues.iter_mut() {
            while let Ok(cmd) = rx.pop() {
                match cmd {
                    Command::Trigger {
                        pad,
                        velocity,
                        pitch,
                    } => self.trigger_pitched(pad, velocity, pitch),
                    Command::SetSample { pad, sample } => self.set_sample(pad, sample),
                    Command::SetPadParams { pad, params } => self.set_pad_params(pad, params),
                    Command::SetFx(fx) => self.set_fx(fx),
                    Command::SetPattern(p) => self.set_pattern(*p),
                    Command::SetArrangement(a) => self.set_arrangement(*a),
                    Command::NoteRepeat {
                        slot,
                        pad,
                        velocity,
                        pitch,
                    } => {
                        if slot < REPEAT_SLOTS && pad < NUM_PADS {
                            self.repeats[slot] = Repeat {
                                pad,
                                velocity,
                                pitch,
                            };
                        }
                    }
                    Command::StopRepeats => self.repeats = [Repeat::default(); REPEAT_SLOTS],
                    Command::SetRepeatRate(r) => self.repeat_rate = r.max(1),
                    Command::SkipOnce { pad, tick, pitch } => {
                        // Pas d'allocation dans le thread audio : la liste a une taille fixe.
                        let skip = (pad, tick, pitch);
                        if !self.skip_once.contains(&skip) {
                            if self.skip_once.len() == MAX_SKIPS {
                                self.skip_once.remove(0);
                            }
                            self.skip_once.push(skip);
                        }
                    }
                    Command::SetMute { pad, muted } => self.set_mute(pad, muted),
                    Command::SetTempo(b) => self.set_tempo(b),
                    Command::SetSwing(s) => self.set_swing(s),
                    Command::SetMachine(m) => self.set_machine(m),
                    Command::Play => self.play(),
                    Command::Pause => self.pause(),
                    Command::Stop => self.stop(),
                    Command::StopPad(pad) => self.stop_pad(pad),
                    Command::Preview(p) => self.preview = p.map(|s| (s.clone(), s.start)),
                }
            }
        }
        self.rx = queues;
    }

    /// Remplit `out` (entrelacé, `channels` canaux) avec le mix des voix.
    pub fn process(&mut self, out: &mut [f32], channels: usize) {
        self.drain_commands();
        let channels = channels.max(1);
        let spt = samples_per_tick(self.sample_rate, self.bpm);
        let delay_samples = (self.fx.delay_division.beats() as f64 * 60.0 / self.bpm as f64
            * self.sample_rate as f64) as usize;
        let mut peaks = [0.0f32; METERS];
        for frame in out.chunks_mut(channels) {
            if self.tick_pending {
                self.tick_pending = false;
                if self.playing {
                    while let Some(&e) = self.section_events[self.section].get(self.next_event) {
                        if e.tick != self.tick {
                            break;
                        }
                        let skip = (e.pad, e.tick, e.pitch);
                        if let Some(i) = self.skip_once.iter().position(|&s| s == skip) {
                            self.skip_once.swap_remove(i);
                        } else if !self.muted[e.pad] {
                            self.trigger_pitched(e.pad, e.velocity, e.pitch);
                        }
                        self.next_event += 1;
                    }
                }
                let clock = if self.playing {
                    self.tick
                } else {
                    self.free_tick
                };
                if clock % self.repeat_rate == 0 {
                    for slot in 0..REPEAT_SLOTS {
                        let Repeat {
                            pad,
                            velocity,
                            pitch,
                        } = self.repeats[slot];
                        // Deux touches qui répètent le même son à la même hauteur : un seul coup.
                        let doubled = self.repeats[..slot]
                            .iter()
                            .any(|r| r.velocity > 0 && r.pad == pad && r.pitch == pitch);
                        if velocity > 0 && !doubled {
                            self.trigger_pitched(pad, velocity, pitch);
                            if let Some(tx) = self.rec_tx.as_mut() {
                                let hit = RepeatHit {
                                    pad,
                                    velocity,
                                    pitch,
                                    tick: self.tick,
                                    section: self.section as u32,
                                };
                                let _ = tx.push(hit);
                            }
                        }
                    }
                }
            }
            self.tick_frac += 1.0;
            if self.tick_frac >= spt {
                self.tick_frac -= spt;
                self.tick_pending = true;
                self.free_tick = self.free_tick.wrapping_add(1);
                if self.playing {
                    self.tick += 1;
                    if self.tick >= self.sections[self.section].length_ticks() {
                        self.tick = 0;
                        self.section = (self.section + 1) % self.sections.len();
                        self.next_event = 0;
                    }
                }
            }
            let mut bus = [0.0f32; NUM_PADS];
            let interpolate = self.machine.interpolates();
            for v in self.voices.iter_mut() {
                let s = &v.sample;
                // Micro-fondus (1 ms) aux bords d'une zone coupée, pour éviter les clics.
                let env = if s.looping {
                    1.0
                } else {
                    let fade = (self.sample_rate / 1000).max(1) as f32;
                    let from_start = if s.start > 0 {
                        (v.pos - s.start) as f32 / fade
                    } else {
                        1.0
                    };
                    let to_end = if s.end < s.data.len() {
                        (s.end - v.pos) as f32 / fade
                    } else {
                        1.0
                    };
                    from_start.min(to_end).min(1.0)
                };
                // Fondus réglés sur le pad, comptés en temps de sortie (l'accord n'y change rien).
                let pp = &self.pad_params[v.pad];
                let fade_in = ms_to_frames(pp.fade_in_ms, self.sample_rate);
                let fade_out = ms_to_frames(pp.fade_out_ms, self.sample_rate);
                let mut env = env;
                if fade_in > 0 && v.played < fade_in {
                    env *= v.played as f32 / fade_in as f32;
                }
                if fade_out > 0 && !s.looping {
                    let left = (s.end - v.pos) as f64 / v.step;
                    env *= ((left / fade_out as f64) as f32).min(1.0);
                }
                if let Some((left, total)) = v.release {
                    env *= left as f32 / total as f32;
                }
                let x = if !interpolate || v.frac == 0.0 {
                    // SP-1200 : on relit l'échantillon tel quel (« drop-sample »), d'où le grain
                    // et le repliement quand le son est accordé.
                    s.data[v.pos]
                } else {
                    // MPC60 / MPC3000 : interpolation linéaire entre deux échantillons.
                    let next = if v.pos + 1 < s.end {
                        s.data[v.pos + 1]
                    } else if s.looping {
                        s.data[s.start]
                    } else {
                        0.0
                    };
                    let t = v.frac as f32;
                    s.data[v.pos] * (1.0 - t) + next * t
                };
                bus[v.pad] += x * v.gain * env;
                v.played = v.played.saturating_add(1);
                if let Some((left, _)) = v.release.as_mut() {
                    *left = left.saturating_sub(1);
                }
                v.frac += v.step;
                let whole = v.frac.floor();
                v.frac -= whole;
                v.pos += whole as usize;
                if v.pos >= s.end && s.looping {
                    let len = s.region_len().max(1);
                    v.pos = s.start + (v.pos - s.start) % len;
                }
            }
            self.voices
                .retain(|v| v.pos < v.sample.end && v.release.is_none_or(|(l, _)| l > 0));
            let (mut l, mut r, mut rev_in, mut del_in) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for (pad, &x) in bus.iter().enumerate() {
                let p = &self.pad_params[pad];
                let x = if x == 0.0 { x } else { x * p.input_gain() };
                let y = self.filters[pad].process(self.eqs[pad].process(x)) * p.volume;
                peaks[pad] = peaks[pad].max(y.abs());
                l += y * (1.0 - p.pan).min(1.0);
                r += y * (1.0 + p.pan).min(1.0);
                rev_in += y * p.reverb_send;
                del_in += y * p.delay_send;
            }
            let fx = self.fx;
            let (rl, rr) = self.reverb.process(rev_in, fx.reverb_size, fx.reverb_damp);
            let (dl, dr) = self.delay.process(del_in, delay_samples, fx.delay_feedback);
            l += rl * fx.reverb_level + dl * fx.delay_level;
            r += rr * fx.reverb_level + dr * fx.delay_level;
            if let Some((s, pos)) = self.preview.as_mut() {
                if *pos < s.end {
                    let x = s.data[*pos];
                    l += x;
                    r += x;
                    *pos += 1;
                }
            }
            let g = self.master_gain * self.fx.master;
            peaks[NUM_PADS] = peaks[NUM_PADS].max((l * g).abs());
            peaks[NUM_PADS + 1] = peaks[NUM_PADS + 1].max((r * g).abs());
            let (yl, yr) = (soft_clip(l * g), soft_clip(r * g));
            match frame.len() {
                1 => frame[0] = 0.5 * (yl + yr),
                _ => {
                    frame[0] = yl;
                    frame[1] = yr;
                    frame[2..].iter_mut().for_each(|s| *s = 0.0);
                }
            }
        }
        for (m, &p) in self.meters.iter().zip(&peaks) {
            if p > 0.0 && p.is_finite() {
                // Bits d'un f32 positif : leur ordre est celui des valeurs.
                m.fetch_max(p.to_bits(), Ordering::Relaxed);
            }
        }
        let pos = if self.playing || self.paused {
            self.tick
        } else {
            u32::MAX
        };
        self.position.store(pos, Ordering::Relaxed);
        self.section_pos
            .store(self.section as u32, Ordering::Relaxed);
        // Tête de lecture : la voix la plus récente de chaque pad.
        let mut newest: [Option<(u64, usize)>; NUM_PADS] = [None; NUM_PADS];
        for v in &self.voices {
            if newest[v.pad].is_none_or(|(age, _)| v.age > age) {
                newest[v.pad] = Some((v.age, v.pos));
            }
        }
        for (slot, n) in self.pad_pos.iter().zip(newest) {
            slot.store(n.map_or(0, |(_, p)| p as u32 + 1), Ordering::Relaxed);
        }
    }

    /// Rend `loops` tours de la boucle en stéréo entrelacé, hors temps réel (export WAV, tests).
    pub fn render_loops(&mut self, loops: u32, tail_seconds: f32) -> Vec<f32> {
        let ticks = self.arrangement_ticks() as f64 * loops as f64;
        let frames = (ticks * samples_per_tick(self.sample_rate, self.bpm)).round() as usize
            + (tail_seconds * self.sample_rate as f32) as usize;
        let mut out = vec![0.0f32; frames * 2];
        self.stop();
        self.play();
        let loop_frames = (ticks * samples_per_tick(self.sample_rate, self.bpm)).round() as usize;
        self.process(&mut out[..loop_frames * 2], 2);
        self.playing = false; // laisse sonner la fin sans relancer la boucle
        self.process(&mut out[loop_frames * 2..], 2);
        out
    }
}

/// Limiteur doux : linéaire jusqu'à 0,8, puis arrondi vers 1,0 sans jamais le dépasser.
pub fn soft_clip(y: f32) -> f32 {
    const KNEE: f32 = 0.8;
    let a = y.abs();
    if a <= KNEE {
        y
    } else {
        y.signum() * (KNEE + (1.0 - KNEE) * ((a - KNEE) / (1.0 - KNEE)).tanh())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sequencer::Note;

    fn click() -> Arc<Sample> {
        Arc::new(Sample::new("click", vec![1.0, 0.0, 0.0, 0.0]))
    }

    fn onsets(buf: &[f32]) -> Vec<usize> {
        buf.chunks(2)
            .enumerate()
            .filter(|(_, f)| f[0] > 0.5)
            .map(|(i, _)| i)
            .collect()
    }

    #[test]
    fn steps_land_on_the_right_samples_with_swing() {
        // 120 BPM à 9600 Hz : 1 tick = 50 échantillons, 1 pas = 1200.
        let mut e = Engine::new(9600);
        e.master_gain = 1.0;
        e.set_sample(0, click());
        e.set_tempo(120.0);
        e.set_swing(66.0);
        e.set_pattern(Pattern::parse("1 xx.x").unwrap());
        let out = e.render_loops(1, 0.0);
        // Pas 0 au tick 0, pas 1 au tick 32 (swing 66 %), pas 3 au tick 48 + 32 = 80.
        assert_eq!(onsets(&out), vec![0, 32 * 50, 80 * 50]);
    }

    #[test]
    fn loop_repeats() {
        let mut e = Engine::new(9600);
        e.master_gain = 1.0;
        e.set_sample(0, click());
        e.set_tempo(120.0);
        e.set_pattern(Pattern::parse("1 x").unwrap());
        let out = e.render_loops(2, 0.0);
        let bar = 4 * 96 * 50;
        assert_eq!(onsets(&out), vec![0, bar]);
    }

    #[test]
    fn pause_resumes_where_it_stopped() {
        // 120 BPM à 9600 Hz : 1 tick = 50 échantillons, 1 pas = 1200.
        let mut e = Engine::new(9600);
        e.master_gain = 1.0;
        e.set_sample(0, click());
        e.set_tempo(120.0);
        e.set_pattern(Pattern::parse("1 x...x").unwrap());
        e.play();
        let mut out = vec![0.0; 2 * 2 * 1200];
        e.process(&mut out, 2); // deux pas : seul le pas 0 sonne
        assert_eq!(onsets(&out), vec![0]);
        e.pause();
        let mut out = vec![0.0; 2 * 3 * 1200];
        e.process(&mut out, 2); // en pause : rien
        assert!(onsets(&out).is_empty());
        e.play();
        let mut out = vec![0.0; 2 * 3 * 1200];
        e.process(&mut out, 2); // reprise au pas 2 : le pas 4 tombe 2 pas plus loin
        assert_eq!(onsets(&out), vec![2 * 1200]);
    }

    #[test]
    fn commands_reach_the_engine() {
        let mut e = Engine::new(9600);
        e.master_gain = 1.0;
        let mut c = e.controller();
        assert!(c.send(Command::SetSample {
            pad: 2,
            sample: click()
        }));
        assert!(c.send(Command::Trigger {
            pad: 2,
            velocity: 127,
            pitch: 0,
        }));
        let mut out = vec![0.0; 8];
        e.process(&mut out, 2);
        assert!(out[0] > 0.9);
        // Une deuxième file (ex. entrée MIDI) fonctionne aussi.
        let mut c2 = e.controller();
        assert!(c2.send(Command::Trigger {
            pad: 2,
            velocity: 127,
            pitch: 0,
        }));
        let mut out = vec![0.0; 8];
        e.process(&mut out, 2);
        assert!(out[0] > 0.9);
    }

    #[test]
    fn preview_plays_outside_the_pads_and_stops() {
        let mut e = Engine::new(1000);
        e.master_gain = 1.0;
        let mut c = e.controller();
        let s = Arc::new(Sample::new("stem", vec![0.5; 4]));
        assert!(c.send(Command::Preview(Some(s))));
        let mut out = vec![0.0; 12];
        e.process(&mut out, 2);
        // 4 échantillons à 0,5 sur les deux canaux, puis le silence.
        assert!(out[..8].iter().all(|&x| (x - soft_clip(0.5)).abs() < 1e-6));
        assert!(out[8..].iter().all(|&x| x == 0.0));
        let s = Arc::new(Sample::new("stem", vec![0.5; 100]));
        assert!(c.send(Command::Preview(Some(s))));
        e.process(&mut out, 2);
        assert!(out[0] > 0.1);
        assert!(c.send(Command::Preview(None)));
        e.process(&mut out, 2);
        assert!(out.iter().all(|&x| x == 0.0));
    }

    #[test]
    fn region_and_loop_playback() {
        let mut e = Engine::new(1000);
        e.master_gain = 1.0;
        let data: Vec<f32> = (0..10).map(|i| i as f32 / 20.0).collect();
        let full = Sample::new("ramp", data);
        e.set_sample(0, Arc::new(full.with_region(2, 5, true)));
        e.trigger(0, 127);
        let mut out = vec![0.0; 8];
        e.process(&mut out, 1);
        let idx: Vec<i32> = out.iter().map(|x| (x * 20.0).round() as i32).collect();
        assert_eq!(idx, vec![2, 3, 4, 2, 3, 4, 2, 3]);
        // Un nouveau coup remplace la boucle en cours au lieu de s'y ajouter
        // (l'ancienne s'éteint en 5 ms).
        e.trigger(0, 127);
        assert_eq!(e.voices.iter().filter(|v| !v.releasing()).count(), 1);
        // L'arrêt du transport coupe les boucles, après un mini-fondu.
        e.stop();
        e.process(&mut out, 1);
        assert!(e.voices.is_empty());
    }

    #[test]
    fn soft_clip_never_exceeds_full_scale() {
        assert_eq!(soft_clip(0.5), 0.5);
        assert!(soft_clip(3.0) <= 1.0 && soft_clip(3.0) > 0.99);
        assert!(soft_clip(-3.0) >= -1.0);
        assert!(soft_clip(0.9) < 0.9);
    }

    #[test]
    fn song_mode_chains_sequences() {
        let mut e = Engine::new(9600);
        e.master_gain = 1.0;
        e.set_sample(0, click());
        e.set_sample(1, click());
        e.set_tempo(120.0);
        let a = Sequence::parse("1 x").unwrap(); // 1 mesure, coup au début
        let b = Sequence::parse("2 ....x").unwrap(); // 1 mesure, coup au 2e temps
        e.set_arrangement(vec![a.clone(), a, b]);
        let out = e.render_loops(1, 0.0);
        let bar = 4 * 96 * 50;
        assert_eq!(onsets(&out), vec![0, bar, 2 * bar + 96 * 50]);
    }

    #[test]
    fn unquantized_note_plays_on_its_tick() {
        let mut e = Engine::new(9600);
        e.master_gain = 1.0;
        e.set_sample(0, click());
        e.set_tempo(120.0);
        let mut s = Sequence::empty(1);
        s.add(crate::sequencer::Note {
            tick: 7,
            pad: 0,
            velocity: 127,
            pitch: 0,
        });
        e.set_pattern(s);
        assert_eq!(onsets(&e.render_loops(1, 0.0)), vec![7 * 50]);
    }

    #[test]
    fn skip_once_drops_only_the_next_pass() {
        let mut e = Engine::new(9600);
        e.master_gain = 1.0;
        e.set_sample(0, click());
        e.set_tempo(120.0);
        let mut s = Sequence::empty(1);
        s.add(crate::sequencer::Note {
            tick: 96,
            pad: 0,
            velocity: 127,
            pitch: 0,
        });
        e.set_pattern(s);
        let mut c = e.controller();
        c.send(Command::SkipOnce {
            pad: 0,
            tick: 96,
            pitch: 0,
        });
        c.send(Command::Play);
        let len = 384 * 50;
        let mut out = vec![0.0f32; 2 * len * 2];
        e.process(&mut out, 2);
        assert_eq!(onsets(&out), vec![len + 96 * 50]);
    }

    #[test]
    fn muted_track_is_silent_in_the_sequence_but_not_live() {
        let mut e = Engine::new(9600);
        e.master_gain = 1.0;
        e.set_sample(0, click());
        e.set_tempo(120.0);
        let mut s = Sequence::empty(1);
        s.add(crate::sequencer::Note {
            tick: 96,
            pad: 0,
            velocity: 127,
            pitch: 0,
        });
        e.set_pattern(s);
        let mut c = e.controller();
        c.send(Command::SetMute {
            pad: 0,
            muted: true,
        });
        c.send(Command::Play);
        let mut out = vec![0.0f32; 2 * 384 * 50];
        e.process(&mut out, 2);
        assert!(onsets(&out).is_empty());
        c.send(Command::Trigger {
            pad: 0,
            velocity: 127,
            pitch: 0,
        });
        let mut out = vec![0.0f32; 2 * 100];
        e.process(&mut out, 2);
        assert_eq!(onsets(&out), vec![0]);
    }

    /// Non-régression : un son plus long que la séquence était relancé au début à chaque tour,
    /// par-dessus sa propre suite. Une fois la séquence calée sur sa durée, il joue en entier.
    #[test]
    fn a_sound_longer_than_the_sequence_plays_to_the_end_once_fitted() {
        // 120 BPM à 9600 Hz : 1 tick = 50 échantillons, 1 mesure = 19 200 échantillons.
        let bar = 384 * 50;
        let len = bar * 5 / 2; // 2,5 mesures
                               // La valeur de chaque échantillon dit où on en est dans le son.
        let ramp: Vec<f32> = (0..len)
            .map(|i| 0.1 + 0.5 * i as f32 / len as f32)
            .collect();
        let mut s = Sequence::empty(1);
        s.add(Note {
            tick: 0,
            pad: 0,
            velocity: 127,
            pitch: 0,
        });
        let render = |seq: Sequence| {
            let mut e = Engine::new(9600);
            e.master_gain = 1.0;
            e.set_sample(0, Arc::new(Sample::new("long", ramp.clone())));
            e.set_tempo(120.0);
            e.set_pattern(seq);
            e.play();
            let mut out = vec![0.0f32; 2 * len];
            e.process(&mut out, 2);
            out
        };
        // Avant : au début de la 2e mesure, le son repart de zéro par-dessus sa suite.
        let before = render(s.clone());
        let i = bar + bar / 2;
        assert!((before[2 * i] - (ramp[i] + ramp[i - bar])).abs() < 1e-4);
        // Après : la séquence fait 3 mesures et le son est joué une seule fois, jusqu'au bout.
        let bars = s.bars_to_fit(0, len as f64 / 50.0).unwrap();
        assert_eq!(bars, 3);
        s.fit_to_sound(0, bars);
        let after = render(s);
        for i in [bar / 2, bar + bar / 2, 2 * bar + bar / 4, len - 100] {
            assert!((after[2 * i] - ramp[i]).abs() < 1e-4, "échantillon {i}");
        }
    }

    #[test]
    fn reports_the_playhead_of_each_pad() {
        let mut e = Engine::new(9600);
        e.set_sample(0, Arc::new(Sample::new("long", vec![0.5; 1000])));
        let pos = e.pad_positions();
        e.trigger(0, 127);
        let mut out = vec![0.0f32; 2 * 4];
        e.process(&mut out, 2);
        let p = pos[0].load(Ordering::Relaxed);
        assert!(p > 1 && p < 1000, "{p}");
        assert_eq!(pos[1].load(Ordering::Relaxed), 0);
        // Une fois le son fini, la tête disparaît.
        let mut out = vec![0.0f32; 2 * 2000];
        e.process(&mut out, 2);
        assert_eq!(pos[0].load(Ordering::Relaxed), 0);
    }

    #[test]
    fn note_repeat_follows_the_clock() {
        let mut e = Engine::new(9600);
        e.master_gain = 1.0;
        e.set_sample(0, click());
        e.set_tempo(120.0);
        let mut c = e.controller();
        let mut hits = e.repeat_output();
        c.send(Command::SetRepeatRate(24));
        c.send(Command::NoteRepeat {
            slot: 0,
            pad: 0,
            velocity: 127,
            pitch: 0,
        });
        c.send(Command::Play);
        let mut out = vec![0.0f32; 2 * 96 * 50 * 2];
        e.process(&mut out, 2);
        // Une noire à 2 temps = 2 × 4 doubles-croches.
        assert_eq!(
            onsets(&out),
            (0..8).map(|i| i * 24 * 50).collect::<Vec<_>>()
        );
        let mut n = 0;
        while let Ok(h) = hits.pop() {
            assert_eq!(h.tick, n * 24);
            n += 1;
        }
        assert_eq!(n, 8);
        c.send(Command::NoteRepeat {
            slot: 0,
            pad: 0,
            velocity: 0,
            pitch: 0,
        });
        let mut out = vec![0.0f32; 96 * 50 * 2];
        e.process(&mut out, 2);
        assert!(onsets(&out).is_empty());
    }

    #[test]
    fn midi_output_reports_every_hit() {
        let mut e = Engine::new(9600);
        e.set_sample(3, click());
        let mut midi = e.midi_output();
        e.trigger(3, 99);
        assert_eq!(midi.pop().ok(), Some((3, 99)));
    }

    fn params_with(fade_in_ms: f32, fade_out_ms: f32) -> PadParams {
        PadParams {
            fade_in_ms,
            fade_out_ms,
            ..PadParams::default()
        }
    }

    /// Joue un son constant de 1 s à 1000 Hz et renvoie le canal gauche.
    fn render_flat(e: &mut Engine, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0f32; frames * 2];
        e.process(&mut out, 2);
        out.chunks(2).map(|f| f[0]).collect()
    }

    #[test]
    fn fade_out_softens_the_end_of_the_sound() {
        let mut e = Engine::new(1000);
        e.set_sample(0, Arc::new(Sample::new("plat", vec![0.5; 1000])));
        e.pad_params[0] = params_with(0.0, 200.0);
        e.trigger(0, 127);
        let y = render_flat(&mut e, 1000);
        // Plein niveau avant le fondu, moitié au milieu, presque rien à la fin.
        assert!(y[700] > 0.9 * y[100]);
        assert!((y[900] / y[100] - 0.5).abs() < 0.05, "{}", y[900] / y[100]);
        assert!(y[998] < 0.02 * y[100]);
    }

    #[test]
    fn meters_report_each_track_and_master_follows_its_fader() {
        let mut e = Engine::new(1000);
        e.set_sample(2, Arc::new(Sample::new("plat", vec![0.25; 1000])));
        e.pad_params[2].volume = 0.5;
        e.trigger(2, 127);
        let loud = render_flat(&mut e, 100)[50];
        let m = e.meters();
        let track = f32::from_bits(m[2].load(Ordering::Relaxed));
        assert!(track > 0.05 && track <= 0.125 + 1e-6, "{track}");
        assert_eq!(m[0].load(Ordering::Relaxed), 0);
        assert!(f32::from_bits(m[NUM_PADS].load(Ordering::Relaxed)) > 0.0);
        // Fader master à −6 dB : la sortie baisse de moitié.
        let mut fx = FxParams::default();
        fx.master = 0.5;
        e.set_fx(fx);
        let soft = render_flat(&mut e, 100)[50];
        assert!((soft / loud - 0.5).abs() < 0.05, "{}", soft / loud);
    }

    #[test]
    fn input_gain_boosts_a_quiet_sound() {
        let mut e = Engine::new(1000);
        e.set_sample(1, Arc::new(Sample::new("faible", vec![0.05; 1000])));
        e.trigger(1, 127);
        let base = render_flat(&mut e, 100)[50];
        e.pad_params[1].gain_db = 12.0;
        let boosted = render_flat(&mut e, 100)[50];
        // +12 dB ≈ ×3,98
        assert!((boosted / base - 3.981).abs() < 0.05, "{}", boosted / base);
    }

    #[test]
    fn normalize_reaches_minus_one_db_and_never_cuts() {
        let quiet = vec![0.0, 0.1, -0.2, 0.05];
        let g = normalize_gain_db(&quiet);
        let peak = 0.2 * 10f32.powf(g / 20.0);
        assert!(peak <= 10f32.powf(NORMALIZE_TARGET_DB / 20.0) + 1e-6);
        assert!(
            (20.0 * peak.log10() - NORMALIZE_TARGET_DB).abs() < 0.11,
            "{g}"
        );
        assert_eq!(normalize_gain_db(&[0.0; 10]), 0.0);
        assert_eq!(normalize_gain_db(&[0.99, -0.5]), 0.0);
        assert_eq!(normalize_gain_db(&[1e-4]), GAIN_MAX_DB);
    }

    #[test]
    fn fade_in_starts_from_silence() {
        let mut e = Engine::new(1000);
        e.set_sample(0, Arc::new(Sample::new("plat", vec![0.5; 1000])));
        e.pad_params[0] = params_with(100.0, 0.0);
        e.trigger(0, 127);
        let y = render_flat(&mut e, 500);
        assert!(y[0].abs() < 1e-6);
        assert!((y[50] / y[300] - 0.5).abs() < 0.05);
        assert!((y[150] / y[300] - 1.0).abs() < 1e-3);
    }

    #[test]
    fn stop_fades_out_a_looping_sound() {
        let mut e = Engine::new(1000);
        let mut s = Sample::new("boucle", vec![0.5; 1000]);
        s.looping = true;
        e.set_sample(0, Arc::new(s));
        e.pad_params[0] = params_with(0.0, 100.0);
        e.trigger(0, 127);
        let before = render_flat(&mut e, 10)[5];
        e.stop();
        let y = render_flat(&mut e, 200);
        assert!((y[50] / before - 0.5).abs() < 0.05);
        assert!(e.voices.is_empty());
    }

    #[test]
    fn stolen_voice_does_not_click() {
        let mut e = Engine::new(1000);
        e.set_machine(Machine::Sp1200);
        e.set_sample(0, Arc::new(Sample::new("plat", vec![0.1; 1000])));
        for _ in 0..8 {
            e.trigger(0, 127);
        }
        let full = render_flat(&mut e, 10)[5];
        e.set_sample(1, Arc::new(Sample::new("vide", vec![0.0; 1000])));
        e.trigger(1, 127); // vole une voix du pad 0
        let y = render_flat(&mut e, 10);
        // La voix volée s'éteint en 5 ms : pas de chute d'un huitième d'un coup.
        assert!(full - y[0] < full / 8.0 * 0.5, "{} -> {}", full, y[0]);
        assert!((y[9] - full * 7.0 / 8.0).abs() < 1e-3);
    }

    #[test]
    fn stop_pad_silences_only_that_pad() {
        let mut e = Engine::new(1000);
        e.set_sample(0, Arc::new(Sample::new("a", vec![0.1; 1000])));
        e.set_sample(1, Arc::new(Sample::new("b", vec![0.1; 1000])));
        e.trigger(0, 127);
        e.trigger(1, 127);
        let both = render_flat(&mut e, 10)[5];
        e.stop_pad(0);
        let y = render_flat(&mut e, 20);
        // Mini-fondu (pas de clic), puis seul le pad 1 sonne encore.
        assert!(both - y[0] < both / 2.0 * 0.5, "{} -> {}", both, y[0]);
        assert!((y[19] - both / 2.0).abs() < 1e-3, "{}", y[19]);
        assert!(e.voices.iter().all(|v| v.pad == 1));
    }

    #[test]
    fn relaunch_after_stop_pad_replaces_the_old_playback() {
        // Écoute de la page Sample : StopPad puis Trigger = seule la nouvelle lecture reste.
        let mut e = Engine::new(1000);
        e.set_sample(0, Arc::new(Sample::new("a", vec![0.1; 1000])));
        e.trigger(0, 127);
        let one = render_flat(&mut e, 10)[5];
        e.stop_pad(0);
        e.trigger(0, 127);
        let y = render_flat(&mut e, 40);
        assert!((y[39] - one).abs() < 1e-3, "{} vs {}", y[39], one);
        assert_eq!(e.voices.iter().filter(|v| !v.releasing()).count(), 1);
    }

    #[test]
    fn polyphony_is_capped() {
        let mut e = Engine::new(9600);
        e.set_sample(0, Arc::new(Sample::new("long", vec![0.01; 1000])));
        for _ in 0..40 {
            e.trigger(0, 100);
        }
        assert_eq!(
            e.voices.iter().filter(|v| !v.releasing()).count(),
            MAX_VOICES
        );
        assert!(e.voices.len() <= 2 * MAX_VOICES);
    }

    #[test]
    fn polyphony_follows_the_machine() {
        for (m, n) in [(Machine::Sp1200, 8), (Machine::Mpc3000, 32)] {
            let mut e = Engine::new(9600);
            e.set_machine(m);
            e.set_sample(0, Arc::new(Sample::new("long", vec![0.01; 1000])));
            for _ in 0..40 {
                e.trigger(0, 100);
            }
            let active = e.voices.iter().filter(|v| !v.releasing()).count();
            assert_eq!(active, n, "{m:?}");
        }
    }

    #[test]
    fn sp1200_clock_snaps_notes_and_swing() {
        let mut e = Engine::new(9600);
        e.set_machine(Machine::Sp1200);
        e.set_swing(65.0); // ramené à 63 % (ou 67 %) : jamais une valeur absente de la machine
        assert!(e.swing == 63.0 || e.swing == 67.0);
        e.set_swing(60.0);
        assert_eq!(e.swing, 58.0);
        let mut seq = Sequence::empty(1);
        seq.add(Note {
            tick: 25,
            pad: 0,
            velocity: 100,
            pitch: 0,
        }); // hors grille 24 PPQN
        seq.add(Note {
            tick: 24,
            pad: 1,
            velocity: 100,
            pitch: 0,
        }); // 2e double-croche : swinguée
        e.set_arrangement(vec![seq]);
        let ticks: Vec<(usize, u32)> = e.section_events[0]
            .iter()
            .map(|ev| (ev.pad, ev.tick))
            .collect();
        assert!(ticks.contains(&(0, 28)), "{ticks:?}"); // 25 -> 24, puis swing
        assert!(ticks.contains(&(1, 28)), "{ticks:?}");
    }

    #[test]
    fn tune_changes_playback_speed() {
        let mut e = Engine::new(9600);
        e.set_sample(0, Arc::new(Sample::new("long", vec![0.5; 1200])));
        e.set_pad_params(
            0,
            PadParams {
                tune: 12.0,
                ..Default::default()
            },
        );
        e.trigger(0, 127);
        let mut out = vec![0.0f32; 2 * 1000];
        e.process(&mut out, 2);
        // Une octave plus haut : le son de 1200 échantillons dure 600 échantillons.
        let last = out.chunks(2).rposition(|f| f[0].abs() > 1e-6).unwrap();
        assert!((595..=605).contains(&last), "{last}");
        assert!((tune_ratio(-12.0) - 0.5).abs() < 1e-12);
    }

    #[test]
    fn pitch_fader_changes_speed_and_adds_to_tune() {
        assert!((pitch_ratio(8.0) - 1.08).abs() < 1e-9);
        assert!((pitch_ratio(-20.0) - 0.92).abs() < 1e-9); // borné à ±8 %
        let p = PadParams {
            tune: 12.0,
            pitch_pct: -8.0,
            ..Default::default()
        };
        assert!((speed_ratio(&p) - 1.84).abs() < 1e-9);

        let mut e = Engine::new(9600);
        e.set_sample(0, Arc::new(Sample::new("long", vec![0.5; 1080])));
        e.set_pad_params(
            0,
            PadParams {
                pitch_pct: 8.0,
                ..Default::default()
            },
        );
        e.trigger(0, 127);
        let mut out = vec![0.0f32; 2 * 1200];
        e.process(&mut out, 2);
        // +8 % : 1080 échantillons relus en 1000.
        let last = out.chunks(2).rposition(|f| f[0].abs() > 1e-6).unwrap();
        assert!((995..=1005).contains(&last), "{last}");
    }

    #[test]
    fn pitch_fader_acts_on_a_sound_already_playing() {
        let mut e = Engine::new(9600);
        e.set_sample(0, Arc::new(Sample::new("long", vec![0.5; 2000])));
        e.trigger(0, 127);
        let mut out = vec![0.0f32; 2 * 1000];
        e.process(&mut out, 2); // 1000 échantillons lus à vitesse normale
        e.set_pad_params(
            0,
            PadParams {
                pitch_pct: -8.0,
                ..Default::default()
            },
        );
        let mut out = vec![0.0f32; 2 * 1200];
        e.process(&mut out, 2);
        // Les 1000 restants, à 0,92 : 1087 échantillons de sortie.
        let last = out.chunks(2).rposition(|f| f[0].abs() > 1e-6).unwrap();
        assert!((1080..=1092).contains(&last), "{last}");
    }

    #[test]
    fn sp1200_reads_without_interpolation() {
        // Rampe 0, 1, 2… relue à 1,5× : en SP-1200 on n'obtient que des valeurs de la rampe.
        let ramp: Vec<f32> = (0..400).map(|i| i as f32 / 1000.0).collect();
        let render = |m: Machine| {
            let mut e = Engine::new(9600);
            e.master_gain = 1.0;
            e.set_machine(m);
            e.set_sample(0, Arc::new(Sample::new("rampe", ramp.clone())));
            e.set_pad_params(
                0,
                PadParams {
                    tune: 12.0 * 1.5f32.log2(),
                    pan: 0.0,
                    ..Default::default()
                },
            );
            e.trigger(0, 127);
            let mut out = vec![0.0f32; 2 * 100];
            e.process(&mut out, 2);
            out.chunks(2).map(|f| f[0]).collect::<Vec<f32>>()
        };
        let sp = render(Machine::Sp1200);
        let mpc = render(Machine::Mpc3000);
        // Échantillon 1 : position 1,5. SP-1200 relit l'échantillon 1, MPC3000 interpole.
        assert!((sp[1] - sp[0]).abs() > 0.0);
        assert_ne!(sp[1], mpc[1]);
    }

    /// Vitesse de lecture de chaque voix.
    fn voice_steps(e: &Engine) -> Vec<f64> {
        e.voices.iter().map(|v| v.step).collect()
    }

    #[test]
    fn a_hit_carries_its_own_pitch() {
        let mut e = Engine::new(9600);
        e.set_sample(0, Arc::new(Sample::new("s", vec![0.5; 5000])));
        e.set_pad_params(
            0,
            PadParams {
                tune: 12.0,
                ..Default::default()
            },
        );
        // Un accord sur un seul pad : chaque voix garde sa hauteur, ajoutée à l'accord du pad.
        e.trigger_pitched(0, 100, 0);
        e.trigger_pitched(0, 100, 12);
        e.trigger_pitched(0, 100, -24);
        assert_eq!(voice_steps(&e), vec![2.0, 4.0, 0.5]);
        // Changer l'accord du pad pendant la lecture garde l'écart entre les notes.
        e.set_pad_params(0, PadParams::default());
        assert_eq!(voice_steps(&e), vec![1.0, 2.0, 0.25]);
    }

    #[test]
    fn the_sequencer_plays_pitched_notes_and_skips_live_ones() {
        let mut e = Engine::new(9600);
        e.set_sample(0, Arc::new(Sample::new("s", vec![0.5; 9000])));
        let mut s = Sequence::empty(1);
        for pitch in [0, 12] {
            s.add(crate::sequencer::Note {
                tick: 0,
                pad: 0,
                velocity: 100,
                pitch,
            });
        }
        e.set_pattern(s);
        let mut c = e.controller();
        c.send(Command::Play);
        e.process(&mut [0.0; 4], 2);
        assert_eq!(voice_steps(&e), vec![1.0, 2.0]);
        // La note de l'accord déjà entendue en direct est sautée, l'autre joue.
        e.stop();
        e.voices.clear();
        c.send(Command::Play);
        c.send(Command::SkipOnce {
            pad: 0,
            tick: 0,
            pitch: 0,
        });
        e.process(&mut [0.0; 4], 2);
        assert_eq!(voice_steps(&e), vec![2.0]);
    }

    #[test]
    fn note_repeat_holds_a_chord_on_one_pad() {
        let mut e = Engine::new(9600);
        e.set_sample(0, Arc::new(Sample::new("s", vec![0.5; 9000])));
        let mut c = e.controller();
        let mut hits = e.repeat_output();
        // Trois touches tenues, dont deux à la même hauteur.
        for (slot, pitch) in [(36, 0), (43, 7), (MIDI_SLOTS, 0)] {
            c.send(Command::NoteRepeat {
                slot,
                pad: 0,
                velocity: 100,
                pitch,
            });
        }
        e.process(&mut [0.0; 4], 2);
        let got: Vec<i8> = std::iter::from_fn(|| hits.pop().ok())
            .map(|h| h.pitch)
            .collect();
        assert_eq!(got, vec![0, 7]);
        c.send(Command::StopRepeats);
        e.process(&mut vec![0.0; 9600 * 2], 2);
        assert!(hits.pop().is_err());
    }
}
