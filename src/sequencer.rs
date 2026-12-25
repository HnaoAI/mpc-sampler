//! Séquenceur façon MPC60 : horloge 96 PPQN, notes placées au tick près avec leur vélocité,
//! jusqu'à 99 séquences de 1 à 64 mesures, mode Song, quantification et swing.
//!
//! Le swing ne retarde que la 2e double-croche de chaque croche : à S %, elle tombe à
//! 48 × S / 100 ticks après le début de la croche (24 = droit, 32 = triolet à 66 %, 36 à 75 %).
//! Comme sur la machine, il ne touche que les notes posées exactement sur ces doubles-croches.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::machine::{ClockModel, Machine};

/// Pulsations par noire de l'horloge.
pub const PPQN: u32 = 96;
/// Une double-croche.
pub const TICKS_PER_STEP: u32 = PPQN / 4;
/// Doubles-croches par mesure (4/4).
pub const STEPS_PER_BAR: usize = 16;
pub const TICKS_PER_BAR: u32 = PPQN * 4;
/// Nombre de pads, comme sur la machine.
pub const NUM_PADS: usize = 16;
pub const MAX_BARS: usize = 64;
pub const MAX_SEQUENCES: usize = 99;

pub const SWING_MIN: f32 = 50.0;
pub const SWING_MAX: f32 = 75.0;

/// Une note : un coup sur un pad, à un tick donné de la séquence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub tick: u32,
    pub pad: usize,
    pub velocity: u8,
    /// Hauteur en demi-tons par rapport à l'accord du pad (mode 16 HAUTEURS) ; 0 = celle du pad.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub pitch: i8,
}

fn is_zero(pitch: &i8) -> bool {
    *pitch == 0
}

/// Un déclenchement prêt à jouer (swing appliqué).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub tick: u32,
    pub pad: usize,
    pub velocity: u8,
    pub pitch: i8,
}

/// Grille de quantification.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quantize {
    /// Au tick près (1/96 de noire).
    Off,
    Eighth,
    EighthTriplet,
    #[default]
    Sixteenth,
    SixteenthTriplet,
    ThirtySecond,
}

impl Quantize {
    pub const ALL: [Quantize; 6] = [
        Self::Off,
        Self::Eighth,
        Self::EighthTriplet,
        Self::Sixteenth,
        Self::SixteenthTriplet,
        Self::ThirtySecond,
    ];

    /// Pas de la grille en ticks (1 pour « Off »).
    pub fn ticks(self) -> u32 {
        match self {
            Self::Off => 1,
            Self::Eighth => 48,
            Self::EighthTriplet => 32,
            Self::Sixteenth => 24,
            Self::SixteenthTriplet => 16,
            Self::ThirtySecond => 12,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Aucune",
            Self::Eighth => "1/8",
            Self::EighthTriplet => "1/8 T",
            Self::Sixteenth => "1/16",
            Self::SixteenthTriplet => "1/16 T",
            Self::ThirtySecond => "1/32",
        }
    }

    /// Arrondit `tick` à la ligne de grille la plus proche, en restant dans une boucle de `len` ticks.
    pub fn apply(self, tick: u32, len: u32) -> u32 {
        let q = self.ticks();
        ((tick + q / 2) / q * q) % len.max(1)
    }
}

/// Position en ticks d'une note après swing.
pub fn swung_tick(tick: u32, swing_percent: f32) -> u32 {
    let swing = swing_percent.clamp(SWING_MIN, SWING_MAX);
    if tick % (2 * TICKS_PER_STEP) == TICKS_PER_STEP {
        tick - TICKS_PER_STEP + (2.0 * TICKS_PER_STEP as f32 * swing / 100.0).round() as u32
    } else {
        tick
    }
}

/// Position en ticks de la double-croche `step`, avec le swing appliqué.
pub fn step_tick(step: usize, swing_percent: f32) -> u32 {
    swung_tick(step as u32 * TICKS_PER_STEP, swing_percent)
}

