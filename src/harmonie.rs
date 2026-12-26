//! Harmoniser deux sons pour les jouer ensemble : le second prend le tempo et la tonalité du
//! premier (la référence), qui ne change pas.
//!
//! 1. **Tempo** : celui de [`tempo::estimate_bpm`]. Un son à 172 BPM va avec une boucle à 88 BPM
//!    en le comptant à 86 : on choisit entre le tempo, son double et sa moitié ce qui étire le
//!    moins ([`facteur_octave`]).
//! 2. **Tonalité** : l'autotune suit une note à la fois ; un sample contient des accords, une
//!    basse, une batterie. On prend donc les pics du spectre (80 à 2000 Hz), on en tire le
//!    diapason du son (un vinyle est rarement accordé pile : l'écart est mesuré en cents), puis
//!    la force de chacune des 12 notes, comparée aux profils de Krumhansl-Kessler. Une voix seule,
//!    qui glisse et vibre, est suivie note à note comme dans l'autotune.
//! 3. **Transposition** : le plus petit déplacement (six demi-tons au plus) qui met les deux sons
//!    dans la même tonalité, au cent près. Entre un son majeur et un son mineur, on vise la
//!    tonalité relative (La mineur avec Do majeur : ce sont les mêmes notes).
//! 4. **Calcul** : un étirement ([`stretch`]) puis une lecture plus rapide ou plus lente. Les deux
//!    se combinent en une passe : la durée suit le tempo voulu, la hauteur la transposition.
//!
//! Une batterie seule n'a pas de tonalité : elle est calée en tempo et jamais transposée.
//! La tonalité trouvée reste une estimation : l'écran permet de la corriger.

use crate::autotune::{self, Gamme};
use crate::dsp;
use crate::stretch::{self, Methode};
use crate::tempo;

/// Fréquence visée pour l'analyse des notes, et taille d'une image (~0,75 s, 1,3 Hz par raie).
const TAUX_ANALYSE: f32 = 11_025.0;
const IMAGE: usize = 8192;
/// Plage de notes écoutée (Hz).
const F_MIN: f32 = 80.0;
const F_MAX: f32 = 2000.0;
/// Un pic compte s'il dépasse cette part du plus fort de son image.
const SEUIL_PIC: f32 = 0.05;
/// Accord minimal des pics sur une même grille de demi-tons (0 = au hasard, 1 = parfait).
/// En dessous, ce ne sont pas des accords : une boucle de batterie reste sous 0,07.
const NETTETE_MIN: f32 = 0.25;
/// Ressemblance minimale avec une tonalité majeure ou mineure.
const CORREL_MIN: f32 = 0.45;
/// Une voix seule : durée chantée minimale (s), part minimale du son qui a une hauteur nette, et
/// ressemblance minimale avec une tonalité. On n'écoute que la première minute.
const VOIX_S: f32 = 1.0;
const VOIX_PART: f32 = 0.6;
const VOIX_CORREL: f32 = 0.6;
const VOIX_MAX_S: usize = 60;

/// Une tonalité majeure ou mineure et son écart avec le diapason (La = 440 Hz).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tonalite {
    /// 0 = Do … 11 = Si.
    pub tonique: u8,
    pub mineur: bool,
    /// Écart avec le diapason, de −50 à +50 cents.
    pub cents: f32,
}

impl Tonalite {
    pub fn label(&self) -> String {
        autotune::tonalite_label(self.tonique, self.gamme())
    }

    pub fn gamme(&self) -> Gamme {
        if self.mineur {
            Gamme::Mineur
        } else {
            Gamme::Majeur
        }
    }

    /// Position de la tonique, en demi-tons au-dessus de Do.
    fn hauteur(&self) -> f32 {
        self.tonique as f32 + self.cents / 100.0
    }

    /// La même tonalité `demi_tons` plus haut.
    pub fn transposee(&self, demi_tons: f32) -> Self {
        let h = self.hauteur() + demi_tons;
        let t = h.round();
        Self {
            tonique: (t as i32).rem_euclid(12) as u8,
            mineur: self.mineur,
            cents: (h - t) * 100.0,
        }
    }
}

