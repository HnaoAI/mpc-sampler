//! Moteur temps réel : 16 pads, 16 voix de polyphonie, transport du séquenceur.
//!
//! Le thread audio possède l'[`Engine`] et appelle [`Engine::process`]. Les autres threads
//! (interface, ligne de commande) lui parlent par une file sans verrou ([`rtrb`]) via un
//! [`Controller`], pour ne jamais bloquer le son.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use crate::sample::Sample;
use crate::sequencer::{samples_per_tick, Event, Pattern, NUM_PADS, SWING_MAX, SWING_MIN};

/// Polyphonie de la machine d'origine.
pub const MAX_VOICES: usize = 16;

pub enum Command {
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
            sample,
            pos: 0,
            gain,
            age: self.voice_counter,
        };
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
            let mut mix = 0.0f32;
            for v in self.voices.iter_mut() {
                mix += v.sample.data[v.pos] * v.gain;
                v.pos += 1;
            }
            self.voices.retain(|v| v.pos < v.sample.data.len());
            let y = soft_clip(mix * self.master_gain);
            frame.iter_mut().for_each(|s| *s = y);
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
        Arc::new(Sample {
            name: "click".into(),
            data: vec![1.0, 0.0, 0.0, 0.0],
        })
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
    fn soft_clip_never_exceeds_full_scale() {
        assert_eq!(soft_clip(0.5), 0.5);
        assert!(soft_clip(3.0) <= 1.0 && soft_clip(3.0) > 0.99);
        assert!(soft_clip(-3.0) >= -1.0);
        assert!(soft_clip(0.9) < 0.9);
    }

    #[test]
    fn polyphony_is_capped() {
        let mut e = Engine::new(9600);
        e.set_sample(
            0,
            Arc::new(Sample {
                name: "long".into(),
                data: vec![0.01; 1000],
            }),
        );
        for _ in 0..40 {
            e.trigger(0, 100);
        }
        assert_eq!(e.voices.len(), MAX_VOICES);
    }
}