/// Nombre d'échantillons audio par tick d'horloge.
pub fn samples_per_tick(sample_rate: u32, bpm: f32) -> f64 {
    sample_rate as f64 * 60.0 / (bpm as f64 * PPQN as f64)
}

/// Une séquence : une boucle de `bars` mesures et ses notes, triées par tick.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sequence {
    pub name: String,
    pub bars: usize,
    pub notes: Vec<Note>,
}

/// Compatibilité avec l'ancien nom.
pub type Pattern = Sequence;

impl Sequence {
    pub fn empty(bars: usize) -> Self {
        Self {
            name: String::new(),
            bars: bars.clamp(1, MAX_BARS),
            notes: Vec::new(),
        }
    }

    pub fn steps(&self) -> usize {
        self.bars * STEPS_PER_BAR
    }

    pub fn length_ticks(&self) -> u32 {
        self.bars as u32 * TICKS_PER_BAR
    }

    fn sort(&mut self) {
        self.notes.sort_by_key(|n| (n.tick, n.pad, n.pitch));
    }

    /// Ajoute une note (une note du même pad à la même hauteur et au même tick est remplacée ;
    /// des hauteurs différentes forment un accord).
    pub fn add(&mut self, note: Note) {
        if note.tick >= self.length_ticks() || note.pad >= NUM_PADS {
            return;
        }
        let velocity = note.velocity.clamp(1, 127);
        match self
            .notes
            .iter_mut()
            .find(|n| n.tick == note.tick && n.pad == note.pad && n.pitch == note.pitch)
        {
            Some(n) => n.velocity = velocity,
            None => {
                self.notes.push(Note { velocity, ..note });
                self.sort();
            }
        }
    }

    /// Les notes d'un pad dans `[from, to)`.
    pub fn notes_in(&self, pad: usize, from: u32, to: u32) -> impl Iterator<Item = &Note> {
        self.notes
            .iter()
            .filter(move |n| n.pad == pad && n.tick >= from && n.tick < to)
    }

    /// Supprime les notes d'un pad dans `[from, to)` ; renvoie combien ont été supprimées.
    pub fn remove_in(&mut self, pad: usize, from: u32, to: u32) -> usize {
        let before = self.notes.len();
        self.notes
            .retain(|n| !(n.pad == pad && n.tick >= from && n.tick < to));
        before - self.notes.len()
    }

    /// Retire la piste `pad` : ses notes disparaissent et les pistes suivantes remontent d'un
    /// cran (les notes du pad 5 passent au pad 4, etc.).
    pub fn remove_pad(&mut self, pad: usize) {
        self.notes.retain(|n| n.pad != pad);
        for n in self.notes.iter_mut().filter(|n| n.pad > pad) {
            n.pad -= 1;
        }
        self.sort();
    }

    /// Change la vélocité des notes d'un pad dans `[from, to)` de `delta`.
    pub fn nudge_velocity(&mut self, pad: usize, from: u32, to: u32, delta: i32) {
        for n in self
            .notes
            .iter_mut()
            .filter(|n| n.pad == pad && n.tick >= from && n.tick < to)
        {
            n.velocity = (n.velocity as i32 + delta).clamp(1, 127) as u8;
        }
    }

    /// Vélocité la plus forte d'un pad dans `[from, to)` (0 si aucune note).
    pub fn velocity_in(&self, pad: usize, from: u32, to: u32) -> u8 {
        self.notes_in(pad, from, to)
            .map(|n| n.velocity)
            .max()
            .unwrap_or(0)
    }

    /// Compatibilité grille : vélocité du pas `step` (double-croche) pour le pad.
    pub fn get(&self, pad: usize, step: usize) -> u8 {
        let t = step as u32 * TICKS_PER_STEP;
        self.velocity_in(pad, t, t + TICKS_PER_STEP)
    }