/// Ce qu'on a trouvé dans un son.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Analyse {
    /// Tempo (BPM), `None` sans rythme net.
    pub tempo: Option<f32>,
    /// Le son dure un nombre entier de temps : c'est une boucle déjà coupée.
    pub boucle: bool,
    /// Tonalité, `None` pour une batterie, un bruit, un silence.
    pub tonalite: Option<Tonalite>,
}

impl Analyse {
    /// Ce qu'on entend quand le son est lu `vitesse` fois plus vite (accord et pitch du pad).
    pub fn a_la_vitesse(&self, vitesse: f64) -> Self {
        let demi_tons = 12.0 * vitesse.log2() as f32;
        Self {
            tempo: self.tempo.map(|t| t * vitesse as f32),
            boucle: self.boucle,
            tonalite: self.tonalite.map(|t| t.transposee(demi_tons)),
        }
    }
}

/// Tempo et tonalité d'un son mono.
pub fn analyser(x: &[f32], sr: u32) -> Analyse {
    let (tempo, boucle) = trouver_tempo(x, sr);
    Analyse {
        tempo,
        boucle,
        tonalite: detecter_tonalite(x, sr),
    }
}

/// Tempo du son, et est-ce une boucle déjà coupée ? La durée d'une boucle donne son tempo exact,
/// mais un petit silence au début fausse ce calcul (jusqu'à 2 %, et les deux sons se décalent).
/// On mesure donc aussi sans ce silence : en cas de désaccord, c'est cette mesure qui compte.
fn trouver_tempo(x: &[f32], sr: u32) -> (Option<f32>, bool) {
    let Some(entier) = tempo::estimate_bpm(x, sr) else {
        return (None, false);
    };
    if entier.loop_beats.is_some() {
        let debut = tempo::first_hit(x, sr).unwrap_or(0);
        // 10 ms : l'attaque du premier coup, pas un silence.
        if debut > sr as usize / 100 {
            if let Some(coupe) = tempo::estimate_bpm(&x[debut..], sr) {
                if (coupe.bpm / entier.bpm - 1.0).abs() > 0.005 {
                    return (Some(coupe.bpm), false);
                }
            }
        }
    }
    (Some(entier.bpm), entier.loop_beats.is_some())
}

/// Pics du spectre d'un son : (hauteur en numéro MIDI avec décimales, poids).
fn pics(x: &[f32], sr: u32) -> Vec<(f32, f32)> {
    let dec = ((sr as f32 / TAUX_ANALYSE).round() as usize).max(1);
    let fs = sr as f32 / dec as f32;
    let mut y = x.to_vec();
    if dec > 1 {
        for _ in 0..2 {
            autotune::passe_bas(&mut y, sr as f32, 0.4 * fs);
        }
        y = y.into_iter().step_by(dec).collect();
    }
    // Un son plus court qu'une image est complété par du silence.
    y.resize(y.len().max(IMAGE), 0.0);
    let hann: Vec<f32> = (0..IMAGE)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / IMAGE as f32).cos())
        .collect();
    let raie = fs / IMAGE as f32;
    let lo = (F_MIN / raie) as usize;
    let hi = ((F_MAX / raie) as usize).min(IMAGE / 2 - 2);
    let mut out = Vec::new();
    let (mut re, mut im) = (vec![0.0f32; IMAGE], vec![0.0f32; IMAGE]);
    let mut debut = 0;
    while debut + IMAGE <= y.len() {
        for i in 0..IMAGE {
            re[i] = y[debut + i] * hann[i];
            im[i] = 0.0;
        }
        debut += IMAGE / 2;
        fft(&mut re, &mut im);
        let mag: Vec<f32> = (0..=hi + 1).map(|k| re[k].hypot(im[k])).collect();
        let max = mag[lo..=hi].iter().cloned().fold(0.0f32, f32::max);
        if max < 1e-2 {
            continue;
        }
        for k in lo..=hi {
            let m = mag[k];
            if m < SEUIL_PIC * max || m <= mag[k - 1] || m < mag[k + 1] {
                continue;
            }
            // Sommet entre deux raies : parabole sur le logarithme.
            let [a, b, c] = [mag[k - 1], m, mag[k + 1]].map(|v| v.max(1e-9).ln());
            let d = (0.5 * (a - c) / (a - 2.0 * b + c).min(-1e-9)).clamp(-0.5, 0.5);
            // Racine : une note douce compte aussi, la plus forte n'écrase pas les autres.
            out.push((autotune::midi_de((k as f32 + d) * raie), m.sqrt()));
        }
    }
    out
}

