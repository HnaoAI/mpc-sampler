//! Moteur temps réel : 16 pads, 16 voix de polyphonie, transport du séquenceur.
//!
//! Le thread audio possède l'[`Engine`] et appelle [`Engine::process`]. Les autres threads
//! (interface, ligne de commande) lui parlent par une file sans verrou ([`rtrb`]) via un
//! [`Controller`], pour ne jamais bloquer le son.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use crate::fx::{Delay, DelayDivision, FilterType, Reverb, Svf};
use crate::sample::Sample;
use crate::sequencer::{samples_per_tick, Event, Pattern, NUM_PADS, SWING_MAX, SWING_MIN};

/// Polyphonie de la machine d'origine.
pub const MAX_VOICES: usize = 16;

/// Réglages de mixage d'un pad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PadParams {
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
}

impl Default for PadParams {
    fn default() -> Self {
        Self {
            volume: 1.0,
            pan: 0.0,
            filter: FilterType::Off,
            cutoff_hz: 2_000.0,
            resonance: 0.2,
            reverb_send: 0.0,
            delay_send: 0.0,
        }
    }
}

/// Réglages des effets globaux.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FxParams {
    pub reverb_size: f32,
    pub reverb_damp: f32,
    /// Niveau de retour de la réverbération, 0 à 1.
    pub reverb_level: f32,
    pub delay_division: DelayDivision,
    pub delay_feedback: f32,
    pub delay_level: f32,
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
        }
    }
}