    /// Compatibilité grille : pose (vélocité > 0) ou efface (0) la double-croche `step`.
    pub fn set(&mut self, pad: usize, step: usize, velocity: u8) {
        let t = step as u32 * TICKS_PER_STEP;
        self.remove_in(pad, t, t + TICKS_PER_STEP);
        if velocity > 0 {
            self.add(Note {
                tick: t,
                pad,
                velocity,
                pitch: 0,
            });
        }
    }

    /// Change le nombre de mesures. En allongeant, le contenu existant est recopié.
    pub fn set_bars(&mut self, bars: usize) {
        let bars = bars.clamp(1, MAX_BARS);
        let old_len = self.length_ticks();
        let new_len = bars as u32 * TICKS_PER_BAR;
        if new_len > old_len {
            let original = self.notes.clone();
            let mut offset = old_len;
            while offset < new_len {
                for n in &original {
                    if n.tick + offset < new_len {
                        self.notes.push(Note {
                            tick: n.tick + offset,
                            ..*n
                        });
                    }
                }
                offset += old_len;
            }
        } else {
            self.notes.retain(|n| n.tick < new_len);
        }
        self.bars = bars;
        self.sort();
    }

    /// Nombre de mesures qu'il faut pour qu'un son de `sound_ticks` ticks, lancé par la première
    /// note du pad, joue en entier avant que la séquence ne reboucle et le relance au début.
    /// `None` si le pad n'a pas de note ou si le son tient déjà dans la séquence.
    pub fn bars_to_fit(&self, pad: usize, sound_ticks: f64) -> Option<usize> {
        // Un dépassement de moins d'un quart de pas ne s'entend pas : on ne rallonge pas pour si peu.
        const TOLERANCE: f64 = (TICKS_PER_STEP / 4) as f64;
        let first = self.notes.iter().find(|n| n.pad == pad)?.tick as f64;
        let needed = first + sound_ticks - TOLERANCE;
        if !needed.is_finite() || needed <= self.length_ticks() as f64 {
            return None;
        }
        let bars = ((needed / TICKS_PER_BAR as f64).ceil() as usize).min(MAX_BARS);
        (bars > self.bars).then_some(bars)
    }

    /// Allonge la séquence à `bars` mesures pour laisser jouer le son du pad en entier :
    /// les autres pistes sont recopiées comme avec [`Sequence::set_bars`], mais pas les notes
    /// de ce pad, qui relanceraient le son au milieu de lui-même.
    pub fn fit_to_sound(&mut self, pad: usize, bars: usize) {
        let old_len = self.length_ticks();
        if bars <= self.bars {
            return;
        }
        self.set_bars(bars);
        self.notes.retain(|n| n.pad != pad || n.tick < old_len);
    }

    /// Cale toutes les notes sur la grille `q` (les doublons créés sont fusionnés).
    pub fn quantize(&mut self, q: Quantize) {
        let len = self.length_ticks();
        let notes = std::mem::take(&mut self.notes);
        for n in notes {
            self.add(Note {
                tick: q.apply(n.tick, len),
                ..n
            });
        }
    }

    /// Les déclenchements de la boucle, triés par tick, swing appliqué.
    pub fn events(&self, swing_percent: f32) -> Vec<Event> {
        self.events_on_clock(swing_percent, &Machine::Mpc60.clock())
    }

    /// Comme [`Sequence::events`], sur l'horloge d'une machine : les notes sont d'abord ramenées
    /// sur sa résolution (24 PPQN pour le SP-1200), puis le swing est appliqué.
    pub fn events_on_clock(&self, swing_percent: f32, clock: &ClockModel) -> Vec<Event> {
        let len = self.length_ticks().max(1);
        let mut ev: Vec<Event> = self
            .notes
            .iter()
            .map(|n| Event {
                tick: swung_tick(clock.snap_tick(n.tick) % len, swing_percent),
                pad: n.pad,
                velocity: n.velocity,
                pitch: n.pitch,
            })
            .collect();
        ev.sort_by_key(|e| (e.tick, e.pad, e.pitch));
        ev
    }