/// Devine la tonalité d'un son, accords et basse compris. `None` si ce sont surtout des bruits.
pub fn detecter_tonalite(x: &[f32], sr: u32) -> Option<Tonalite> {
    if x.is_empty() || sr == 0 {
        return None;
    }
    let (ton, nettete, correl) = tonalite_des_notes(&pics(x, sr))?;
    if nettete >= NETTETE_MIN && correl >= CORREL_MIN {
        return Some(ton);
    }
    // Une voix glisse et vibre : ses pics s'étalent. On suit alors sa note instant par instant,
    // comme l'autotune.
    let an = autotune::analyser(&x[..x.len().min(VOIX_MAX_S * sr as usize)], sr);
    let max = an.niveau.iter().cloned().fold(0.0f32, f32::max);
    let audibles = an.niveau.iter().filter(|n| **n >= 0.03 * max).count();
    let notes: Vec<(f32, f32)> = an
        .f0
        .iter()
        .zip(&an.niveau)
        .filter_map(|(f, n)| f.map(|f| (autotune::midi_de(f), *n)))
        .collect();
    if autotune::duree_chantee(&an) < VOIX_S || (notes.len() as f32) < VOIX_PART * audibles as f32 {
        return None;
    }
    let (ton, _, correl) = tonalite_des_notes(&notes)?;
    (correl >= VOIX_CORREL).then_some(ton)
}

/// Tonalité de notes (hauteur MIDI, poids), avec la netteté du diapason (0 à 1) et la
/// ressemblance avec cette tonalité.
fn tonalite_des_notes(notes: &[(f32, f32)]) -> Option<(Tonalite, f32, f32)> {
    // Diapason : moyenne circulaire de l'écart de chaque note avec le demi-ton.
    let (mut c, mut s, mut total) = (0.0f32, 0.0f32, 0.0f32);
    for (m, w) in notes {
        let a = std::f32::consts::TAU * m.fract();
        c += w * a.cos();
        s += w * a.sin();
        total += w;
    }
    if total <= 0.0 {
        return None;
    }
    let nettete = c.hypot(s) / total;
    // Trop flou pour mesurer un diapason (voix qui n'est pas juste) : on prend le La 440.
    let ecart = if nettete >= 0.1 {
        s.atan2(c) / std::f32::consts::TAU
    } else {
        0.0
    };
    let mut hist = [0.0f32; 12];
    for (m, w) in notes {
        hist[((m - ecart).round() as i32).rem_euclid(12) as usize] += w;
    }
    let (tonique, gamme, correl) = autotune::tonalite_du_profil(&hist);
    let ton = Tonalite {
        tonique,
        mineur: gamme == Gamme::Mineur,
        cents: ecart * 100.0,
    };
    Some((ton, nettete, correl))
}

/// Transformée de Fourier rapide en place (longueur : puissance de 2).
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    debug_assert!(n.is_power_of_two() && im.len() == n);
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let half = len / 2;
        let step = -std::f64::consts::TAU / len as f64;
        for k in 0..half {
            let (s, c) = (step * k as f64).sin_cos();
            let (c, s) = (c as f32, s as f32);
            for a in (k..n).step_by(len) {
                let b = a + half;
                let (tr, ti) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len *= 2;
    }
}

/// Compter le son à son tempo (1), au double (2) ou à la moitié (0,5) : ce qui l'étire le moins
/// pour rejoindre `reference`.
pub fn facteur_octave(reference: f32, bpm: f32) -> f32 {
    let ecart = |f: f32| (bpm * f / reference).log2().abs();
    [1.0f32, 2.0, 0.5]
        .into_iter()
        .min_by(|a, b| ecart(*a).total_cmp(&ecart(*b)))
        .unwrap_or(1.0)
}

/// Plus petite transposition (demi-tons, de −6 à +6) qui met `son` dans la tonalité de
/// `reference`, ou dans sa relative si l'un est majeur et l'autre mineur.
pub fn ecart_demi_tons(reference: &Tonalite, son: &Tonalite) -> f32 {
    let cible = reference.hauteur()
        + match (reference.mineur, son.mineur) {
            (false, true) => -3.0,
            (true, false) => 3.0,
            _ => 0.0,
        };
    let d = (cible - son.hauteur()).rem_euclid(12.0);
    if d > 6.0 {
        d - 12.0
    } else {
        d
    }
}

