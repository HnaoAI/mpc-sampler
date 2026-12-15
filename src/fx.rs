//! Filtres et effets : filtre d'état variable par pad, réverbération (type Freeverb) et delay stéréo.

use std::f32::consts::PI;

/// Type de filtre d'un pad.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FilterType {
    #[default]
    Off,
    LowPass,
    HighPass,
    BandPass,
}

impl FilterType {
    pub const ALL: [FilterType; 4] = [
        FilterType::Off,
        FilterType::LowPass,
        FilterType::HighPass,
        FilterType::BandPass,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Aucun",
            Self::LowPass => "Passe-bas",
            Self::HighPass => "Passe-haut",
            Self::BandPass => "Passe-bande",
        }
    }
}

/// Filtre d'état variable 12 dB/octave (topologie « TPT »), stable même si on le module.
#[derive(Clone, Copy, Debug, Default)]
pub struct Svf {
    kind: FilterType,
    a1: f32,
    a2: f32,
    a3: f32,
    k: f32,
    ic1: f32,
    ic2: f32,
}

impl Svf {
    /// `resonance` de 0 (aucune) à 1 (très forte, sans auto-oscillation).
    pub fn set(&mut self, kind: FilterType, cutoff_hz: f32, resonance: f32, sample_rate: u32) {
        let nyq = sample_rate as f32 * 0.49;
        let g = (PI * cutoff_hz.clamp(20.0, nyq) / sample_rate as f32).tan();
        let q = 0.5 + resonance.clamp(0.0, 1.0) * 11.5;
        self.k = 1.0 / q;
        self.a1 = 1.0 / (1.0 + g * (g + self.k));
        self.a2 = g * self.a1;
        self.a3 = g * self.a2;
        if kind != self.kind {
            self.ic1 = 0.0;
            self.ic2 = 0.0;
        }
        self.kind = kind;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        if self.kind == FilterType::Off {
            return x;
        }
        let v3 = x - self.ic2;
        let v1 = self.a1 * self.ic1 + self.a2 * v3;
        let v2 = self.ic2 + self.a2 * self.ic1 + self.a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        match self.kind {
            FilterType::LowPass => v2,
            FilterType::BandPass => v1,
            FilterType::HighPass => x - self.k * v1 - v2,
            FilterType::Off => x,
        }
    }
}

struct Comb {
    buf: Vec<f32>,
    idx: usize,
    store: f32,
}

impl Comb {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(1)],
            idx: 0,
            store: 0.0,
        }
    }
    #[inline]
    fn process(&mut self, x: f32, feedback: f32, damp: f32) -> f32 {
        let out = self.buf[self.idx];
        self.store = out * (1.0 - damp) + self.store * damp;
        self.buf[self.idx] = x + self.store * feedback;
        self.idx = (self.idx + 1) % self.buf.len();
        out
    }
}

struct Allpass {
    buf: Vec<f32>,
    idx: usize,
}

impl Allpass {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(1)],
            idx: 0,
        }
    }
    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let b = self.buf[self.idx];
        self.buf[self.idx] = x + b * 0.5;
        self.idx = (self.idx + 1) % self.buf.len();
        b - x
    }
}

/// Réverbération stéréo d'après l'algorithme public Freeverb (Jezar, 2000).
pub struct Reverb {
    combs: [Vec<Comb>; 2],
    allpasses: [Vec<Allpass>; 2],
}

impl Reverb {
    pub fn new(sample_rate: u32) -> Self {
        const COMBS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
        const ALLPASSES: [usize; 4] = [556, 441, 341, 225];
        const SPREAD: usize = 23;
        let scale = |n: usize| (n as f32 * sample_rate as f32 / 44_100.0) as usize;
        let side = |off: usize| {
            (
                COMBS.iter().map(|&n| Comb::new(scale(n + off))).collect(),
                ALLPASSES
                    .iter()
                    .map(|&n| Allpass::new(scale(n + off)))
                    .collect(),
            )
        };
        let (cl, al) = side(0);
        let (cr, ar) = side(SPREAD);
        Self {
            combs: [cl, cr],
            allpasses: [al, ar],
        }
    }