    /// Lit une grille texte. Une ligne par piste : numéro de pad (1 à 16), puis un caractère
    /// par double-croche : `x` = coup, `X` = accent, `.` ou `-` = silence. Les espaces et `|` sont ignorés,
    /// `#` commence un commentaire. Le nombre de mesures se déduit de la ligne la plus longue.
    ///
    /// ```text
    /// # pad  |1 . . . 2 . . . 3 . . . 4 . . . |
    /// 1       x . . . . . . x . . x . . . . .
    /// 2       . . . . X . . . . . . . X . . .
    /// ```
    pub fn parse(text: &str) -> Result<Self> {
        let mut rows: Vec<(usize, Vec<u8>)> = Vec::new();
        for (n, raw) in text.lines().enumerate() {
            let line = raw.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let (pad_str, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
            let pad: usize = pad_str.parse().with_context(|| {
                format!("ligne {} : numéro de pad invalide « {pad_str} »", n + 1)
            })?;
            if !(1..=NUM_PADS).contains(&pad) {
                bail!("ligne {} : le pad doit être entre 1 et {NUM_PADS}", n + 1);
            }
            let mut steps = Vec::new();
            for c in rest.chars() {
                match c {
                    'x' => steps.push(100),
                    'X' => steps.push(127),
                    '.' | '-' => steps.push(0),
                    ' ' | '\t' | '|' => {}
                    other => bail!("ligne {} : caractère inattendu « {other} »", n + 1),
                }
            }
            rows.push((pad - 1, steps));
        }
        let longest = rows.iter().map(|(_, s)| s.len()).max().unwrap_or(0);
        let mut seq = Self::empty(longest.div_ceil(STEPS_PER_BAR).clamp(1, MAX_BARS));
        for (pad, steps) in rows {
            for (i, v) in steps.into_iter().enumerate() {
                if v > 0 {
                    seq.add(Note {
                        tick: i as u32 * TICKS_PER_STEP,
                        pad,
                        velocity: v,
                        pitch: 0,
                    });
                }
            }
        }
        Ok(seq)
    }

    /// Écrit la séquence en grille texte (au pas de la double-croche ; les notes hors grille sont
    /// arrondies, et les hauteurs ne sont pas écrites).
    pub fn to_text(&self) -> String {
        let mut out =
            String::from("# pad  x = coup, X = accent, . = silence, | = barre de mesure\n");
        for pad in 0..NUM_PADS {
            if !self.notes.iter().any(|n| n.pad == pad) {
                continue;
            }
            out.push_str(&format!("{:<3}", pad + 1));
            for i in 0..self.steps() {
                if i > 0 && i % STEPS_PER_BAR == 0 {
                    out.push_str(" |");
                }
                let t = i as u32 * TICKS_PER_STEP;
                let v = self.velocity_in(
                    pad,
                    t.saturating_sub(TICKS_PER_STEP / 2),
                    t + TICKS_PER_STEP / 2,
                );
                out.push(' ');
                out.push(match v {
                    0 => '.',
                    127.. => 'X',
                    _ => 'x',
                });
            }
            out.push('\n');
        }
        out
    }

    /// Boucle de démonstration sur 1 mesure : grosse caisse (pad 1), caisse claire (2), charleston (3).
    pub fn demo() -> Self {
        Self::parse(
            "1 x . . . . . . x . . x . . . . .\n\
             2 . . . . X . . . . . . . X . . x\n\
             3 x . x x x . x . x . x x x . x .",
        )
        .expect("séquence de démo valide")
    }
}

/// Une étape du mode Song : une séquence jouée `repeats` fois.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SongStep {
    pub sequence: usize,
    pub repeats: u32,
}

