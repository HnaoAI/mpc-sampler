//! Autotune : corrige la justesse d'une voix (ou d'un instrument qui joue une note à la fois)
//! en ramenant chaque note chantée sur la note la plus proche d'une gamme.
//!
//! 1. Détection de la hauteur toutes les 5 ms avec l'algorithme YIN (sur une copie du son
//!    ramenée vers 11 kHz : c'est largement assez pour des voix de 70 à 1000 Hz, et 16 fois
//!    moins de calcul).
//! 2. Pour chaque instant chanté, l'écart avec la note visée de la gamme. La « vitesse » lisse
//!    cette correction : 0 ms = la note saute tout de suite sur la bonne hauteur (l'effet
//!    robot bien connu), 100 ms et plus = la correction arrive en douceur, le vibrato reste.
//! 3. Changement de hauteur en TD-PSOLA : le son est découpé en grains d'une période (calés sur
//!    la hauteur détectée) puis recollés plus serrés ou plus espacés. La durée ne change pas et
//!    le timbre (les formants) de la voix est gardé, contrairement à une simple accélération.
//!
//! Les passages sans hauteur nette (souffle, consonnes, silence) sont recopiés tels quels.

/// Noms des 12 notes, en notation française.
pub const NOTES: [&str; 12] = [
    "Do", "Do#", "Ré", "Ré#", "Mi", "Fa", "Fa#", "Sol", "Sol#", "La", "La#", "Si",
];

/// Plage de hauteurs cherchée (Hz) : basse profonde à soprano aigu.
const F_MIN: f32 = 70.0;
const F_MAX: f32 = 1000.0;
/// Pas d'analyse (secondes).
const PAS_S: f32 = 0.005;
/// Seuil YIN : en dessous, le creux est une vraie période.
const SEUIL_YIN: f32 = 0.15;
/// Au-dessus de cette apériodicité, l'instant est considéré sans hauteur nette.
const APERIODIQUE: f32 = 0.35;

/// Gamme vers laquelle les notes sont ramenées.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Gamme {
    /// Les 12 notes : chaque note va sur le demi-ton le plus proche.
    #[default]
    Chromatique,
    Majeur,
    Mineur,
    MineurHarmonique,
    PentaMajeure,
    PentaMineure,
}

impl Gamme {
    pub const ALL: [Gamme; 6] = [
        Gamme::Chromatique,
        Gamme::Majeur,
        Gamme::Mineur,
        Gamme::MineurHarmonique,
        Gamme::PentaMajeure,
        Gamme::PentaMineure,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Gamme::Chromatique => "chromatique",
            Gamme::Majeur => "majeur",
            Gamme::Mineur => "mineur",
            Gamme::MineurHarmonique => "mineur harmonique",
            Gamme::PentaMajeure => "pentatonique majeure",
            Gamme::PentaMineure => "pentatonique mineure",
        }
    }

    /// Demi-tons de la gamme au-dessus de la tonique.
    pub fn intervalles(self) -> &'static [u8] {
        match self {
            Gamme::Chromatique => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            Gamme::Majeur => &[0, 2, 4, 5, 7, 9, 11],
            Gamme::Mineur => &[0, 2, 3, 5, 7, 8, 10],
            Gamme::MineurHarmonique => &[0, 2, 3, 5, 7, 8, 11],
            Gamme::PentaMajeure => &[0, 2, 4, 7, 9],
            Gamme::PentaMineure => &[0, 3, 5, 7, 10],
        }
    }
}

/// Réglages de l'autotune.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reglages {
    /// Tonique, 0 = Do … 11 = Si (sans effet en gamme chromatique).
    pub tonique: u8,
    pub gamme: Gamme,
    /// Temps de réponse de la correction : 0 = instantané (effet robot).
    pub vitesse_ms: f32,
    /// Part de la correction appliquée, de 0 (rien) à 1 (note juste).
    pub force: f32,
}

impl Default for Reglages {
    fn default() -> Self {
        Self {
            tonique: 0,
            gamme: Gamme::Chromatique,
            vitesse_ms: 20.0,
            force: 1.0,
        }
    }
}

impl Reglages {
    /// « La mineur », « chromatique »…
    pub fn tonalite_label(&self) -> String {
        tonalite_label(self.tonique, self.gamme)
    }
}