    /// `size` 0..1 (taille de la pièce), `damp` 0..1 (aigus absorbés). Renvoie le signal réverbéré (gauche, droite).
    #[inline]
    pub fn process(&mut self, x: f32, size: f32, damp: f32) -> (f32, f32) {
        let feedback = 0.7 + 0.28 * size.clamp(0.0, 1.0);
        let damp = 0.4 * damp.clamp(0.0, 1.0);
        let input = x * 0.015;
        let mut out = [0.0f32; 2];
        for (ch, o) in out.iter_mut().enumerate() {
            let mut acc = 0.0;
            for c in self.combs[ch].iter_mut() {
                acc += c.process(input, feedback, damp);
            }
            for a in self.allpasses[ch].iter_mut() {
                acc = a.process(acc);
            }
            *o = acc;
        }
        (out[0], out[1])
    }
}

/// Division rythmique du delay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DelayDivision {
    Quarter,
    DottedEighth,
    #[default]
    Eighth,
    Sixteenth,
}

impl DelayDivision {
    pub const ALL: [DelayDivision; 4] = [
        Self::Quarter,
        Self::DottedEighth,
        Self::Eighth,
        Self::Sixteenth,
    ];

    /// Durée en noires.
    pub fn beats(self) -> f32 {
        match self {
            Self::Quarter => 1.0,
            Self::DottedEighth => 0.75,
            Self::Eighth => 0.5,
            Self::Sixteenth => 0.25,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Quarter => "1/4",
            Self::DottedEighth => "1/8 pointée",
            Self::Eighth => "1/8",
            Self::Sixteenth => "1/16",
        }
    }
}

/// Delay stéréo « ping-pong » (les répétitions alternent gauche / droite).
pub struct Delay {
    buf: [Vec<f32>; 2],
    idx: usize,
}

impl Delay {
    /// Jusqu'à 2 secondes de retard.
    pub fn new(sample_rate: u32) -> Self {
        let n = sample_rate as usize * 2;
        Self {
            buf: [vec![0.0; n], vec![0.0; n]],
            idx: 0,
        }
    }

    #[inline]
    pub fn process(&mut self, x: f32, delay_samples: usize, feedback: f32) -> (f32, f32) {
        let n = self.buf[0].len();
        let d = delay_samples.clamp(1, n - 1);
        let read = (self.idx + n - d) % n;
        let (l, r) = (self.buf[0][read], self.buf[1][read]);
        let fb = feedback.clamp(0.0, 0.9);
        self.buf[0][self.idx] = x + r * fb;
        self.buf[1][self.idx] = l * fb;
        self.idx = (self.idx + 1) % n;
        (l, r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms_of_sine(f: &mut Svf, freq: f32, sr: u32) -> f32 {
        let n = sr as usize;
        let mut acc = 0.0;
        for i in 0..n {
            let y = f.process((2.0 * PI * freq * i as f32 / sr as f32).sin());
            if i > n / 2 {
                acc += y * y;
            }
        }
        (acc / (n / 2) as f32).sqrt()
    }

    #[test]
    fn lowpass_and_highpass_do_their_job() {
        let sr = 48_000;
        let mut lp = Svf::default();
        lp.set(FilterType::LowPass, 500.0, 0.0, sr);
        assert!(rms_of_sine(&mut lp, 100.0, sr) > 0.6);
        let mut lp = Svf::default();
        lp.set(FilterType::LowPass, 500.0, 0.0, sr);
        assert!(rms_of_sine(&mut lp, 8000.0, sr) < 0.02);
        let mut hp = Svf::default();
        hp.set(FilterType::HighPass, 2000.0, 0.0, sr);
        assert!(rms_of_sine(&mut hp, 100.0, sr) < 0.01);
    }

    #[test]
    fn reverb_has_a_decaying_tail() {
        let mut r = Reverb::new(44_100);
        let mut energy_early = 0.0;
        let mut energy_late = 0.0;
        for i in 0..88_200 {
            let (l, rr) = r.process(if i == 0 { 1.0 } else { 0.0 }, 0.5, 0.5);
            let e = l * l + rr * rr;
            if (2_000..20_000).contains(&i) {
                energy_early += e;
            } else if i >= 70_000 {
                energy_late += e;
            }
        }
        assert!(energy_early > 0.0 && energy_late < energy_early * 0.1);
    }

    #[test]
    fn delay_repeats_at_the_right_time() {
        let mut d = Delay::new(1000);
        let mut hits = Vec::new();
        for i in 0..400 {
            let (l, r) = d.process(if i == 0 { 1.0 } else { 0.0 }, 100, 0.5);
            if l.abs() > 1e-6 || r.abs() > 1e-6 {
                hits.push(i);
            }
        }
        assert_eq!(hits, vec![100, 200, 300]);
    }
}