/// Liste des séquences à jouer dans l'ordre, répétitions dépliées.
pub fn song_order(song: &[SongStep], sequences: usize) -> Vec<usize> {
    song.iter()
        .filter(|s| s.sequence < sequences)
        .flat_map(|s| std::iter::repeat_n(s.sequence, s.repeats.clamp(1, 99) as usize))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swing_positions_match_the_mpc_definition() {
        assert_eq!(step_tick(0, 50.0), 0);
        assert_eq!(step_tick(1, 50.0), 24);
        assert_eq!(step_tick(1, 66.0), 32);
        assert_eq!(step_tick(1, 75.0), 36);
        assert_eq!(step_tick(1, 90.0), 36);
        assert_eq!(step_tick(2, 66.0), 48);
        assert_eq!(step_tick(3, 66.0), 80);
        // Une note hors grille n'est pas déplacée par le swing.
        assert_eq!(swung_tick(25, 66.0), 25);
    }

    #[test]
    fn tick_duration_at_90_bpm() {
        assert!((samples_per_tick(48_000, 90.0) * 96.0 - 32_000.0).abs() < 1e-6);
    }

    #[test]
    fn parse_grid_and_events() {
        let p = Sequence::parse("1 x...|x...\n# commentaire\n2 ..X.").unwrap();
        assert_eq!(p.bars, 1);
        assert_eq!(
            p.events(50.0),
            vec![
                Event {
                    tick: 0,
                    pad: 0,
                    velocity: 100,
                    pitch: 0,
                },
                Event {
                    tick: 48,
                    pad: 1,
                    velocity: 127,
                    pitch: 0,
                },
                Event {
                    tick: 96,
                    pad: 0,
                    velocity: 100,
                    pitch: 0,
                },
            ]
        );
        assert!(Sequence::parse("17 x").is_err());
        assert!(Sequence::parse("1 xo").is_err());
    }

    #[test]
    fn text_round_trip_and_editing() {
        let mut p = Sequence::demo();
        assert_eq!(Sequence::parse(&p.to_text()).unwrap().notes, p.notes);
        p.set(5, 3, 127);
        assert_eq!(p.get(5, 3), 127);
        p.set_bars(2);
        assert_eq!(p.steps(), 32);
        assert_eq!(p.get(5, 19), 127);
        p.set_bars(1);
        assert_eq!(p.get(5, 19), 0);
        assert_eq!(p.get(5, 3), 127);
    }

    #[test]
    fn fit_to_sound_lengthens_without_retriggering_the_long_sound() {
        // Pad 0 : un son de 2,5 mesures sur le premier temps. Pad 1 : un coup au pas 5.
        let mut s =
            Sequence::parse("1 x . . . . . . . . . . . . . . .\n2 . . . . x . . . . . . . . . . .")
                .unwrap();
        let long = 2.5 * TICKS_PER_BAR as f64;
        assert_eq!(s.bars_to_fit(0, long), Some(3));
        assert_eq!(s.bars_to_fit(1, 10.0), None, "son court : rien à faire");
        assert_eq!(s.bars_to_fit(5, long), None, "pad sans note");
        // Un son qui dépasse d'un souffle (moins d'un quart de pas) ne rallonge pas.
        assert_eq!(s.bars_to_fit(0, TICKS_PER_BAR as f64 + 3.0), None);
        s.fit_to_sound(0, 3);
        assert_eq!(s.bars, 3);
        let ticks = |pad| -> Vec<u32> {
            s.notes
                .iter()
                .filter(|n| n.pad == pad)
                .map(|n| n.tick)
                .collect()
        };
        assert_eq!(ticks(0), vec![0], "le son long n'est lancé qu'une fois");
        assert_eq!(
            ticks(1),
            vec![96, TICKS_PER_BAR + 96, 2 * TICKS_PER_BAR + 96],
            "les autres pistes sont recopiées"
        );
        assert_eq!(s.bars_to_fit(0, long), None);
    }

    #[test]
    fn long_sequences_and_limits() {
        let mut s = Sequence::empty(1);
        s.add(Note {
            tick: 10,
            pad: 0,
            velocity: 90,
            pitch: 0,
        });
        s.set_bars(64);
        assert_eq!(s.notes.len(), 64);
        assert_eq!(s.notes.last().unwrap().tick, 63 * TICKS_PER_BAR + 10);
        s.set_bars(500);
        assert_eq!(s.bars, MAX_BARS);
        s.add(Note {
            tick: s.length_ticks(),
            pad: 0,
            velocity: 90,
            pitch: 0,
        }); // hors séquence : ignorée
        assert_eq!(s.notes.len(), 64);
    }

    #[test]
    fn unquantized_notes_and_quantize() {
        let mut s = Sequence::empty(1);
        s.add(Note {
            tick: 13,
            pad: 2,
            velocity: 80,
            pitch: 0,
        });
        s.add(Note {
            tick: 50,
            pad: 2,
            velocity: 120,
            pitch: 0,
        });
        s.add(Note {
            tick: 383,
            pad: 2,
            velocity: 100,
            pitch: 0,
        });
        assert_eq!(
            s.notes.iter().map(|n| n.tick).collect::<Vec<_>>(),
            vec![13, 50, 383]
        );
        s.quantize(Quantize::Sixteenth);
        // 13 -> 24, 50 -> 48, 383 -> 384 = début de boucle (0)
        assert_eq!(
            s.notes.iter().map(|n| n.tick).collect::<Vec<_>>(),
            vec![0, 24, 48]
        );
        assert_eq!(Quantize::SixteenthTriplet.apply(20, 384), 16);
        assert_eq!(Quantize::Off.apply(77, 384), 77);
    }

    #[test]
    fn velocity_editing() {
        let mut s = Sequence::empty(1);
        s.add(Note {
            tick: 0,
            pad: 0,
            velocity: 100,
            pitch: 0,
        });
        s.nudge_velocity(0, 0, 24, 40);
        assert_eq!(s.velocity_in(0, 0, 24), 127);
        s.nudge_velocity(0, 0, 24, -200);
        assert_eq!(s.velocity_in(0, 0, 24), 1);
    }

    #[test]
    fn song_order_expands_repeats() {
        let song = [
            SongStep {
                sequence: 0,
                repeats: 2,
            },
            SongStep {
                sequence: 1,
                repeats: 1,
            },
            SongStep {
                sequence: 9,
                repeats: 1,
            },
        ];
        assert_eq!(song_order(&song, 2), vec![0, 0, 1]);
    }

    #[test]
    fn remove_pad_drops_its_notes_and_shifts_the_next_tracks_up() {
        let mut s = Sequence::empty(1);
        s.set(0, 0, 100);
        s.set(1, 4, 90);
        s.set(2, 8, 80);
        s.set(3, 12, 70);
        s.remove_pad(1);
        assert_eq!(s.get(0, 0), 100);
        assert_eq!(s.get(1, 8), 80);
        assert_eq!(s.get(2, 12), 70);
        assert_eq!(s.get(1, 4), 0);
        assert!(s.notes.iter().all(|n| n.pad < 3));
    }

    #[test]
    fn pitched_notes_make_chords_and_survive_the_project_file() {
        let note = |tick, pitch| Note {
            tick,
            pad: 2,
            velocity: 90,
            pitch,
        };
        let mut s = Sequence::empty(1);
        s.add(note(0, 7));
        s.add(note(0, 0));
        s.add(note(5, 7));
        assert_eq!(s.notes.len(), 3);
        // Quantifier fusionne les doublons de même hauteur, pas l'accord.
        s.quantize(Quantize::Sixteenth);
        assert_eq!(s.notes, vec![note(0, 0), note(0, 7)]);
        assert_eq!(s.events(50.0)[1].pitch, 7);
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Sequence>(&json).unwrap(), s);
        // Un projet d'avant les hauteurs s'ouvre : les notes sont à la hauteur du pad.
        let old: Note = serde_json::from_str(r#"{"tick":0,"pad":2,"velocity":90}"#).unwrap();
        assert_eq!(old, note(0, 0));
    }
}