pub fn tonalite_label(tonique: u8, gamme: Gamme) -> String {
    if gamme == Gamme::Chromatique {
        "chromatique".into()
    } else {
        format!("{} {}", NOTES[tonique as usize % 12], gamme.label())
    }
}

/// Hauteur détectée toutes les `pas` échantillons (au taux d'origine).
#[derive(Clone, Debug)]
pub struct Analyse {
    pub sr: u32,
    pub pas: usize,
    /// Fréquence fondamentale (Hz) de chaque trame, `None` sans hauteur nette.
    pub f0: Vec<Option<f32>>,
    /// Niveau (RMS) de chaque trame.
    pub niveau: Vec<f32>,
}

pub fn midi_de(f: f32) -> f32 {
    69.0 + 12.0 * (f / 440.0).log2()
}

/// Note de la gamme (en numéro MIDI, entier) la plus proche de `midi`.
pub fn note_proche(midi: f32, tonique: u8, gamme: Gamme) -> f32 {
    let base = midi.floor() as i32;
    let mut best = base as f32;
    let mut best_d = f32::MAX;
    for n in base - 6..=base + 7 {
        let classe = (n - tonique as i32).rem_euclid(12) as u8;
        if gamme.intervalles().contains(&classe) {
            let d = (n as f32 - midi).abs();
            if d < best_d {
                best_d = d;
                best = n as f32;
            }
        }
    }
    best
}

/// Passe-bas biquad (Butterworth) appliqué en place.
pub(crate) fn passe_bas(x: &mut [f32], sr: f32, fc: f32) {
    let w0 = 2.0 * std::f32::consts::PI * fc / sr;
    let (s, c) = w0.sin_cos();
    let alpha = s / (2.0 * std::f32::consts::FRAC_1_SQRT_2);
    let a0 = 1.0 + alpha;
    let b0 = (1.0 - c) / 2.0 / a0;
    let b1 = (1.0 - c) / a0;
    let b2 = b0;
    let a1 = -2.0 * c / a0;
    let a2 = (1.0 - alpha) / a0;
    let (mut x1, mut x2, mut y1, mut y2) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for v in x.iter_mut() {
        let y = b0 * *v + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
        x2 = x1;
        x1 = *v;
        y2 = y1;
        y1 = y;
        *v = y;
    }
}

