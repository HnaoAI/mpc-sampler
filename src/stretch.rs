//! Étirement temporel (« time-stretch ») : change la durée, donc le tempo, d'un son sans
//! changer sa hauteur.
//!
//! Deux méthodes, tout est calculé sur la machine, sans réseau :
//!
//! - [`Methode::Origine`] (par défaut) : **les attaques sont recopiées telles quelles**. On
//!   repère chaque coup (caisse claire, charleston, grosse caisse…), on le pose à sa nouvelle
//!   place sans y toucher, et seul ce qui se passe entre deux coups est allongé ou raccourci, en
//!   recollant des morceaux du son d'origine (« WSOLA » : on choisit à chaque fois le morceau qui
//!   se raccorde le mieux à la forme d'onde déjà posée). Rien n'est recalculé en fréquences :
//!   pas de son « métallique » ni « phasé », le grain du sample est gardé. C'est la bonne
//!   méthode pour les boucles de batterie et la plupart des samples.
//! - [`Methode::Fluide`] : [Signalsmith Stretch](https://signalsmith-audio.co.uk/code/stretch/)
//!   (licence MIT), un vocodeur de phase. Plus lisse sur une nappe ou une voix tenue, mais les
//!   attaques s'adoucissent et, au-delà d'environ ±15 %, le son prend une couleur métallique :
//!   c'était la seule méthode jusqu'à la version qui a ajouté [`Methode::Origine`].
//!
//! On se limite à ×0,5…×2 en durée (moitié ou double du tempo) : plus loin, le son se dégrade
//! nettement, quelle que soit la méthode.

use crate::tempo;
use serde::{Deserialize, Serialize};
use signalsmith_stretch::Stretch;

/// Rapport de durée le plus court accepté (le son va deux fois plus vite).
pub const MIN_RATIO: f64 = 0.5;
/// Rapport de durée le plus long accepté (le son va deux fois moins vite).
pub const MAX_RATIO: f64 = 2.0;

/// Méthode d'étirement.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Methode {
    /// Attaques intactes, grain d'origine gardé (WSOLA calé sur les coups).
    #[default]
    Origine,
    /// Vocodeur de phase : plus lisse sur les sons tenus, mais peut sonner métallique.
    Fluide,
}

impl Methode {
    pub const ALL: [Methode; 2] = [Methode::Origine, Methode::Fluide];

    /// Nom court pour l'écran.
    pub fn label(self) -> &'static str {
        match self {
            Methode::Origine => "Son d'origine",
            Methode::Fluide => "Fluide (nappes)",
        }
    }

    /// Explication pour l'info-bulle.
    pub fn help(self) -> &'static str {
        match self {
            Methode::Origine => {
                "Les attaques sont recopiées telles quelles et seul l'espace entre les coups est \
                 allongé ou raccourci avec des morceaux du son d'origine : pas de son métallique. \
                 Idéal pour la batterie et la plupart des samples."
            }
            Methode::Fluide => {
                "Vocodeur de phase : plus lisse sur une nappe, des cordes ou une voix tenue, mais \
                 les attaques s'adoucissent et le son peut devenir métallique au-delà de ±15 %."
            }
        }
    }
}

/// Rapport de durée pour passer d'un son à `from_bpm` au tempo `to_bpm` :
/// plus lent → plus long (rapport > 1).
pub fn ratio_for(from_bpm: f32, to_bpm: f32) -> f64 {
    from_bpm as f64 / to_bpm as f64
}

/// Le rapport est-il dans les limites ?
pub fn ratio_ok(ratio: f64) -> bool {
    ratio.is_finite() && (MIN_RATIO..=MAX_RATIO).contains(&ratio)
}