/// Ce qu'il faut faire au second son.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    /// Durée multipliée par ce rapport (1 = tempo inchangé).
    pub ratio: f64,
    /// Transposition en demi-tons, cents compris (0 = hauteur inchangée).
    pub demi_tons: f32,
    /// Tempo du son avant → après, dans la façon de compter la plus proche de la référence.
    pub tempo: Option<(f32, f32)>,
}

impl Plan {
    /// Calcule ce qui amène `son` sur `reference`. Ce qui manque d'un côté (pas de tempo net,
    /// pas de tonalité) ou n'est pas demandé reste inchangé.
    pub fn new(reference: &Analyse, son: &Analyse, tempo: bool, tonalite: bool) -> Self {
        let mut plan = Self {
            ratio: 1.0,
            demi_tons: 0.0,
            tempo: None,
        };
        if let (true, Some(r), Some(s)) = (tempo, reference.tempo, son.tempo) {
            let de = s * facteur_octave(r, s);
            plan.tempo = Some((de, r));
            let ratio = stretch::ratio_for(de, r);
            if (ratio - 1.0).abs() >= 5e-5 {
                plan.ratio = ratio;
            }
        }
        if let (true, Some(r), Some(s)) = (tonalite, &reference.tonalite, &son.tonalite) {
            let d = ecart_demi_tons(r, s);
            // Moins de 2 cents : inaudible, autant ne pas toucher au son.
            if d.abs() >= 0.02 {
                plan.demi_tons = d;
            }
        }
        plan
    }

    /// Rapport de hauteur (et de vitesse de lecture après étirement).
    fn hauteur(&self) -> f64 {
        2f64.powf(self.demi_tons as f64 / 12.0)
    }

    /// Le son est-il déjà en place ?
    pub fn rien_a_faire(&self) -> bool {
        self.ratio == 1.0 && self.demi_tons == 0.0
    }

    /// L'étirement nécessaire reste-t-il dans les limites (×0,5 à ×2) ?
    pub fn possible(&self) -> bool {
        stretch::ratio_ok(self.ratio) && stretch::ratio_ok(self.ratio * self.hauteur())
    }

    /// Longueur du résultat pour `len` échantillons.
    pub fn longueur(&self, len: usize) -> usize {
        stretch::stretched_len(len, self.ratio)
    }

