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

/// Nombre de bandes de l'égaliseur d'un pad.
pub const EQ_BANDS: usize = 4;
/// Gain maximal d'une bande, en dB (dans les deux sens).
pub const EQ_MAX_DB: f32 = 15.0;

/// Forme d'une bande d'égaliseur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EqShape {
    /// Plateau grave : tout ce qui est sous la fréquence monte ou descend.
    LowShelf,
    /// Cloche : seule une zone autour de la fréquence monte ou descend.
    Peak,
    /// Plateau aigu : tout ce qui est au-dessus de la fréquence monte ou descend.
    HighShelf,
}

/// Une bande : nom, forme, plage de fréquences et réglage par défaut.
pub struct EqBandInfo {
    pub name: &'static str,
    pub shape: EqShape,
    pub min_hz: f32,
    pub max_hz: f32,
    pub default_hz: f32,
}

pub const EQ_BAND_INFO: [EqBandInfo; EQ_BANDS] = [
    EqBandInfo {
        name: "Graves",
        shape: EqShape::LowShelf,
        min_hz: 30.0,
        max_hz: 400.0,
        default_hz: 100.0,
    },
    EqBandInfo {
        name: "Bas-médiums",
        shape: EqShape::Peak,
        min_hz: 100.0,
        max_hz: 2_000.0,
        default_hz: 400.0,
    },
    EqBandInfo {
        name: "Hauts-médiums",
        shape: EqShape::Peak,
        min_hz: 500.0,
        max_hz: 8_000.0,
        default_hz: 2_500.0,
    },
    EqBandInfo {
        name: "Aigus",
        shape: EqShape::HighShelf,
        min_hz: 2_000.0,
        max_hz: 16_000.0,
        default_hz: 8_000.0,
    },
];

/// Réglage d'une bande.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EqBand {
    pub gain_db: f32,
    pub freq_hz: f32,
    /// Largeur des cloches (Q) : petit = large, grand = étroit. Ignoré pour les plateaux.
    pub q: f32,
}

/// Égaliseur 4 bandes d'un pad (plateau grave, deux cloches, plateau aigu).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct EqParams {
    /// Égaliseur actif. Éteint, le son passe sans aucun changement.
    pub on: bool,
    pub bands: [EqBand; EQ_BANDS],
}

impl Default for EqParams {
    fn default() -> Self {
        Self {
            on: true,
            bands: std::array::from_fn(|i| EqBand {
                gain_db: 0.0,
                freq_hz: EQ_BAND_INFO[i].default_hz,
                q: 1.0,
            }),
        }
    }
}

impl EqParams {
    /// Vrai si l'égaliseur ne change rien au son (éteint ou toutes les bandes à 0 dB).
    pub fn is_flat(&self) -> bool {
        !self.on || self.bands.iter().all(|b| b.gain_db.abs() < 0.05)
    }

    /// Remet toutes les bandes à plat (fréquences et largeurs d'origine).
    pub fn reset(&mut self) {
        let on = self.on;
        *self = Self::default();
        self.on = on;
    }

    /// Gain total en dB à la fréquence `hz` (pour tracer la courbe).
    pub fn response_db(&self, hz: f32, sample_rate: u32) -> f32 {
        if !self.on {
            return 0.0;
        }
        (0..EQ_BANDS)
            .map(|i| Biquad::for_band(i, &self.bands[i], sample_rate).magnitude_db(hz, sample_rate))
            .sum()
    }
}

/// Filtre biquadratique (formules RBJ), forme directe transposée II.
#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Default for Biquad {
    fn default() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: 0.0,
            z2: 0.0,
        }
    }
}

