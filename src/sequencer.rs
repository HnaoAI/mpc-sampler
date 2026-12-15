//! Horloge et séquenceur façon MPC60 : 96 PPQN, swing 50–75 % sur les doubles-croches.
//!
//! Le swing ne retarde que la 2e double-croche de chaque croche : à S %, elle tombe à
//! 48 × S / 100 ticks après le début de la croche (24 = droit, 32 = triolet à 66 %, 36 à 75 %).

use anyhow::{bail, Context, Result};

/// Pulsations par noire de l'horloge.
pub const PPQN: u32 = 96;
/// Une double-croche = 1 pas de la grille.
pub const TICKS_PER_STEP: u32 = PPQN / 4;
/// Pas par mesure (4/4).
pub const STEPS_PER_BAR: usize = 16;
/// Nombre de pads, comme sur la machine.
pub const NUM_PADS: usize = 16;

pub const SWING_MIN: f32 = 50.0;
pub const SWING_MAX: f32 = 75.0;

/// Une ligne de la grille : un pad et une vélocité par pas (0 = silence, 1..=127).
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub pad: usize,
    pub steps: Vec<u8>,
}

/// Une boucle de `bars` mesures.
#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    pub bars: usize,
    pub tracks: Vec<Track>,
}

/// Un déclenchement à un tick donné de la boucle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub tick: u32,
    pub pad: usize,
    pub velocity: u8,
}

/// Position en ticks du pas `step`, avec le swing appliqué.
pub fn step_tick(step: usize, swing_percent: f32) -> u32 {
    let swing = swing_percent.clamp(SWING_MIN, SWING_MAX);
    let eighth_start = (step as u32 / 2) * 2 * TICKS_PER_STEP;
    if (step as u32).is_multiple_of(2) {
        eighth_start
    } else {
        eighth_start + (2.0 * TICKS_PER_STEP as f32 * swing / 100.0).round() as u32
    }
}

/// Nombre d'échantillons audio par tick d'horloge.
pub fn samples_per_tick(sample_rate: u32, bpm: f32) -> f64 {
    sample_rate as f64 * 60.0 / (bpm as f64 * PPQN as f64)
}

impl Pattern {
    pub fn empty(bars: usize) -> Self {
        Self {
            bars,
            tracks: Vec::new(),
        }
    }

    pub fn steps(&self) -> usize {
        self.bars * STEPS_PER_BAR
    }

    pub fn length_ticks(&self) -> u32 {
        self.steps() as u32 * TICKS_PER_STEP
    }

    /// Les déclenchements de la boucle, triés par tick.
    pub fn events(&self, swing_percent: f32) -> Vec<Event> {
        let mut ev: Vec<Event> = self
            .tracks
            .iter()
            .flat_map(|t| {
                t.steps
                    .iter()
                    .enumerate()
                    .take(self.steps())
                    .filter(|(_, &v)| v > 0)
                    .map(move |(i, &v)| Event {
                        tick: step_tick(i, swing_percent),
                        pad: t.pad,
                        velocity: v,
                    })
            })
            .collect();
        ev.sort_by_key(|e| (e.tick, e.pad));
        ev
    }