    /// Applique le plan à un son mono. À n'appeler que si [`Self::possible`].
    pub fn appliquer(&self, x: &[f32], sr: u32, methode: Methode) -> Vec<f32> {
        let p = self.hauteur();
        let etire = stretch::stretch_with(x, sr, self.ratio * p, methode);
        if self.demi_tons == 0.0 {
            return etire;
        }
        // Lire p fois plus vite : la hauteur monte de p, et la durée revient à `ratio`.
        const BASE: u32 = 10_000_000;
        let mut y = dsp::resample(
            &etire,
            (BASE as f64 * p).round() as u32,
            BASE,
            f64::INFINITY,
        );
        y.resize(self.longueur(x.len()), 0.0);
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: u32 = 44_100;

    /// Boucle d'accords (numéros MIDI), un accord attaqué à chaque temps, décalée de `cents`.
    fn accords(bpm: f32, cents: f32, grille: &[&[i32]], temps: usize) -> Vec<f32> {
        let beat = 60.0 / bpm * SR as f32;
        let n = (beat * temps as f32).round() as usize;
        let mut out = vec![0.0f32; n];
        for t in 0..temps {
            let debut = (t as f32 * beat).round() as usize;
            let fin = (((t + 1) as f32 * beat).round() as usize).min(n);
            for &note in grille[t * grille.len() / temps] {
                let f = 440.0 * 2f32.powf((note as f32 - 69.0 + cents / 100.0) / 12.0);
                for (i, o) in out[debut..fin].iter_mut().enumerate() {
                    let s = i as f32 / SR as f32;
                    let env = (s / 0.004).min(1.0) * (-2.5 * s).exp();
                    // Quelques harmoniques, comme un piano électrique.
                    for (h, a) in [(1.0, 0.12), (2.0, 0.05), (3.0, 0.02)] {
                        *o += a * env * (std::f32::consts::TAU * f * h * s).sin();
                    }
                }
            }
        }
        out
    }

    /// La mineur : Am, Dm, Em, Am.
    const LA_MINEUR: [&[i32]; 4] = [
        &[45, 57, 60, 64],
        &[50, 57, 62, 65],
        &[52, 59, 64, 67],
        &[45, 57, 60, 64],
    ];
    /// Do majeur : C, F, G, C.
    const DO_MAJEUR: [&[i32]; 4] = [
        &[48, 60, 64, 67],
        &[53, 60, 65, 69],
        &[55, 59, 62, 67],
        &[48, 60, 64, 67],
    ];

    fn ton(tonique: u8, mineur: bool, cents: f32) -> Tonalite {
        Tonalite {
            tonique,
            mineur,
            cents,
        }
    }

    /// Batterie seule : grosse caisse, caisse claire et charleston synthétiques.
    fn batterie(bpm: f32) -> Vec<f32> {
        let kit = crate::synth::demo_kit(SR);
        let croche = 30.0 / bpm * SR as f32;
        let mut out = vec![0.0f32; (croche * 16.0).round() as usize];
        for c in 0..16 {
            for (k, joue) in [(0, c % 4 == 0), (1, c % 4 == 2), (2, true)] {
                if joue {
                    let d = (c as f32 * croche).round() as usize;
                    for (o, v) in out[d..].iter_mut().zip(&kit[k].1) {
                        *o += 0.5 * v;
                    }
                }
            }
        }
        out
    }

    #[test]
    fn fft_trouve_une_sinusoide() {
        let n = 64;
        let mut re: Vec<f32> = (0..n)
            .map(|i| (std::f32::consts::TAU * 5.0 * i as f32 / n as f32).cos())
            .collect();
        let mut im = vec![0.0; n];
        fft(&mut re, &mut im);
        for k in 0..n {
            let attendu = if k == 5 || k == n - 5 { 32.0 } else { 0.0 };
            assert!((re[k] - attendu).abs() < 1e-3 && im[k].abs() < 1e-3, "{k}");
        }
    }

    #[test]
    fn trouve_la_tonalite_d_une_suite_d_accords_dans_les_12_tons() {
        for d in 0..12i32 {
            for (grille, tonique, mineur) in [(LA_MINEUR, 9, true), (DO_MAJEUR, 0, false)] {
                let g: Vec<Vec<i32>> = grille
                    .iter()
                    .map(|a| a.iter().map(|n| n + d).collect())
                    .collect();
                let g: Vec<&[i32]> = g.iter().map(|a| a.as_slice()).collect();
                let t = detecter_tonalite(&accords(90.0, 0.0, &g, 8), SR).unwrap();
                assert_eq!(
                    (t.tonique as i32, t.mineur),
                    ((tonique + d) % 12, mineur),
                    "+{d} : {}",
                    t.label()
                );
                assert!(t.cents.abs() < 5.0, "{}", t.cents);
            }
        }
    }

    #[test]
    fn mesure_le_diapason_d_un_vinyle() {
        for cents in [-40.0, -15.0, 30.0] {
            let t = detecter_tonalite(&accords(90.0, cents, &LA_MINEUR, 8), SR).unwrap();
            assert_eq!((t.tonique, t.mineur), (9, true));
            assert!((t.cents - cents).abs() < 5.0, "{cents} → {}", t.cents);
        }
    }

    #[test]
    fn la_batterie_et_le_bruit_n_ont_pas_de_tonalite() {
        for bpm in [80.0, 95.0, 120.0] {
            assert_eq!(detecter_tonalite(&batterie(bpm), SR), None);
        }
        let mut g = 1u32;
        let bruit: Vec<f32> = (0..SR * 3)
            .map(|_| {
                g = g.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (g >> 8) as f32 / (1u32 << 24) as f32 - 0.5
            })
            .collect();
        assert_eq!(detecter_tonalite(&bruit, SR), None);
        assert_eq!(detecter_tonalite(&vec![0.0; 50_000], SR), None);
        assert_eq!(detecter_tonalite(&[], SR), None);
    }

    /// La vraie batterie fournie avec l'app n'a pas de tonalité non plus.
    #[test]
    fn la_vraie_batterie_n_a_pas_de_tonalite() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/kit-acoustique");
        let load = |f: &str| crate::sample::read_wav_mono(&dir.join(f)).unwrap();
        let (kick, sr) = load("01_grosse-caisse.wav");
        let (snare, _) = load("02_caisse-claire.wav");
        let (hat, _) = load("03_charleston-ferme.wav");
        let croche = 30.0 / 92.0 * sr as f32;
        let mut out = vec![0.0f32; (croche * 16.0) as usize];
        for c in 0..16 {
            for (son, joue) in [(&kick, c % 8 == 0), (&snare, c % 4 == 2), (&hat, true)] {
                if joue {
                    let d = (c as f32 * croche) as usize;
                    for (o, v) in out[d..].iter_mut().zip(son.iter()) {
                        *o += v;
                    }
                }
            }
        }
        assert_eq!(detecter_tonalite(&out, sr), None);
    }