/// Détecte la hauteur du son toutes les 5 ms (YIN).
pub fn analyser(x: &[f32], sr: u32) -> Analyse {
    let dec = ((sr as f32 / 11_025.0).round() as usize).max(1);
    let fs = sr as f32 / dec as f32;
    let y: Vec<f32> = if dec > 1 {
        let mut f = x.to_vec();
        let fc = 0.4 * fs;
        passe_bas(&mut f, sr as f32, fc);
        passe_bas(&mut f, sr as f32, fc);
        f.into_iter().step_by(dec).collect()
    } else {
        x.to_vec()
    };
    let max_lag = (fs / F_MIN).ceil() as usize;
    let min_lag = ((fs / F_MAX).floor() as usize).max(2);
    let w = max_lag;
    let pas_d = ((fs * PAS_S).round() as usize).max(1);
    let pas = pas_d * dec;
    let trames = x.len().div_ceil(pas);
    // Copie complétée de zéros : chaque trame est centrée sur son instant.
    let moitie = (w + max_lag) / 2;
    let mut pad = vec![0.0f32; moitie];
    pad.extend_from_slice(&y);
    pad.resize(pad.len() + w + max_lag + 1, 0.0);

    let mut f0 = Vec::with_capacity(trames);
    let mut niveau = Vec::with_capacity(trames);
    let mut diff = vec![0.0f32; max_lag + 1];
    for i in 0..trames {
        let s = i * pas_d;
        let fr = &pad[s..s + w + max_lag + 1];
        let rms = (fr[..w].iter().map(|v| v * v).sum::<f32>() / w as f32).sqrt();
        niveau.push(rms);
        if rms < 1e-4 {
            f0.push(None);
            continue;
        }
        for (tau, d) in diff.iter_mut().enumerate().skip(1) {
            let mut acc = 0.0f32;
            for j in 0..w {
                let e = fr[j] - fr[j + tau];
                acc += e * e;
            }
            *d = acc;
        }
        // Différence normalisée cumulée (YIN, étape 3).
        diff[0] = 1.0;
        let mut cumul = 0.0f32;
        for (tau, d) in diff.iter_mut().enumerate().skip(1) {
            cumul += *d;
            *d = if cumul > 0.0 {
                *d * tau as f32 / cumul
            } else {
                1.0
            };
        }
        let mut tau_best = None;
        let mut tau = min_lag;
        while tau < max_lag {
            if diff[tau] < SEUIL_YIN {
                while tau + 1 < max_lag && diff[tau + 1] < diff[tau] {
                    tau += 1;
                }
                tau_best = Some(tau);
                break;
            }
            tau += 1;
        }
        let tau = tau_best.unwrap_or_else(|| {
            (min_lag..max_lag)
                .min_by(|&a, &b| diff[a].total_cmp(&diff[b]))
                .unwrap_or(min_lag)
        });
        if diff[tau] > APERIODIQUE {
            f0.push(None);
            continue;
        }
        // Interpolation parabolique autour du creux.
        let (a, b, c) = (diff[tau - 1], diff[tau], diff[tau + 1]);
        let den = a - 2.0 * b + c;
        let fin = if den.abs() > 1e-9 {
            (0.5 * (a - c) / den).clamp(-0.5, 0.5)
        } else {
            0.0
        };
        f0.push(Some(fs / (tau as f32 + fin)));
    }

    // Les trames trop faibles par rapport au passage le plus fort n'ont pas de hauteur fiable.
    let max_niv = niveau.iter().cloned().fold(0.0f32, f32::max);
    for (f, &n) in f0.iter_mut().zip(&niveau) {
        if n < max_niv * 0.03 {
            *f = None;
        }
    }
    nettoyer(&mut f0);
    Analyse {
        sr,
        pas,
        f0,
        niveau,
    }
}

/// Enlève les trames chantées isolées et lisse les sauts d'octave ponctuels (médiane sur 5).
fn nettoyer(f0: &mut [Option<f32>]) {
    let n = f0.len();
    let mut i = 0;
    while i < n {
        if f0[i].is_none() {
            i += 1;
            continue;
        }
        let debut = i;
        while i < n && f0[i].is_some() {
            i += 1;
        }
        if i - debut < 3 {
            for v in &mut f0[debut..i] {
                *v = None;
            }
            continue;
        }
        let run: Vec<f32> = f0[debut..i].iter().map(|v| v.unwrap()).collect();
        for k in 0..run.len() {
            let a = k.saturating_sub(2);
            let b = (k + 3).min(run.len());
            let mut w = run[a..b].to_vec();
            w.sort_by(f32::total_cmp);
            f0[debut + k] = Some(w[w.len() / 2]);
        }
    }
}

/// Correction (en demi-tons) à appliquer à chaque trame.
///
/// La « vitesse » lisse la hauteur chantée pour trouver le centre de la note : à 0 ms, chaque
/// instant est ramené pile sur la note (effet robot, vibrato effacé) ; plus lent, seul le
/// centre de la note est corrigé et le vibrato, plus rapide, reste autour de la note juste.
fn corrections(an: &Analyse, r: &Reglages) -> Vec<f32> {
    let pas_s = an.pas as f32 / an.sr as f32;
    let alpha = if r.vitesse_ms <= 0.5 {
        1.0
    } else {
        1.0 - (-pas_s / (r.vitesse_ms / 1000.0)).exp()
    };
    let force = r.force.clamp(0.0, 1.0);
    let mut out = Vec::with_capacity(an.f0.len());
    // Centre de la note (hauteur chantée lissée) et note visée.
    let mut centre: Option<f32> = None;
    let mut cible: Option<f32> = None;
    for f in &an.f0 {
        match f {
            Some(f) => {
                let m = midi_de(*f);
                let c = match centre {
                    Some(c) => c + alpha * (m - c),
                    None => m,
                };
                centre = Some(c);
                let proche = note_proche(c, r.tonique, r.gamme);
                // Petite hystérésis : une note tenue qui hésite entre deux notes ne saute pas
                // de l'une à l'autre.
                let t = match cible {
                    Some(t) if (c - t).abs() <= (c - proche).abs() + 0.3 => t,
                    _ => proche,
                };
                cible = Some(t);
                out.push((t - c) * force);
            }
            None => {
                centre = None;
                cible = None;
                out.push(0.0);
            }
        }
    }
    out
}