/// Qualité à attendre pour un rapport de durée, en clair pour l'écran.
pub fn quality(ratio: f64, methode: Methode) -> &'static str {
    let change = (ratio - 1.0).abs().max((1.0 / ratio - 1.0).abs());
    match methode {
        Methode::Origine if change <= 0.25 => "attaques et grain d'origine",
        Methode::Origine => "attaques d'origine, sons tenus un peu moins liés",
        Methode::Fluide if change <= 0.10 => "transparent",
        Methode::Fluide if change <= 0.25 => "bon, légère couleur possible",
        Methode::Fluide => "audible : attaques adoucies, son métallique",
    }
}

/// Longueur du résultat pour `len` échantillons étirés de `ratio`.
pub fn stretched_len(len: usize, ratio: f64) -> usize {
    (len as f64 * ratio).round() as usize
}

/// Position `pos` du son d'origine dans le son étiré.
pub fn map_position(pos: usize, ratio: f64) -> usize {
    stretched_len(pos, ratio)
}

/// Étire un son mono avec la méthode par défaut ([`Methode::Origine`]).
pub fn stretch(data: &[f32], sample_rate: u32, ratio: f64) -> Vec<f32> {
    stretch_with(data, sample_rate, ratio, Methode::default())
}

/// Étire un son mono : la durée est multipliée par `ratio`, la hauteur ne change pas.
/// Le résultat fait exactement [`stretched_len`] échantillons.
pub fn stretch_with(data: &[f32], sample_rate: u32, ratio: f64, methode: Methode) -> Vec<f32> {
    let out_len = stretched_len(data.len(), ratio);
    if data.is_empty() || out_len == 0 || sample_rate == 0 {
        return vec![0.0; out_len];
    }
    if (ratio - 1.0).abs() < 1e-9 {
        return data.to_vec();
    }
    match methode {
        Methode::Origine => stretch_origine(data, sample_rate, ratio),
        Methode::Fluide => stretch_fluide(data, sample_rate, ratio),
    }
}

/// Vocodeur de phase (Signalsmith Stretch).
fn stretch_fluide(data: &[f32], sample_rate: u32, ratio: f64) -> Vec<f32> {
    let out_len = stretched_len(data.len(), ratio);
    // Un quart de seconde de silence à la fin : la fin du son n'est pas coupée par la fenêtre
    // d'analyse, et les sons très courts restent assez longs pour l'algorithme.
    let tail = (sample_rate / 4) as usize;
    let mut input = Vec::with_capacity(data.len() + tail);
    input.extend_from_slice(data);
    input.resize(data.len() + tail, 0.0);
    let padded_out = stretched_len(input.len(), ratio).max(out_len);
    let mut output = vec![0.0f32; padded_out];
    let mut s = Stretch::preset_default(1, sample_rate);
    if !s.exact(&input, &mut output) {
        // Trop court même avec le silence ajouté : on rend le son tel quel, recadré.
        let mut v = data.to_vec();
        v.resize(out_len, 0.0);
        return v;
    }
    output.truncate(out_len);
    output
}

/// Réglages de la méthode « son d'origine », en secondes.
/// Longueur d'un morceau recollé : assez court pour suivre les coups, assez long pour qu'une
/// basse ne « grésille » pas.
const GRAIN_S: f64 = 0.030;
/// Jusqu'où on cherche le morceau qui se raccorde le mieux, de part et d'autre.
const SEARCH_S: f64 = 0.013;
/// Marge avant une attaque repérée (le repérage peut tomber un peu après le vrai début).
const MARGE_AVANT_S: f64 = 0.010;
/// Durée recopiée telle quelle après chaque attaque.
const ATTAQUE_S: f64 = 0.040;

/// Un point de la correspondance temps étiré → temps d'origine, en échantillons. Le tronçon qui
/// part de ce point jusqu'au suivant est soit recopié tel quel (`verbatim`), soit étiré.
#[derive(Clone, Copy, Debug)]
struct Point {
    out: f64,
    inp: f64,
    verbatim: bool,
}