    /// Une voix glisse d'une note à l'autre et vibre : moins nette qu'un piano, mais en La mineur.
    #[test]
    fn trouve_la_tonalite_d_une_voix_qui_vibre() {
        let notes = [57, 60, 64, 62, 60, 59, 57, 64, 65, 64, 62, 60, 57, 57];
        let (mut phase, mut m) = (0.0f32, 57.0f32);
        let x: Vec<f32> = (0..notes.len() * SR as usize * 2 / 5)
            .map(|i| {
                let t = i as f32 / SR as f32;
                let but = notes[(t / 0.4) as usize % notes.len()] as f32;
                m += (but - m) / (0.03 * SR as f32);
                let v = m + 0.25 * (std::f32::consts::TAU * 5.5 * t).sin();
                phase = (phase + 440.0 * 2f32.powf((v - 69.0) / 12.0) / SR as f32).fract();
                0.3 * (2.0 * phase - 1.0)
            })
            .collect();
        let t = detecter_tonalite(&x, SR).unwrap();
        assert_eq!(ecart_demi_tons(&ton(9, true, 0.0), &t).round(), 0.0);
    }

    #[test]
    fn une_batterie_par_dessus_ne_cache_pas_la_tonalite() {
        let mut x = accords(95.0, 0.0, &LA_MINEUR, 8);
        for (o, b) in x.iter_mut().zip(batterie(95.0)) {
            *o += 0.6 * b;
        }
        let t = detecter_tonalite(&x, SR).unwrap();
        // La mineur, ou sa relative Do majeur (mêmes notes).
        let d = ecart_demi_tons(&ton(9, true, 0.0), &t);
        assert!(d.abs() < 0.1, "{} : {d}", t.label());
    }

    #[test]
    fn transposition_la_plus_courte_et_relative() {
        let la_m = ton(9, true, 0.0);
        assert_eq!(ecart_demi_tons(&la_m, &la_m), 0.0);
        assert_eq!(ecart_demi_tons(&la_m, &ton(0, false, 0.0)), 0.0);
        assert_eq!(ecart_demi_tons(&ton(0, false, 0.0), &la_m), 0.0);
        assert_eq!(ecart_demi_tons(&la_m, &ton(7, true, 0.0)), 2.0);
        // De Si à Do : +1, pas −11 ; et les cents comptent.
        assert_eq!(
            ecart_demi_tons(&ton(0, false, 0.0), &ton(11, false, 0.0)),
            1.0
        );
        let d = ecart_demi_tons(&ton(0, false, -20.0), &ton(0, false, 30.0));
        assert!((d + 0.5).abs() < 1e-4);
        // Toujours entre −6 et +6, et la transposition mène bien à la cible.
        for a in 0..12 {
            for b in 0..12 {
                let (r, s) = (ton(a, true, 10.0), ton(b, true, -35.0));
                let d = ecart_demi_tons(&r, &s);
                assert!(d.abs() <= 6.0);
                let t = s.transposee(d);
                assert_eq!(t.tonique, r.tonique);
                assert!((t.cents - r.cents).abs() < 0.01);
            }
        }
    }