/// Hauteur de chaque trame (numéro MIDI avec décimales), avant et après correction, pour
/// l'affichage : `None` quand la trame n'a pas de hauteur nette.
pub fn courbe(an: &Analyse, r: &Reglages) -> Vec<Option<(f32, f32)>> {
    an.f0
        .iter()
        .zip(corrections(an, r))
        .map(|(f, c)| f.map(|f| (midi_de(f), midi_de(f) + c)))
        .collect()
}

/// Valeur de la trame à l'instant `t` (échantillons), interpolée entre deux trames.
fn interp(v: &[f32], pas: usize, t: f64) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let pos = t / pas as f64;
    let i = (pos.floor() as usize).min(v.len() - 1);
    let j = (i + 1).min(v.len() - 1);
    let fr = (pos - i as f64).clamp(0.0, 1.0) as f32;
    v[i] + (v[j] - v[i]) * fr
}

/// Ramène la voix de `x` sur les notes de la gamme. Même durée que l'entrée.
pub fn corriger(x: &[f32], sr: u32, r: &Reglages) -> Vec<f32> {
    let an = analyser(x, sr);
    corriger_avec(x, &an, r)
}

/// Comme [`corriger`], avec une analyse déjà faite.
pub fn corriger_avec(x: &[f32], an: &Analyse, r: &Reglages) -> Vec<f32> {
    let n = x.len();
    if n == 0 {
        return Vec::new();
    }
    let corr = corrections(an, r);
    let ratio: Vec<f32> = corr.iter().map(|c| 2f32.powf(c / 12.0)).collect();
    // Période (échantillons) de chaque trame ; 0 = pas de hauteur.
    let periode: Vec<f32> = an
        .f0
        .iter()
        .map(|f| f.map_or(0.0, |f| an.sr as f32 / f))
        .collect();
    let p_sourd = (an.sr as f32 / 200.0).max(4.0);

    // Repères d'analyse : un par période dans les passages chantés, toutes les 5 ms ailleurs.
    let mut marques: Vec<(f64, f32, f32)> = Vec::new(); // (instant, demi-grain, rapport)
    let mut t = 0.0f64;
    while t < n as f64 {
        let k = ((t / an.pas as f64).round() as usize).min(periode.len().saturating_sub(1));
        let (p, rt) = if periode.get(k).copied().unwrap_or(0.0) > 0.0 {
            // Interpolée seulement entre deux trames chantées.
            let k2 = (k + 1).min(periode.len() - 1);
            let p = if periode[k2] > 0.0 {
                interp(&periode, an.pas, t)
            } else {
                periode[k]
            };
            (p, interp(&ratio, an.pas, t))
        } else {
            (p_sourd, 1.0)
        };
        marques.push((t, p, rt));
        t += p as f64;
    }

    let mut out = vec![0.0f32; n];
    let mut ts = 0.0f64;
    let mut j = 0usize;
    while ts < n as f64 {
        while j + 1 < marques.len() && (marques[j + 1].0 - ts).abs() <= (marques[j].0 - ts).abs() {
            j += 1;
        }
        let (ta, p, rt) = marques[j];
        let half = p.round().max(1.0) as isize;
        let ca = ta.round() as isize;
        let cs = ts.round() as isize;
        for k in -half..=half {
            let src = ca + k;
            let dst = cs + k;
            if src < 0 || dst < 0 || src >= n as isize || dst >= n as isize {
                continue;
            }
            let w = 0.5 * (1.0 + (std::f32::consts::PI * k as f32 / half as f32).cos());
            out[dst as usize] += x[src as usize] * w;
        }
        ts += (p / rt.max(0.25)) as f64;
    }
    out
}