pub enum Command {
    SetPadParams { pad: usize, params: PadParams },
    SetFx(FxParams),
    Trigger { pad: usize, velocity: u8 },
    SetSample { pad: usize, sample: Arc<Sample> },
    SetPattern(Box<Pattern>),
    SetTempo(f32),
    SetSwing(f32),
    Play,
    Stop,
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

struct Voice {
    pad: usize,
    sample: Arc<Sample>,
    pos: usize,
    gain: f32,
    age: u64,
}

pub struct Engine {
    sample_rate: u32,
    rx: Vec<rtrb::Consumer<Command>>,
    pads: [Option<Arc<Sample>>; NUM_PADS],
    voices: Vec<Voice>,
    voice_counter: u64,
    pattern: Pattern,
    events: Vec<Event>,
    next_event: usize,
    bpm: f32,
    swing: f32,
    playing: bool,
    tick: u32,
    tick_frac: f64,
    tick_pending: bool,
    position: Arc<AtomicU32>,
    pad_params: [PadParams; NUM_PADS],
    filters: [Svf; NUM_PADS],
    fx: FxParams,
    reverb: Reverb,
    delay: Delay,
    pub master_gain: f32,
}

impl Engine {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate,
            rx: Vec::new(),
            pads: Default::default(),
            voices: Vec::with_capacity(MAX_VOICES),
            voice_counter: 0,
            pattern: Pattern::empty(1),
            events: Vec::new(),
            next_event: 0,
            bpm: 90.0,
            swing: 50.0,
            playing: false,
            tick: 0,
            tick_frac: 0.0,
            tick_pending: true,
            position: Arc::new(AtomicU32::new(u32::MAX)),
            pad_params: [PadParams::default(); NUM_PADS],
            filters: [Svf::default(); NUM_PADS],
            fx: FxParams::default(),
            reverb: Reverb::new(sample_rate),
            delay: Delay::new(sample_rate),
            master_gain: 0.7,
        }
    }

    /// Crée une file de commandes et renvoie le [`Controller`] associé. On peut en créer
    /// plusieurs (interface, chaque entrée MIDI…), mais avant de confier le moteur au thread audio.
    pub fn controller(&mut self) -> Controller {
        let (tx, rx) = rtrb::RingBuffer::new(256);
        self.rx.push(rx);
        Controller { tx }
    }

    /// Position de lecture partagée, en ticks (`u32::MAX` à l'arrêt), pour afficher la tête de lecture.
    pub fn position_handle(&self) -> Arc<AtomicU32> {
        self.position.clone()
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
        self.pattern = pattern;
        if self.tick >= self.pattern.length_ticks() {
            self.tick = 0;
        }
        self.rebuild_events();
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
        }
    }

    pub fn set_fx(&mut self, fx: FxParams) {
        self.fx = fx;
    }

    pub fn set_tempo(&mut self, bpm: f32) {
        self.bpm = bpm.clamp(30.0, 300.0);
    }

    pub fn set_swing(&mut self, swing: f32) {
        self.swing = swing.clamp(SWING_MIN, SWING_MAX);
        self.rebuild_events();
    }

    pub fn play(&mut self) {
        self.playing = true;
    }

    pub fn stop(&mut self) {
        self.playing = false;
        self.voices.retain(|v| !v.sample.looping);
        self.tick = 0;
        self.tick_frac = 0.0;
        self.tick_pending = true;
        self.next_event = 0;
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// Déclenche un pad (vélocité 1..=127).
    pub fn trigger(&mut self, pad: usize, velocity: u8) {
        let Some(sample) = self.pads.get(pad).and_then(|s| s.clone()) else {
            return;
        };
        let gain = velocity.min(127) as f32 / 127.0;
        self.voice_counter += 1;
        let voice = Voice {
            pad,
            pos: sample.start,
            sample,
            gain,
            age: self.voice_counter,
        };
        if voice.sample.looping {
            // Un son en boucle ne se superpose pas à lui-même : le nouveau coup remplace l'ancien.
            self.voices.retain(|v| v.pad != pad);
        }
        if self.voices.len() < MAX_VOICES {
            self.voices.push(voice);
        } else if let Some(oldest) = self.voices.iter_mut().min_by_key(|v| v.age) {
            *oldest = voice; // vol de voix : on remplace la plus ancienne
        }
    }

    fn rebuild_events(&mut self) {
        self.events = self.pattern.events(self.swing);
        self.next_event = if self.tick_pending {
            self.events.partition_point(|e| e.tick < self.tick)
        } else {
            self.events.partition_point(|e| e.tick <= self.tick)
        };
    }

    fn drain_commands(&mut self) {
        let mut queues = std::mem::take(&mut self.rx);
        for rx in queues.iter_mut() {
            while let Ok(cmd) = rx.pop() {
                match cmd {
                    Command::Trigger { pad, velocity } => self.trigger(pad, velocity),
                    Command::SetSample { pad, sample } => self.set_sample(pad, sample),
                    Command::SetPadParams { pad, params } => self.set_pad_params(pad, params),
                    Command::SetFx(fx) => self.set_fx(fx),
                    Command::SetPattern(p) => self.set_pattern(*p),
                    Command::SetTempo(b) => self.set_tempo(b),
                    Command::SetSwing(s) => self.set_swing(s),
                    Command::Play => self.play(),
                    Command::Stop => self.stop(),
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
        let loop_len = self.pattern.length_ticks().max(1);
        let delay_samples = (self.fx.delay_division.beats() as f64 * 60.0 / self.bpm as f64
            * self.sample_rate as f64) as usize;
        for frame in out.chunks_mut(channels) {
            if self.playing {
                if self.tick_pending {
                    while let Some(&e) = self.events.get(self.next_event) {
                        if e.tick != self.tick {
                            break;
                        }
                        self.trigger(e.pad, e.velocity);
                        self.next_event += 1;
                    }
                    self.tick_pending = false;
                }
                self.tick_frac += 1.0;
                if self.tick_frac >= spt {
                    self.tick_frac -= spt;
                    self.tick = (self.tick + 1) % loop_len;
                    if self.tick == 0 {
                        self.next_event = 0;
                    }
                    self.tick_pending = true;
                }
            }
            let mut bus = [0.0f32; NUM_PADS];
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
                bus[v.pad] += s.data[v.pos] * v.gain * env;
                v.pos += 1;
                if v.pos >= s.end && s.looping {
                    v.pos = s.start;
                }
            }
            self.voices.retain(|v| v.pos < v.sample.end);
            let (mut l, mut r, mut rev_in, mut del_in) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for (pad, &x) in bus.iter().enumerate() {
                let p = &self.pad_params[pad];
                let y = self.filters[pad].process(x) * p.volume;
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
            let (yl, yr) = (
                soft_clip(l * self.master_gain),
                soft_clip(r * self.master_gain),
            );
            match frame.len() {
                1 => frame[0] = 0.5 * (yl + yr),
                _ => {
                    frame[0] = yl;
                    frame[1] = yr;
                    frame[2..].iter_mut().for_each(|s| *s = 0.0);
                }
            }
        }
        let pos = if self.playing { self.tick } else { u32::MAX };
        self.position.store(pos, Ordering::Relaxed);
    }

    /// Rend `loops` tours de la boucle en stéréo entrelacé, hors temps réel (export WAV, tests).
    pub fn render_loops(&mut self, loops: u32, tail_seconds: f32) -> Vec<f32> {
        let ticks = self.pattern.length_ticks() as f64 * loops as f64;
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
            velocity: 127
        }));
        let mut out = vec![0.0; 8];
        e.process(&mut out, 2);
        assert!(out[0] > 0.9);
        // Une deuxième file (ex. entrée MIDI) fonctionne aussi.
        let mut c2 = e.controller();
        assert!(c2.send(Command::Trigger {
            pad: 2,
            velocity: 127
        }));
        let mut out = vec![0.0; 8];
        e.process(&mut out, 2);
        assert!(out[0] > 0.9);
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
        // Un nouveau coup remplace la boucle en cours au lieu de s'y ajouter.
        e.trigger(0, 127);
        assert_eq!(e.voices.len(), 1);
        // L'arrêt du transport coupe les boucles.
        e.stop();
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
    fn polyphony_is_capped() {
        let mut e = Engine::new(9600);
        e.set_sample(0, Arc::new(Sample::new("long", vec![0.01; 1000])));
        for _ in 0..40 {
            e.trigger(0, 100);
        }
        assert_eq!(e.voices.len(), MAX_VOICES);
    }
}