impl Biquad {
    fn for_band(i: usize, band: &EqBand, sample_rate: u32) -> Self {
        let info = &EQ_BAND_INFO[i];
        let sr = sample_rate as f32;
        let f = band.freq_hz.clamp(info.min_hz, info.max_hz).min(sr * 0.45);
        let a = 10f32.powf(band.gain_db.clamp(-EQ_MAX_DB, EQ_MAX_DB) / 40.0);
        let w = 2.0 * PI * f / sr;
        let (sw, cw) = w.sin_cos();
        let (b0, b1, b2, a0, a1, a2) = match info.shape {
            EqShape::Peak => {
                let alpha = sw / (2.0 * band.q.clamp(0.3, 8.0));
                (
                    1.0 + alpha * a,
                    -2.0 * cw,
                    1.0 - alpha * a,
                    1.0 + alpha / a,
                    -2.0 * cw,
                    1.0 - alpha / a,
                )
            }
            EqShape::LowShelf | EqShape::HighShelf => {
                // Pente de plateau S = 1 (la plus raide sans bosse).
                let alpha = sw / 2.0 * std::f32::consts::SQRT_2;
                let sa = 2.0 * a.sqrt() * alpha;
                if info.shape == EqShape::LowShelf {
                    (
                        a * ((a + 1.0) - (a - 1.0) * cw + sa),
                        2.0 * a * ((a - 1.0) - (a + 1.0) * cw),
                        a * ((a + 1.0) - (a - 1.0) * cw - sa),
                        (a + 1.0) + (a - 1.0) * cw + sa,
                        -2.0 * ((a - 1.0) + (a + 1.0) * cw),
                        (a + 1.0) + (a - 1.0) * cw - sa,
                    )
                } else {
                    (
                        a * ((a + 1.0) + (a - 1.0) * cw + sa),
                        -2.0 * a * ((a - 1.0) + (a + 1.0) * cw),
                        a * ((a + 1.0) + (a - 1.0) * cw - sa),
                        (a + 1.0) - (a - 1.0) * cw + sa,
                        2.0 * ((a - 1.0) - (a + 1.0) * cw),
                        (a + 1.0) - (a - 1.0) * cw - sa,
                    )
                }
            }
        };
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    /// Gain en dB de ce filtre à la fréquence `hz`.
    pub fn magnitude_db(&self, hz: f32, sample_rate: u32) -> f32 {
        let w = 2.0 * PI * hz / sample_rate as f32;
        let (s1, c1) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        let (nr, ni) = (
            self.b0 + self.b1 * c1 + self.b2 * c2,
            -(self.b1 * s1 + self.b2 * s2),
        );
        let (dr, di) = (
            1.0 + self.a1 * c1 + self.a2 * c2,
            -(self.a1 * s1 + self.a2 * s2),
        );
        10.0 * ((nr * nr + ni * ni) / (dr * dr + di * di))
            .max(1e-12)
            .log10()
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Égaliseur d'un pad, prêt à traiter le son. Garde son état quand on tourne les réglages
/// (pas de clic pendant qu'on règle).
#[derive(Clone, Copy, Debug, Default)]
pub struct Eq {
    bands: [Biquad; EQ_BANDS],
    active: bool,
}

impl Eq {
    pub fn set(&mut self, params: &EqParams, sample_rate: u32) {
        let was = self.active;
        self.active = !params.is_flat();
        for (i, b) in self.bands.iter_mut().enumerate() {
            let (z1, z2) = (b.z1, b.z2);
            *b = Biquad::for_band(i, &params.bands[i], sample_rate);
            if was {
                b.z1 = z1;
                b.z2 = z2;
            }
        }
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        if !self.active {
            return x;
        }
        self.bands.iter_mut().fold(x, |y, b| b.process(y))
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

    fn eq_rms(eq: &mut Eq, freq: f32, sr: u32) -> f32 {
        let n = sr as usize / 2;
        let mut acc = 0.0;
        for i in 0..n {
            let y = eq.process((2.0 * PI * freq * i as f32 / sr as f32).sin());
            if i > n / 2 {
                acc += y * y;
            }
        }
        (acc / (n / 2) as f32).sqrt() * std::f32::consts::SQRT_2
    }

    #[test]
    fn eq_flat_changes_nothing() {
        let mut eq = Eq::default();
        eq.set(&EqParams::default(), 44_100);
        assert_eq!(eq.process(0.37), 0.37);
        assert!(EqParams::default().response_db(1_000.0, 44_100).abs() < 0.01);
    }

    #[test]
    fn eq_bands_boost_and_cut_where_expected() {
        let sr = 44_100;
        let mut p = EqParams::default();
        p.bands[0].gain_db = 12.0; // graves +12
        p.bands[3].gain_db = -12.0; // aigus -12
        let mut eq = Eq::default();
        eq.set(&p, sr);
        let db = |x: f32| 20.0 * x.log10();
        let low = db(eq_rms(&mut eq, 40.0, sr));
        assert!((low - 12.0).abs() < 1.0, "graves {low}");
        let mut eq = Eq::default();
        eq.set(&p, sr);
        let mid = db(eq_rms(&mut eq, 1_000.0, sr));
        assert!(mid.abs() < 1.5, "médiums {mid}");
        let mut eq = Eq::default();
        eq.set(&p, sr);
        let high = db(eq_rms(&mut eq, 15_000.0, sr));
        assert!((high + 12.0).abs() < 1.5, "aigus {high}");
        // La courbe affichée dit la même chose que le son.
        assert!((p.response_db(40.0, sr) - low).abs() < 0.5);

        let mut p = EqParams::default();
        p.bands[1].gain_db = 9.0;
        assert!((p.response_db(400.0, sr) - 9.0).abs() < 0.1);
        assert!(p.response_db(40.0, sr) < 1.0);
        assert!(p.response_db(10_000.0, sr) < 1.0);
        p.on = false;
        assert_eq!(p.response_db(400.0, sr), 0.0);
        assert!(p.is_flat());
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