/// Correspondance par morceaux : chaque attaque tombe exactement à sa place (position × ratio),
/// et les ATTAQUE_S qui suivent (plus une marge avant) sont recopiées à vitesse normale. Le reste
/// de chaque intervalle entre deux coups absorbe l'étirement.
fn time_map(
    len: usize,
    ratio: f64,
    hits: &[usize],
    grain: usize,
    search: usize,
    sr: f64,
) -> Vec<Point> {
    let mut bounds = vec![0usize];
    bounds.extend(hits.iter().copied().filter(|&h| h > 0 && h < len));
    bounds.push(len);
    bounds.dedup();
    let pre = (grain / 2 + search) as f64 + MARGE_AVANT_S * sr;
    let post = ATTAQUE_S * sr;
    let mut pts = Vec::new();
    for w in bounds.windows(2) {
        let (a, b) = (w[0] as f64, w[1] as f64);
        let (oa, ob) = (a * ratio, b * ratio);
        let l = b - a;
        let m = ob - oa;
        let mut t = post;
        let mut p = if w[1] < len { pre } else { 0.0 };
        // Il faut garder un peu de place au milieu pour étirer.
        let avail = 0.8 * l.min(m);
        if t + p > avail {
            let k = avail / (t + p);
            t *= k;
            p *= k;
        }
        pts.push(Point {
            out: oa,
            inp: a,
            verbatim: true,
        });
        pts.push(Point {
            out: oa + t,
            inp: a + t,
            verbatim: false,
        });
        if p > 0.0 {
            pts.push(Point {
                out: ob - p,
                inp: b - p,
                verbatim: true,
            });
        }
    }
    pts.push(Point {
        out: len as f64 * ratio,
        inp: len as f64,
        verbatim: true,
    });
    pts
}

/// Position d'origine (et « recopié tel quel ? ») pour la position `out` du son étiré.
fn lookup(pts: &[Point], out: f64) -> (f64, bool) {
    let last = pts[pts.len() - 1];
    if out >= last.out {
        return (last.inp + (out - last.out), true);
    }
    let i = pts.partition_point(|p| p.out <= out).saturating_sub(1);
    let (a, b) = (pts[i], pts[i + 1]);
    let span = b.out - a.out;
    let inp = if span <= 0.0 {
        a.inp
    } else {
        a.inp + (out - a.out) * (b.inp - a.inp) / span
    };
    (inp, a.verbatim)
}

/// Étirement « son d'origine » : WSOLA dont la correspondance de temps garde les attaques.
fn stretch_origine(data: &[f32], sample_rate: u32, ratio: f64) -> Vec<f32> {
    let sr = sample_rate as f64;
    let out_len = stretched_len(data.len(), ratio);
    let grain = (((GRAIN_S * sr) as usize) / 2 * 2).max(16);
    let hs = grain / 2;
    let search = ((SEARCH_S * sr) as usize).max(1);
    let hits = tempo::hit_positions(data, sample_rate);
    let pts = time_map(data.len(), ratio, &hits, grain, search, sr);

    // Son d'origine entouré de silence : on peut lire avant le début et après la fin.
    let pad = grain + search + 2;
    let mut x = vec![0.0f32; pad];
    x.extend_from_slice(data);
    x.resize(data.len() + 2 * pad + grain, 0.0);
    let at = |pos: isize| (pos + pad as isize) as usize;

    // Fenêtre de Hann périodique : à 50 % de recouvrement, la somme vaut exactement 1, donc un
    // tronçon recopié à vitesse normale ressort identique, échantillon pour échantillon.
    let win: Vec<f32> = (0..grain)
        .map(|i| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / grain as f64).cos() as f32)
        .collect();
    // Image k : centrée sur la position k·hs du son étiré, posée en y[k·hs .. k·hs + grain]
    // (y est décalé de hs : y[hs + j] est l'échantillon j du résultat).
    let frames = out_len / hs + 2;
    let mut y = vec![0.0f32; frames * hs + grain];
    let mut wsum = vec![0.0f32; y.len()];
    let mut prev: Option<isize> = None;
    for k in 0..frames {
        let (center_in, verbatim) = lookup(&pts, (k * hs) as f64);
        let nominal = center_in.round() as isize - hs as isize;
        let start = match prev {
            Some(prev) if !verbatim => {
                best_match(&x, at(prev + hs as isize), at(nominal), hs, search)
                    .map_or(nominal, |q| q as isize - pad as isize)
            }
            _ => nominal,
        };
        let s = at(start);
        for i in 0..grain {
            y[k * hs + i] += win[i] * x[s + i];
            wsum[k * hs + i] += win[i];
        }
        prev = Some(start);
    }
    (0..out_len)
        .map(|j| {
            let w = wsum[hs + j];
            if w > 1e-6 {
                y[hs + j] / w
            } else {
                0.0
            }
        })
        .collect()
}