/// Écart moyen (cents) entre la voix et les notes de la gamme, pondéré par le niveau.
pub fn ecart_moyen_cents(an: &Analyse, tonique: u8, gamme: Gamme) -> Option<f32> {
    let mut acc = 0.0f32;
    let mut poids = 0.0f32;
    for (f, &n) in an.f0.iter().zip(&an.niveau) {
        if let Some(f) = f {
            let m = midi_de(*f);
            acc += (m - note_proche(m, tonique, gamme)).abs() * 100.0 * n;
            poids += n;
        }
    }
    (poids > 0.0).then(|| acc / poids)
}

/// Durée chantée (secondes) : les trames qui ont une hauteur nette.
pub fn duree_chantee(an: &Analyse) -> f32 {
    an.f0.iter().filter(|f| f.is_some()).count() as f32 * an.pas as f32 / an.sr as f32
}

/// Devine la tonalité (tonique + majeur ou mineur) des notes chantées, avec les profils de
/// Krumhansl-Kessler. `None` s'il y a moins d'une demi-seconde de chant.
pub fn detecter_tonalite(an: &Analyse) -> Option<(u8, Gamme)> {
    if duree_chantee(an) < 0.5 {
        return None;
    }
    let mut hist = [0.0f32; 12];
    for (f, &n) in an.f0.iter().zip(&an.niveau) {
        if let Some(f) = f {
            let classe = (midi_de(*f).round() as i32).rem_euclid(12) as usize;
            hist[classe] += n;
        }
    }
    let (ton, gamme, _) = tonalite_du_profil(&hist);
    Some((ton, gamme))
}