    #[test]
    fn le_tempo_se_compte_au_double_ou_a_la_moitie_si_c_est_plus_proche() {
        assert_eq!(facteur_octave(90.0, 95.0), 1.0);
        assert_eq!(facteur_octave(88.0, 172.0), 0.5);
        assert_eq!(facteur_octave(140.0, 72.0), 2.0);
        assert_eq!(facteur_octave(90.0, 90.0), 1.0);
    }

    #[test]
    fn harmonise_tempo_et_tonalite() {
        let reference = accords(90.0, 0.0, &LA_MINEUR, 8);
        // Do majeur monté de 3 demi-tons (Ré# majeur), 35 cents trop haut, à 104 BPM.
        let g: Vec<Vec<i32>> = DO_MAJEUR
            .iter()
            .map(|a| a.iter().map(|n| n + 3).collect())
            .collect();
        let g: Vec<&[i32]> = g.iter().map(|a| a.as_slice()).collect();
        let son = accords(104.0, 35.0, &g, 8);
        let (ar, a) = (analyser(&reference, SR), analyser(&son, SR));
        let plan = Plan::new(&ar, &a, true, true);
        assert!(plan.possible() && !plan.rien_a_faire());
        assert!((plan.demi_tons + 3.35).abs() < 0.08, "{plan:?}");
        for methode in Methode::ALL {
            let y = plan.appliquer(&son, SR, methode);
            // Deux boucles de 8 temps : même durée, donc elles tournent ensemble.
            assert!(y.len().abs_diff(reference.len()) <= 3, "{}", y.len());
            let apres = analyser(&y, SR);
            assert!((apres.tempo.unwrap() - 90.0).abs() < 0.1, "{apres:?}");
            let reste = ecart_demi_tons(&ar.tonalite.unwrap(), &apres.tonalite.unwrap());
            assert!(reste.abs() < 0.1, "{methode:?} : reste {reste} demi-ton");
            let rms = |v: &[f32]| (v.iter().map(|s| s * s).sum::<f32>() / v.len() as f32).sqrt();
            let g = rms(&y) / rms(&son);
            assert!((0.8..1.2).contains(&g), "{methode:?} : niveau ×{g}");
        }
    }

    #[test]
    fn un_silence_au_debut_ne_fausse_pas_le_tempo() {
        let boucle = accords(90.0, 0.0, &LA_MINEUR, 8);
        let a = analyser(&boucle, SR);
        assert!((a.tempo.unwrap() - 90.0).abs() < 0.02 && a.boucle, "{a:?}");
        for silence in [0.03, 0.06, 0.1] {
            let mut x = vec![0.0; (silence * SR as f32) as usize];
            x.extend(&boucle);
            let a = analyser(&x, SR);
            assert!((a.tempo.unwrap() - 90.0).abs() < 0.5, "{silence} s : {a:?}");
        }
    }

    #[test]
    fn une_batterie_est_calee_mais_pas_transposee() {
        let (r, b) = (accords(90.0, 0.0, &LA_MINEUR, 8), batterie(100.0));
        let plan = Plan::new(&analyser(&r, SR), &analyser(&b, SR), true, true);
        assert_eq!(plan.demi_tons, 0.0);
        assert!((plan.ratio - 100.0 / 90.0).abs() < 0.005, "{plan:?}");
    }

    #[test]
    fn options_decochees_et_deja_en_place() {
        let r = Analyse {
            tempo: Some(90.0),
            boucle: true,
            tonalite: Some(ton(9, true, 0.0)),
        };
        let s = Analyse {
            tempo: Some(100.0),
            boucle: true,
            tonalite: Some(ton(11, true, 0.0)),
        };
        assert_eq!(Plan::new(&r, &s, false, true).ratio, 1.0);
        assert_eq!(Plan::new(&r, &s, true, false).demi_tons, 0.0);
        assert!(Plan::new(&r, &s, false, false).rien_a_faire());
        assert!(Plan::new(&r, &r, true, true).rien_a_faire());
        assert!(Plan::new(&Analyse::default(), &s, true, true).rien_a_faire());
        // Accord du pad : lu une octave plus haut, le son va deux fois plus vite, même tonique.
        let v = r.a_la_vitesse(2.0);
        assert_eq!(v.tempo, Some(180.0));
        assert_eq!(v.tonalite.unwrap().tonique, 9);
    }
}