/// Cherche, autour de `nominal` (± `search`), le début de morceau dont les `len` premiers
/// échantillons ressemblent le plus à `target` (la suite naturelle de ce qui est déjà posé).
/// Recherche grossière (un pas sur deux) puis affinée. `None` si tout est silencieux.
fn best_match(
    x: &[f32],
    target: usize,
    nominal: usize,
    len: usize,
    search: usize,
) -> Option<usize> {
    let lo = nominal.saturating_sub(search);
    let hi = (nominal + search).min(x.len().saturating_sub(len + 1));
    if lo > hi {
        return None;
    }
    let tgt = &x[target..target + len];
    let score = |q: usize, step: usize| -> f32 {
        let cand = &x[q..q + len];
        let (mut dot, mut energy) = (0.0f32, 0.0f32);
        for i in (0..len).step_by(step) {
            dot += tgt[i] * cand[i];
            energy += cand[i] * cand[i];
        }
        if energy <= 1e-12 {
            0.0
        } else {
            dot / energy.sqrt()
        }
    };
    let mut best = (nominal.clamp(lo, hi), score(nominal.clamp(lo, hi), 2));
    let mut q = lo;
    while q <= hi {
        let sc = score(q, 2);
        if sc > best.1 {
            best = (q, sc);
        }
        q += 2;
    }
    if best.1 <= 0.0 {
        return None;
    }
    let c = best.0;
    let mut fine = (c, score(c, 1));
    for q in [c.saturating_sub(1), c + 1] {
        if (lo..=hi).contains(&q) {
            let sc = score(q, 1);
            if sc > fine.1 {
                fine = (q, sc);
            }
        }
    }
    Some(fine.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: u32 = 44_100;

    fn sine(freq: f32, secs: f32) -> Vec<f32> {
        (0..(SR as f32 * secs) as usize)
            .map(|i| 0.5 * (std::f32::consts::TAU * freq * i as f32 / SR as f32).sin())
            .collect()
    }

    /// Fréquence dominante par passages à zéro (suffisant pour une sinusoïde pure).
    fn freq(data: &[f32]) -> f32 {
        let mid = &data[data.len() / 4..data.len() * 3 / 4];
        let crossings = mid.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        crossings as f32 * SR as f32 / mid.len() as f32
    }

    fn rms(d: &[f32]) -> f32 {
        (d.iter().map(|x| x * x).sum::<f32>() / d.len().max(1) as f32).sqrt()
    }

    /// Boucle de batterie synthétique : un coup de bruit qui décroît vite toutes les 0,4 s
    /// (comme une caisse claire ou un charleston), sur une basse tenue discrète.
    fn drum_loop(secs: f32) -> (Vec<f32>, Vec<usize>) {
        let n = (SR as f32 * secs) as usize;
        let every = (0.4 * SR as f32) as usize;
        let mut seed = 12345u32;
        let mut noise = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
        };
        let hits: Vec<usize> = (every / 2..n - every / 2).step_by(every).collect();
        let mut v: Vec<f32> = (0..n)
            .map(|i| 0.05 * (std::f32::consts::TAU * 55.0 * i as f32 / SR as f32).sin())
            .collect();
        for &h in &hits {
            for (k, x) in v[h..(h + every / 2).min(n)].iter_mut().enumerate() {
                *x += 0.6 * noise() * (-(k as f32) / (0.02 * SR as f32)).exp();
            }
        }
        (v, hits)
    }

    /// Erreur relative (0 = identique) entre les 20 ms qui suivent l'attaque `h` du son
    /// d'origine et le son étiré autour de sa nouvelle place (± 10 ms de tolérance).
    fn attack_error(orig: &[f32], out: &[f32], h: usize, ratio: f64) -> f32 {
        let n = (0.02 * SR as f32) as usize;
        let tol = (0.01 * SR as f32) as isize;
        let a = &orig[h..h + n];
        let energy: f32 = a.iter().map(|x| x * x).sum();
        let at = map_position(h, ratio) as isize;
        (-tol..=tol)
            .filter_map(|d| {
                let s = usize::try_from(at + d).ok()?;
                let b = out.get(s..s + n)?;
                Some(a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f32>() / energy)
            })
            .fold(f32::INFINITY, f32::min)
    }

    #[test]
    fn la_hauteur_ne_change_pas() {
        let a = sine(440.0, 2.0);
        for methode in Methode::ALL {
            for ratio in [0.6, 0.8, 1.25, 1.5, 1.9] {
                let out = stretch_with(&a, SR, ratio, methode);
                assert_eq!(out.len(), stretched_len(a.len(), ratio));
                let f = freq(&out);
                assert!(
                    (f - 440.0).abs() < 3.0,
                    "{methode:?} ratio {ratio} : {f} Hz"
                );
            }
        }
    }

    #[test]
    fn le_volume_est_garde() {
        let a = sine(220.0, 2.0);
        for methode in Methode::ALL {
            for ratio in [0.7, 1.2, 1.6] {
                let out = stretch_with(&a, SR, ratio, methode);
                let q = SR as usize / 4;
                let (r0, r1) = (rms(&a), rms(&out[q..out.len() - q]));
                assert!(
                    (r1 / r0 - 1.0).abs() < 0.15,
                    "{methode:?} ×{ratio} : {r0} → {r1}"
                );
            }
        }
    }

    /// La cause du son « métallique » : le vocodeur de phase recalcule chaque attaque. La
    /// méthode « son d'origine » doit les rendre à l'identique, à leur nouvelle place.
    #[test]
    fn les_attaques_sont_recopiees_telles_quelles() {
        let (a, hits) = drum_loop(4.0);
        for ratio in [0.6, 0.8, 1.25, 1.6] {
            let out = stretch_with(&a, SR, ratio, Methode::Origine);
            for &h in &hits {
                let e = attack_error(&a, &out, h, ratio);
                assert!(e < 0.01, "×{ratio}, coup à {h} : erreur {e}");
            }
            let fluide = stretch_with(&a, SR, ratio, Methode::Fluide);
            let worst = hits
                .iter()
                .map(|&h| attack_error(&a, &fluide, h, ratio))
                .fold(0.0f32, f32::max);
            assert!(
                worst > 0.05,
                "le vocodeur modifie les attaques (×{ratio}) : {worst}"
            );
        }
    }

    #[test]
    fn les_coups_tombent_a_leur_nouvelle_place() {
        let (a, hits) = drum_loop(4.0);
        let ratio = 1.3;
        let out = stretch(&a, SR, ratio);
        // Le maximum de chaque coup étiré tombe à moins de 3 ms de position × ratio.
        let win = (0.05 * SR as f32) as usize;
        for &h in &hits {
            let peak = |d: &[f32], from: usize| {
                (from..(from + win).min(d.len()))
                    .max_by(|&i, &j| d[i].abs().total_cmp(&d[j].abs()))
                    .unwrap()
            };
            let p0 = peak(&a, h) as f64;
            let p1 = peak(&out, map_position(h, ratio).saturating_sub(win / 4)) as f64;
            let drift = (p1 - p0 * ratio).abs() / SR as f64;
            assert!(drift < 0.003, "coup à {h} : décalé de {drift} s");
        }
    }

    /// Une nappe tenue (accord) ne doit ni craquer ni se remplir de fréquences parasites.
    #[test]
    fn un_accord_tenu_reste_propre() {
        let n = 3 * SR as usize;
        let freqs = [220.0f32, 277.2, 329.6];
        let a: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / SR as f32;
                freqs
                    .iter()
                    .map(|f| 0.25 * (std::f32::consts::TAU * f * t).sin())
                    .sum()
            })
            .collect();
        let max_step = |d: &[f32]| {
            d.windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0.0, f32::max)
        };
        for ratio in [0.75, 1.3] {
            let out = stretch_with(&a, SR, ratio, Methode::Origine);
            let mid = &out[SR as usize / 2..out.len() - SR as usize / 2];
            assert!(max_step(mid) < 1.2 * max_step(&a), "×{ratio} : clic");
            // Part de l'énergie à moins de 5 Hz des trois notes (DFT fenêtrée, Parseval).
            let n = mid.len();
            let xw: Vec<f64> = mid
                .iter()
                .enumerate()
                .map(|(k, &x)| {
                    let w = 0.5 - 0.5 * (std::f64::consts::TAU * k as f64 / n as f64).cos();
                    x as f64 * w
                })
                .collect();
            let total = n as f64 * xw.iter().map(|x| x * x).sum::<f64>();
            let bin = SR as f64 / n as f64;
            let mut on_notes = 0.0;
            for &f in &freqs {
                let (k0, k1) = (
                    ((f as f64 - 5.0) / bin) as usize,
                    ((f as f64 + 5.0) / bin) as usize,
                );
                for kb in k0..=k1 {
                    let w = std::f64::consts::TAU * kb as f64 / n as f64;
                    let (re, im) = xw.iter().enumerate().fold((0.0, 0.0), |(r, i), (k, &x)| {
                        let ph = w * k as f64;
                        (r + x * ph.cos(), i - x * ph.sin())
                    });
                    // × 2 : la moitié de l'énergie est dans les fréquences négatives.
                    on_notes += 2.0 * (re * re + im * im);
                }
            }
            assert!(
                on_notes / total > 0.97,
                "×{ratio} : {:.3}",
                on_notes / total
            );
        }
    }

    #[test]
    fn rapport_un_ne_touche_a_rien() {
        let (a, _) = drum_loop(1.0);
        assert_eq!(stretch(&a, SR, 1.0), a);
        assert_eq!(stretch_with(&a, SR, 1.0, Methode::Fluide), a);
    }

    #[test]
    fn sons_tres_courts_et_vides() {
        for methode in Methode::ALL {
            assert!(stretch_with(&[], SR, 1.5, methode).is_empty());
            for secs in [0.0005, 0.01, 0.05] {
                let short = sine(1000.0, secs);
                for ratio in [0.5, 1.5, 2.0] {
                    let out = stretch_with(&short, SR, ratio, methode);
                    assert_eq!(out.len(), stretched_len(short.len(), ratio));
                    assert!(out.iter().all(|x| x.is_finite()));
                }
            }
        }
    }

    #[test]
    fn limites_et_rapport() {
        assert!((ratio_for(100.0, 80.0) - 1.25).abs() < 1e-9);
        assert!(ratio_ok(1.25) && !ratio_ok(2.5) && !ratio_ok(0.4) && !ratio_ok(f64::NAN));
        assert_eq!(quality(1.05, Methode::Fluide), "transparent");
        assert_eq!(
            quality(0.85, Methode::Origine),
            "attaques et grain d'origine"
        );
        assert_eq!(map_position(1000, 1.5), 1500);
    }
}