    /// Lit une grille texte. Une ligne par piste : numéro de pad (1 à 16), puis un caractère
    /// par pas : `x` = coup, `X` = accent, `.` ou `-` = silence. Les espaces et `|` sont ignorés,
    /// `#` commence un commentaire. Le nombre de mesures se déduit de la ligne la plus longue.
    ///
    /// ```text
    /// # pad  |1 . . . 2 . . . 3 . . . 4 . . . |
    /// 1       x . . . . . . x . . x . . . . .
    /// 2       . . . . X . . . . . . . X . . .
    /// 3       x . x . x . x . x . x . x . x .
    /// ```
    pub fn parse(text: &str) -> Result<Self> {
        let mut tracks = Vec::new();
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
            tracks.push(Track {
                pad: pad - 1,
                steps,
            });
        }
        let longest = tracks.iter().map(|t| t.steps.len()).max().unwrap_or(0);
        let bars = longest.div_ceil(STEPS_PER_BAR).max(1);
        for t in tracks.iter_mut() {
            t.steps.resize(bars * STEPS_PER_BAR, 0);
        }
        Ok(Self { bars, tracks })
    }

    /// Écrit la grille au format texte lu par [`Pattern::parse`] (une ligne par piste non vide).
    pub fn to_text(&self) -> String {
        let mut out =
            String::from("# pad  x = coup, X = accent, . = silence, | = barre de mesure\n");
        for t in &self.tracks {
            if t.steps.iter().all(|&v| v == 0) {
                continue;
            }
            out.push_str(&format!("{:<3}", t.pad + 1));
            for (i, &v) in t.steps.iter().enumerate() {
                if i > 0 && i % STEPS_PER_BAR == 0 {
                    out.push_str(" |");
                }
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

    /// Vélocité du pas `step` pour le pad `pad` (0 si absent).
    pub fn get(&self, pad: usize, step: usize) -> u8 {
        self.tracks
            .iter()
            .find(|t| t.pad == pad)
            .and_then(|t| t.steps.get(step).copied())
            .unwrap_or(0)
    }

    /// Fixe la vélocité d'un pas, en créant la piste si besoin.
    pub fn set(&mut self, pad: usize, step: usize, velocity: u8) {
        let len = self.steps();
        if step >= len {
            return;
        }
        let idx = match self.tracks.iter().position(|t| t.pad == pad) {
            Some(i) => i,
            None => {
                self.tracks.push(Track {
                    pad,
                    steps: vec![0; len],
                });
                self.tracks.len() - 1
            }
        };
        self.tracks[idx].steps[step] = velocity.min(127);
    }

    /// Change le nombre de mesures. En allongeant, les mesures existantes sont recopiées.
    pub fn set_bars(&mut self, bars: usize) {
        let bars = bars.clamp(1, 4);
        let old = self.steps();
        let new = bars * STEPS_PER_BAR;
        for t in self.tracks.iter_mut() {
            t.steps.resize(old, 0);
            t.steps = (0..new).map(|i| t.steps[i % old]).collect();
        }
        self.bars = bars;
    }

    /// Boucle de démonstration sur 1 mesure : grosse caisse (pad 1), caisse claire (2), charleston (3).
    pub fn demo() -> Self {
        Self::parse(
            "1 x . . . . . . x . . x . . . . .\n\
             2 . . . . X . . . . . . . X . . x\n\
             3 x . x x x . x . x . x x x . x .",
        )
        .expect("pattern de démo valide")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swing_positions_match_the_mpc_definition() {
        assert_eq!(step_tick(0, 50.0), 0);
        assert_eq!(step_tick(1, 50.0), 24); // droit
        assert_eq!(step_tick(1, 66.0), 32); // triolet
        assert_eq!(step_tick(1, 75.0), 36); // maximum
        assert_eq!(step_tick(1, 90.0), 36); // borné à 75 %
        assert_eq!(step_tick(2, 66.0), 48); // les temps pairs ne bougent pas
        assert_eq!(step_tick(3, 66.0), 80);
    }

    #[test]
    fn tick_duration_at_90_bpm() {
        // 90 BPM, 48 kHz : une noire = 32 000 échantillons = 96 ticks.
        assert!((samples_per_tick(48_000, 90.0) * 96.0 - 32_000.0).abs() < 1e-6);
    }

    #[test]
    fn parse_grid_and_events() {
        let p = Pattern::parse("1 x...|x...\n# commentaire\n2 ..X.").unwrap();
        assert_eq!(p.bars, 1);
        assert_eq!(p.tracks[0].pad, 0);
        let ev = p.events(50.0);
        assert_eq!(
            ev,
            vec![
                Event {
                    tick: 0,
                    pad: 0,
                    velocity: 100
                },
                Event {
                    tick: 48,
                    pad: 1,
                    velocity: 127
                },
                Event {
                    tick: 96,
                    pad: 0,
                    velocity: 100
                },
            ]
        );
        assert!(Pattern::parse("17 x").is_err());
        assert!(Pattern::parse("1 xo").is_err());
    }

    #[test]
    fn text_round_trip_and_editing() {
        let mut p = Pattern::demo();
        let again = Pattern::parse(&p.to_text()).unwrap();
        assert_eq!(again, p);
        p.set(5, 3, 127);
        assert_eq!(p.get(5, 3), 127);
        p.set_bars(2);
        assert_eq!(p.steps(), 32);
        assert_eq!(p.get(5, 19), 127); // la mesure 1 est recopiée dans la mesure 2
        p.set_bars(1);
        assert_eq!(p.get(5, 3), 127);
    }

    #[test]
    fn two_bar_pattern_length() {
        let p = Pattern::parse(&format!("1 {}", "x".repeat(20))).unwrap();
        assert_eq!(p.bars, 2);
        assert_eq!(p.length_ticks(), 2 * 4 * PPQN);
    }
}