/// Tonalité (tonique, majeur ou mineur) la plus proche d'un histogramme des 12 notes, et sa
/// corrélation (1 = profil parfait), avec les profils de Krumhansl-Kessler.
pub fn tonalite_du_profil(hist: &[f32; 12]) -> (u8, Gamme, f32) {
    const MAJ: [f32; 12] = [
        6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
    ];
    const MIN: [f32; 12] = [
        6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
    ];
    let correl = |profil: &[f32; 12], ton: usize| {
        let mx = hist.iter().sum::<f32>() / 12.0;
        let my = profil.iter().sum::<f32>() / 12.0;
        let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
        for i in 0..12 {
            let a = hist[(i + ton) % 12] - mx;
            let b = profil[i] - my;
            sxy += a * b;
            sxx += a * a;
            syy += b * b;
        }
        sxy / (sxx * syy).sqrt().max(1e-12)
    };
    let mut best = (0u8, Gamme::Majeur, f32::MIN);
    for ton in 0..12 {
        for (profil, gamme) in [(&MAJ, Gamme::Majeur), (&MIN, Gamme::Mineur)] {
            let c = correl(profil, ton);
            if c > best.2 {
                best = (ton as u8, gamme, c);
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: u32 = 44_100;

    /// Voix de synthèse : dent de scie (riche en harmoniques) dont la hauteur suit `f(t)`,
    /// passée dans deux « formants » pour ressembler un peu à une voyelle.
    fn voix(duree: f32, f: impl Fn(f32) -> f32) -> Vec<f32> {
        let n = (duree * SR as f32) as usize;
        let mut phase = 0.0f32;
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let t = i as f32 / SR as f32;
            phase = (phase + f(t) / SR as f32).fract();
            out.push(0.4 * (2.0 * phase - 1.0));
        }
        passe_bas(&mut out, SR as f32, 2500.0);
        out
    }

    fn hauteur_mediane(x: &[f32], debut: f32, fin: f32) -> f32 {
        let an = analyser(x, SR);
        let a = (debut * SR as f32) as usize / an.pas;
        let b = ((fin * SR as f32) as usize / an.pas).min(an.f0.len());
        let mut v: Vec<f32> = an.f0[a..b].iter().flatten().copied().collect();
        assert!(!v.is_empty(), "aucune hauteur détectée");
        v.sort_by(f32::total_cmp);
        v[v.len() / 2]
    }

    #[test]
    fn detecte_la_hauteur_d_une_voix() {
        for f in [98.0, 220.0, 440.0, 800.0] {
            let x = voix(0.6, |_| f);
            let h = hauteur_mediane(&x, 0.1, 0.5);
            assert!((h / f - 1.0).abs() < 0.01, "attendu {f} Hz, trouvé {h}");
        }
    }

    #[test]
    fn le_silence_reste_silencieux_et_la_duree_ne_change_pas() {
        let x = vec![0.0f32; 20_000];
        let y = corriger(&x, SR, &Reglages::default());
        assert_eq!(y.len(), x.len());
        assert!(y.iter().all(|v| v.abs() < 1e-9));
    }

    #[test]
    fn note_proche_respecte_la_gamme() {
        // La3 = 57 ; en Do majeur, La# (58) n'existe pas.
        assert_eq!(note_proche(57.4, 0, Gamme::Chromatique), 57.0);
        assert_eq!(note_proche(57.6, 0, Gamme::Chromatique), 58.0);
        assert_eq!(note_proche(57.6, 0, Gamme::Majeur), 57.0);
        assert_eq!(note_proche(58.6, 0, Gamme::Majeur), 59.0);
        // Do pentatonique mineure : Do Mib Fa Sol Sib.
        assert_eq!(note_proche(61.2, 0, Gamme::PentaMineure), 60.0);
    }

    #[test]
    fn une_note_fausse_est_ramenee_sur_le_demi_ton_juste() {
        // 230 Hz : entre La (220) et La# (233,08), plus près de La#.
        let x = voix(1.0, |_| 230.0);
        let reg = Reglages {
            vitesse_ms: 0.0,
            ..Reglages::default()
        };
        let y = corriger(&x, SR, &reg);
        assert_eq!(y.len(), x.len());
        let h = hauteur_mediane(&y, 0.2, 0.9);
        assert!((h / 233.08 - 1.0).abs() < 0.004, "chromatique : {h} Hz");
        // En Do majeur, La# n'existe pas : la note descend sur La.
        let y = corriger(
            &x,
            SR,
            &Reglages {
                gamme: Gamme::Majeur,
                ..reg
            },
        );
        let h = hauteur_mediane(&y, 0.2, 0.9);
        assert!((h / 220.0 - 1.0).abs() < 0.004, "Do majeur : {h} Hz");
        // Le niveau reste du même ordre (pas de trou ni d'explosion).
        let rms = |v: &[f32]| (v.iter().map(|s| s * s).sum::<f32>() / v.len() as f32).sqrt();
        let g = rms(&y) / rms(&x);
        assert!((0.7..1.3).contains(&g), "niveau ×{g}");
    }

    #[test]
    fn vitesse_zero_aplatit_le_vibrato_et_force_zero_ne_change_rien() {
        // Note de 300 Hz avec un vibrato de ±40 cents à 5 Hz.
        let x = voix(1.5, |t| {
            300.0 * 2f32.powf(0.4 * (2.0 * std::f32::consts::PI * 5.0 * t).sin() / 12.0)
        });
        let an = analyser(&x, SR);
        let avant = ecart_moyen_cents(&an, 0, Gamme::Chromatique).unwrap();
        let y = corriger(
            &x,
            SR,
            &Reglages {
                vitesse_ms: 0.0,
                ..Reglages::default()
            },
        );
        let apres = ecart_moyen_cents(&analyser(&y, SR), 0, Gamme::Chromatique).unwrap();
        assert!(apres < avant * 0.4, "écart {avant:.1} → {apres:.1} cents");

        let y = corriger(
            &x,
            SR,
            &Reglages {
                force: 0.0,
                ..Reglages::default()
            },
        );
        let err: f32 = x
            .iter()
            .zip(&y)
            .skip(2000)
            .take(x.len() - 4000)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        assert!(err < 0.05, "force 0 : écart max {err}");
    }

    #[test]
    fn devine_la_tonalite_d_une_melodie() {
        // Mélodie en La mineur qui insiste sur La, Do et Mi.
        let notes = [57, 60, 64, 62, 60, 59, 57, 64, 65, 64, 62, 60, 57, 57];
        let duree = 0.25;
        let x = voix(notes.len() as f32 * duree, |t| {
            let k = ((t / duree) as usize).min(notes.len() - 1);
            440.0 * 2f32.powf((notes[k] as f32 - 69.0) / 12.0)
        });
        let an = analyser(&x, SR);
        assert_eq!(detecter_tonalite(&an), Some((9, Gamme::Mineur)));
    }
}
