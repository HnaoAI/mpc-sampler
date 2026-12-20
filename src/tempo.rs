//! Détection du tempo (BPM) d'un sample.
//!
//! 1. **Attaques** : le son est coupé en trois bandes (graves, médiums, aigus). Dans chaque bande,
//!    on mesure l'énergie toutes les 5 ms (compressée en logarithme) et on ne garde que ses hausses.
//!    La somme des trois donne une « courbe d'attaques » qui monte à chaque coup.
//! 2. **Périodicité** : l'autocorrélation de cette courbe dit à quels écarts les coups se
//!    répètent. Chaque tempo candidat (60 à 200 BPM) est noté d'après les écarts d'un temps, deux,
//!    trois et quatre temps (et d'une croche), avec une préférence autour de 85 BPM.
//! 3. **Boucle** : si la durée du son tombe sur un nombre entier de temps (1, 2, 4, 8… temps)
//!    proche du tempo trouvé, le son est une boucle et le tempo exact est celui de la boucle.
//!
//! Fiabilité (mesurée par les tests de ce module) :
//! - boucle de batterie coupée pile (durée = nombre entier de temps) : tempo exact au centième ;
//! - boucle avec une fin qui résonne, extrait coupé n'importe où, swing jusqu'à 62 % : à ±0,3 BPM ;
//! - entre un tempo et son double (ou sa moitié), le choix se fait sur ce qui s'entend le plus
//!   souvent : juste de 70 à 140 BPM pour le hip-hop, de 100 à 135 pour la house. Plus lent, on
//!   peut obtenir le double ; plus rapide ou « half-time », la moitié. L'app propose ×2 et ÷2 ;
//! - son sans rythme (nappe, coup isolé, bruit, silence) : « pas de tempo » plutôt qu'un chiffre
//!   inventé. Des coups irréguliers donnent au mieux une fiabilité « faible ».

/// Tempo détecté.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempoEstimate {
    /// Tempo en battements par minute.
    pub bpm: f32,
    /// De 0 (au hasard) à 1 (rythme très net).
    pub confidence: f32,
    /// Le son dure exactement ce nombre de temps : c'est une boucle et `bpm` en découle.
    pub loop_beats: Option<u32>,
}

impl TempoEstimate {
    /// Fiabilité en mots, pour l'affichage.
    pub fn reliability(&self) -> &'static str {
        if self.loop_beats.is_some() && self.confidence >= 0.3 || self.confidence >= 0.45 {
            "élevée"
        } else if self.confidence >= 0.3 {
            "moyenne"
        } else {
            "faible"
        }
    }
}

pub const MIN_BPM: f32 = 60.0;
pub const MAX_BPM: f32 = 200.0;
/// Images par seconde visées pour la courbe d'attaques (une toutes les 5 ms environ).
const ENV_RATE: f32 = 200.0;
/// Écart maximal (en secondes) utilisé pour noter un tempo.
const MAX_SCORE_LAG: f32 = 2.5;
/// En dessous, on considère qu'il n'y a pas de rythme.
/// Écart (en images de 5 ms) sur lequel on mesure la montée d'énergie.
const DIFF_FRAMES: usize = 4;
const MIN_CONFIDENCE: f32 = 0.15;

/// Estime le tempo d'un son mono. `None` : son trop court ou sans rythme net.
pub fn estimate_bpm(data: &[f32], sample_rate: u32) -> Option<TempoEstimate> {
    let sr = sample_rate as f32;
    let duration = data.len() as f32 / sr;
    // Il faut au moins deux temps au tempo le plus lent… ou une boucle d'un temps au plus rapide.
    if sample_rate == 0 || duration < 60.0 / MAX_BPM * 2.0 {
        return None;
    }
    let hop = hop_size(sample_rate);
    let rate = sr / hop as f32; // images par seconde, exactement
    let env = onset_envelope(data, sample_rate);
    let hits = count_hits(&env);
    if hits < 4 {
        return None;
    }
    let acf = autocorrelation(&env, (60.0 / MIN_BPM * rate * 4.0) as usize + 2);
    if acf[0] <= 0.0 {
        return None;
    }

    // Recherche grossière (pas de 0,5 BPM), puis fine (0,02 BPM) autour du meilleur.
    let score = |bpm: f32| score_tempo(&acf, rate, bpm) * tempo_prior(bpm);
    let mut best = (MIN_BPM, f32::MIN);
    let mut b = MIN_BPM;
    while b <= MAX_BPM {
        let s = score(b);
        if s > best.1 {
            best = (b, s);
        }
        b += 0.5;
    }
    let mut b = (best.0 - 1.0).max(MIN_BPM);
    let coarse = best.0;
    while b <= (coarse + 1.0).min(MAX_BPM) {
        let s = score(b);
        if s > best.1 {
            best = (b, s);
        }
        b += 0.02;
    }
    let confidence = (score_tempo(&acf, rate, best.0) / acf[0]).clamp(0.0, 1.0);
    let mut bpm = refine(&acf, rate, best.0);
    if confidence < MIN_CONFIDENCE {
        return None;
    }

    // Une boucle dure un nombre entier de temps : son tempo exact en découle.
    let mut loop_beats = None;
    let mut closest = 0.02f32; // écart toléré : 2 %
    for n in [1u32, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64, 96, 128] {
        let candidate = 60.0 * n as f32 / duration;
        let gap = (candidate / bpm - 1.0).abs();
        if gap < closest {
            closest = gap;
            loop_beats = Some(n);
        }
    }
    if let Some(n) = loop_beats {
        bpm = 60.0 * n as f32 / duration;
    }
    Some(TempoEstimate {
        bpm,
        confidence,
        loop_beats,
    })
}

/// Durée d'une mesure à 4 temps, en secondes.
pub fn bar_seconds(bpm: f32) -> f64 {
    240.0 / bpm as f64
}

/// Où commence une boucle automatique.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LoopAnchor {
    /// Au marqueur DÉBUT de la zone.
    #[default]
    ZoneStart,
    /// Au premier coup entendu après DÉBUT (le silence de tête est sauté).
    FirstHit,
}

impl LoopAnchor {
    pub fn label(self) -> &'static str {
        match self {
            LoopAnchor::ZoneStart => "début de la zone",
            LoopAnchor::FirstHit => "premier coup",
        }
    }
}

/// Pourquoi une boucle automatique n'a pas pu être faite.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AutoLoopError {
    /// Tempo absent ou hors limites.
    NoTempo,
    /// Rien d'audible après le point de départ.
    NoHit,
    /// Le son ne dure pas assez après le départ : `bars` mesures seulement.
    TooShort { bars: f32 },
}

impl std::fmt::Display for AutoLoopError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AutoLoopError::NoTempo => write!(f, "pas de tempo pour calculer la mesure"),
            AutoLoopError::NoHit => write!(f, "aucun coup après le marqueur DÉBUT"),
            AutoLoopError::TooShort { bars } => {
                write!(
                    f,
                    "son trop court : {bars:.2} mesure(s) disponible(s) après le départ"
                )
            }
        }
    }
}

/// Zone d'une boucle de `bars` mesures à 4 temps au tempo `bpm` : elle part de `from` (ou du
/// premier coup après `from`) et dure exactement `bars × 240 / bpm` secondes, arrondi à
/// l'échantillon. Renvoie `(début, fin)` en échantillons dans `data`.
pub fn auto_loop(
    data: &[f32],
    sample_rate: u32,
    from: usize,
    bpm: f32,
    bars: u32,
    anchor: LoopAnchor,
) -> Result<(usize, usize), AutoLoopError> {
    if !(bpm.is_finite() && (20.0..=400.0).contains(&bpm)) || sample_rate == 0 || bars == 0 {
        return Err(AutoLoopError::NoTempo);
    }
    let from = from.min(data.len());
    let start = match anchor {
        LoopAnchor::ZoneStart => from,
        LoopAnchor::FirstHit => {
            from + first_hit(&data[from..], sample_rate).ok_or(AutoLoopError::NoHit)?
        }
    };
    let bar = bar_seconds(bpm) * sample_rate as f64;
    let len = (bar * bars as f64).round() as usize;
    let available = data.len() - start;
    if len > available {
        return Err(AutoLoopError::TooShort {
            bars: (available as f64 / bar) as f32,
        });
    }
    Ok((start, start + len))
}

/// Début du premier coup : le premier passage au-dessus de 10 % du maximum, reculé jusqu'au
/// premier échantillon après le dernier quasi-silence (1 % du maximum) des 10 ms qui précèdent, pour ne pas
/// couper la montée de l'attaque.
pub fn first_hit(data: &[f32], sample_rate: u32) -> Option<usize> {
    let peak = data.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    if peak < 1e-4 {
        return None;
    }
    let loud = data.iter().position(|x| x.abs() >= 0.1 * peak)?;
    let back = (sample_rate as usize / 100).max(1);
    let lo = loud.saturating_sub(back);
    let quiet = data[lo..loud]
        .iter()
        .rposition(|x| x.abs() < 0.01 * peak)
        .map_or(lo, |i| lo + i + 1);
    Some(quiet)
}

/// Pas d'analyse en échantillons (~5 ms).
fn hop_size(sample_rate: u32) -> usize {
    ((sample_rate as f32 / ENV_RATE).round() as usize).max(1)
}

/// Courbe d'attaques : hausses d'énergie (log) dans trois bandes, une valeur toutes les 5 ms.
fn onset_envelope(data: &[f32], sample_rate: u32) -> Vec<f32> {
    let sr = sample_rate as f32;
    let hop = hop_size(sample_rate);
    let frames = data.len() / hop;
    let coef = |fc: f32| 1.0 - (-2.0 * std::f32::consts::PI * fc / sr).exp();
    let (a_low, a_mid) = (coef(200.0), coef(2500.0));
    let (mut lp_low, mut lp_mid) = (0.0f32, 0.0f32);
    let mut energy = vec![[0.0f32; 3]; frames];
    for (f, e) in energy.iter_mut().enumerate() {
        for &x in &data[f * hop..(f + 1) * hop] {
            lp_low += a_low * (x - lp_low);
            lp_mid += a_mid * (x - lp_mid);
            let bands = [lp_low, lp_mid - lp_low, x - lp_mid];
            for (acc, b) in e.iter_mut().zip(bands) {
                *acc += b * b;
            }
        }
    }
    // Fenêtre glissante de 20 ms (4 pas) : l'énergie d'un son tenu ne bouge plus d'une image à
    // l'autre, alors qu'une attaque reste nette.
    let energy: Vec<[f32; 3]> = (0..frames)
        .map(|i| {
            let mut sum = [0.0f32; 3];
            for e in &energy[i.saturating_sub(3)..=i] {
                for k in 0..3 {
                    sum[k] += e[k];
                }
            }
            sum
        })
        .collect();
    // Compression logarithmique relative au maximum de toutes les bandes : un coup faible compte,
    // mais une bande presque vide ne fait pas de bruit.
    let top = energy
        .iter()
        .flat_map(|e| e.iter().cloned())
        .fold(0.0f32, f32::max);
    if top <= 0.0 {
        return vec![0.0; frames];
    }
    let log: Vec<[f32; 3]> = energy
        .iter()
        .map(|e| e.map(|v| (1.0 + 1000.0 * v / top).ln()))
        .collect();
    let mut env: Vec<f32> = (0..frames)
        .map(|i| {
            if i == 0 {
                return 0.0;
            }
            // Montée sur DIFF_FRAMES images : une attaque douce (cordes, nappe rythmée) compte aussi.
            let j = i.saturating_sub(DIFF_FRAMES);
            (0..3)
                .map(|k| (log[i][k] - log[j][k]).max(0.0))
                .sum::<f32>()
        })
        .collect();
    // On retire la moyenne locale (~0,3 s) pour ne garder que les pics.
    let half = 30usize;
    let mut prefix = vec![0.0f64; frames + 1];
    for i in 0..frames {
        prefix[i + 1] = prefix[i] + env[i] as f64;
    }
    for (i, v) in env.iter_mut().enumerate() {
        let (a, b) = (i.saturating_sub(half), (i + half + 1).min(frames));
        let mean = ((prefix[b] - prefix[a]) / (b - a) as f64) as f32;
        *v = (*v - mean).max(0.0);
    }
    env
}

/// Nombre de coups nets (pics de la courbe d'attaques, au moins 60 ms d'écart).
fn count_hits(env: &[f32]) -> usize {
    let peak = env.iter().cloned().fold(0.0f32, f32::max);
    // Un vrai coup fait au moins doubler l'énergie d'une bande (ln 2 ≈ 0,7).
    if peak < 0.7 {
        return 0;
    }
    let threshold = (peak * 0.25).max(0.5);
    let gap = (0.06 * ENV_RATE) as usize;
    let mut last: Option<usize> = None;
    let mut hits = 0;
    for (i, &v) in env.iter().enumerate() {
        if v >= threshold && last.is_none_or(|l| i - l >= gap) {
            hits += 1;
            last = Some(i);
        }
    }
    hits
}

/// Positions (en échantillons) des attaques du son : chaque coup de caisse claire, de
/// charleston, de grosse caisse… Sert à l'étirement, qui recopie ces attaques telles quelles.
/// On est volontairement large : une attaque de trop ne coûte presque rien, une attaque oubliée
/// serait adoucie. Au moins 50 ms entre deux attaques.
pub fn hit_positions(data: &[f32], sample_rate: u32) -> Vec<usize> {
    let env = onset_envelope(data, sample_rate);
    let peak = env.iter().cloned().fold(0.0f32, f32::max);
    if peak < 0.7 {
        return Vec::new();
    }
    let hop = hop_size(sample_rate);
    let threshold = (peak * 0.07).max(0.3);
    let gap = (0.05 * ENV_RATE) as usize;
    let mut last: Option<usize> = None;
    let mut hits = Vec::new();
    for (i, &v) in env.iter().enumerate() {
        let rising = i == 0 || env[i - 1] < threshold;
        if v >= threshold && rising && last.is_none_or(|l| i - l >= gap) {
            hits.push(i * hop);
            last = Some(i);
        }
    }
    hits
}

/// Autocorrélation (moyenne par terme, centrée), pour les écarts 0 à `max_lag`.
fn autocorrelation(env: &[f32], max_lag: usize) -> Vec<f32> {
    let n = env.len();
    let mean = env.iter().sum::<f32>() / n.max(1) as f32;
    let x: Vec<f32> = env.iter().map(|v| v - mean).collect();
    (0..=max_lag.min(n.saturating_sub(1)))
        .map(|lag| {
            let m = n - lag;
            x[..m]
                .iter()
                .zip(&x[lag..])
                .map(|(a, b)| a * b)
                .sum::<f32>()
                / m as f32
        })
        .collect()
}

/// Valeur de l'autocorrélation à un écart fractionnaire (interpolation linéaire).
fn acf_at(acf: &[f32], lag: f32) -> Option<f32> {
    let i = lag.floor() as usize;
    if i + 1 >= acf.len() {
        return None;
    }
    let t = lag - i as f32;
    Some(acf[i] * (1.0 - t) + acf[i + 1] * t)
}

/// Note d'un tempo : l'autocorrélation à un, deux, trois et quatre temps, et à une croche
/// (jusqu'à 2,5 s). Un écart hors de portée compte pour zéro, comme un écart sans coup.
/// On prend le maximum dans ±1 image autour de chaque écart (le swing et le jeu humain bougent
/// un peu les coups).
fn score_tempo(acf: &[f32], rate: f32, bpm: f32) -> f32 {
    let beat = 60.0 / bpm * rate;
    let peak_near = |lag: f32| {
        [-1.0f32, 0.0, 1.0]
            .iter()
            .filter_map(|d| acf_at(acf, lag + d))
            .fold(None, |m: Option<f32>, v| Some(m.map_or(v, |m| m.max(v))))
    };
    let mut sum = 0.0;
    for (mult, w) in [
        (1.0f32, 1.0f32),
        (2.0, 1.0),
        (3.0, 0.5),
        (4.0, 1.0),
        (0.5, 1.0),
    ] {
        // Au-delà de 2,5 s, l'écart tombe souvent sur la répétition d'une mesure entière, qui
        // ressemble à elle-même quel que soit le tempo : elle pousserait vers le tempo moitié.
        if beat * mult > MAX_SCORE_LAG * rate {
            continue;
        }
        if let Some(v) = peak_near(beat * mult) {
            sum += w * v;
        }
    }
    sum / 4.5 // somme des poids
}

/// Affine le tempo d'après la position exacte des pics de l'autocorrélation à 1, 2… 8 temps :
/// plus l'écart est grand, plus il est précis (droite des moindres carrés passant par zéro).
fn refine(acf: &[f32], rate: f32, bpm: f32) -> f32 {
    let beat = 60.0 / bpm * rate;
    let (mut num, mut den) = (0.0f32, 0.0f32);
    for k in 1..=8 {
        let centre = (beat * k as f32).round() as usize;
        if centre < 3 || centre + 3 >= acf.len() {
            break;
        }
        let i = (centre - 2..=centre + 2)
            .max_by(|&a, &b| acf[a].total_cmp(&acf[b]))
            .unwrap_or(centre);
        if acf[i] <= 0.0 {
            continue;
        }
        // Sommet de la parabole passant par les trois points autour du maximum.
        let (a, b, c) = (acf[i - 1], acf[i], acf[i + 1]);
        let d = a - 2.0 * b + c;
        let offset = if d < 0.0 {
            (0.5 * (a - c) / d).clamp(-0.5, 0.5)
        } else {
            0.0
        };
        let kf = k as f32;
        num += kf * (i as f32 + offset);
        den += kf * kf;
    }
    if den == 0.0 {
        return bpm;
    }
    let refined = 60.0 * rate / (num / den);
    if (refined / bpm - 1.0).abs() < 0.02 {
        refined
    } else {
        bpm
    }
}

/// Préférence pour les tempos courants (autour de 85 BPM, cœur du hip-hop fait à la MPC), pour départager un tempo de
/// son double ou de sa moitié quand les deux collent.
fn tempo_prior(bpm: f32) -> f32 {
    let octaves = (bpm / 85.0).log2();
    (-0.5 * octaves.powi(2)).exp()
}

/// Un repère de la grille des temps posée sur un son.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BeatMark {
    /// Position en échantillons.
    pub pos: usize,
    /// Numéro du temps compté depuis le repère « 1 » (0 = le « 1 », négatif avant).
    pub beat: i64,
}

impl BeatMark {
    /// Premier temps d'une mesure à 4 temps.
    pub fn is_bar(&self) -> bool {
        self.beat.rem_euclid(4) == 0
    }

    /// Numéro de la mesure (1 pour celle qui commence au repère « 1 », 0 et moins avant).
    pub fn bar(&self) -> i64 {
        self.beat.div_euclid(4) + 1
    }
}

/// Temps entre `from` et `to` (échantillons, `to` exclu) d'une grille au tempo `bpm` dont le
/// « 1 » est à `anchor`. La grille continue avant le « 1 » (numéros négatifs). Vide si le
/// tempo n'a pas de sens.
pub fn beat_marks(
    anchor: usize,
    bpm: f32,
    sample_rate: u32,
    from: usize,
    to: usize,
) -> Vec<BeatMark> {
    if !(bpm.is_finite() && (20.0..=400.0).contains(&bpm)) || sample_rate == 0 || from >= to {
        return Vec::new();
    }
    let beat = 60.0 * sample_rate as f64 / bpm as f64;
    let first = ((from as f64 - anchor as f64) / beat).ceil() as i64;
    let mut out = Vec::new();
    let mut n = first;
    loop {
        let pos = (anchor as f64 + n as f64 * beat).round();
        if pos >= to as f64 {
            break;
        }
        if pos >= from as f64 {
            out.push(BeatMark {
                pos: pos as usize,
                beat: n,
            });
        }
        n += 1;
    }
    out
}

/// Découpes « aux temps » (`every` = 1) ou « aux mesures » (`every` = 4) de la zone
/// `start..end`, relatives à `start`. Ce qui précède le premier repère n'a sa propre tranche
/// que s'il dure au moins un demi-temps (une levée) ; sinon il est laissé de côté.
pub fn grid_cuts(
    anchor: usize,
    bpm: f32,
    sample_rate: u32,
    start: usize,
    end: usize,
    every: i64,
) -> Vec<usize> {
    let marks: Vec<usize> = beat_marks(anchor, bpm, sample_rate, start, end)
        .into_iter()
        .filter(|m| m.beat.rem_euclid(every.max(1)) == 0)
        .map(|m| m.pos - start)
        .collect();
    let half_beat = (30.0 * sample_rate as f64 / bpm as f64) as usize;
    match marks.first() {
        Some(&f) if f >= half_beat => std::iter::once(0).chain(marks).collect(),
        Some(_) => marks,
        None => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Engine;
    use crate::sequencer::Pattern;
    use crate::synth;
    use std::sync::Arc;

    const SR: u32 = 44_100;

    /// Rend une grille avec la petite batterie de synthèse, en mono.
    fn render(grid: &str, bpm: f32, swing: f32, loops: u32, tail: f32) -> Vec<f32> {
        let mut e = Engine::new(SR);
        for (pad, (name, data)) in synth::demo_kit(SR).into_iter().enumerate() {
            e.set_sample(pad, Arc::new(crate::sample::Sample::new(name, data)));
        }
        e.set_tempo(bpm);
        e.set_swing(swing);
        e.set_pattern(Pattern::parse(grid).unwrap());
        e.render_loops(loops, tail)
            .chunks(2)
            .map(|f| 0.5 * (f[0] + f[1]))
            .collect()
    }

    const BOOM_BAP: &str = include_str!("../examples/boom-bap.txt");
    const FOUR_ON_FLOOR: &str = "\
1 x . . . x . . . x . . . x . . .
2 . . . . x . . . . . . . x . . .
3 . . x . . . x . . . x . . . x .
";
    const HALF_TIME: &str = "\
1 x . . . . . x . . . . . . . . . | x . . x . . . . . . . . . . . .
2 . . . . . . . . x . . . . . . . | . . . . . . . . x . . . . . . .
3 x . x . x . x . x . x . x . x . | x . x . x . x . x . x . x . x .
";

    fn close(a: f32, b: f32, tol: f32) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn hit_positions_finds_every_hit() {
        // 120 BPM, une double croche = 0,125 s : un coup toutes les deux (0,25 s), 8 par mesure.
        let data = render(FOUR_ON_FLOOR, 120.0, 50.0, 1, 0.3);
        let hits = hit_positions(&data, SR);
        let step = SR as f32 * 0.25;
        for k in 0..8 {
            let want = k as f32 * step;
            assert!(
                hits.iter()
                    .any(|&h| (h as f32 - want).abs() < 0.015 * SR as f32),
                "coup {k} ({want}) introuvable dans {hits:?}"
            );
        }
        assert!(hits.len() <= 10, "trop d'attaques : {hits:?}");
        assert!(hit_positions(&vec![0.0; SR as usize], SR).is_empty());
    }

    #[test]
    fn beat_marks_count_bars_from_anchor() {
        // 120 BPM à 1000 Hz : un temps = 500 échantillons.
        let m = beat_marks(1000, 120.0, 1000, 0, 4001);
        let pos: Vec<usize> = m.iter().map(|b| b.pos).collect();
        assert_eq!(pos, vec![0, 500, 1000, 1500, 2000, 2500, 3000, 3500, 4000]);
        assert_eq!(m[2].beat, 0);
        assert!(m[2].is_bar() && m[2].bar() == 1);
        assert_eq!(m[0].beat, -2);
        assert_eq!(m[0].bar(), 0);
        assert!(m[6].is_bar() && m[6].bar() == 2);
        assert!(!m[3].is_bar());
        assert!(beat_marks(0, f32::NAN, 1000, 0, 100).is_empty());
    }

    #[test]
    fn grid_cuts_keep_a_pickup_only_if_long_enough() {
        // Zone 1000..5000, « 1 » à 1100 : 100 échantillons avant, moins d'un demi-temps.
        assert_eq!(
            grid_cuts(1100, 120.0, 1000, 1000, 5000, 1),
            vec![100, 600, 1100, 1600, 2100, 2600, 3100, 3600]
        );
        assert_eq!(grid_cuts(1100, 120.0, 1000, 1000, 5000, 4), vec![100, 2100]);
        // « 1 » à 1400 : la levée de 400 échantillons a sa tranche.
        assert_eq!(grid_cuts(1400, 120.0, 1000, 1000, 3000, 4), vec![0, 400]);
    }

    #[test]
    fn exact_loops_give_the_exact_tempo() {
        for &(grid, bpm) in &[
            (BOOM_BAP, 92.0f32),
            (BOOM_BAP, 86.5),
            (FOUR_ON_FLOOR, 124.0),
            (HALF_TIME, 140.0),
            (FOUR_ON_FLOOR, 128.0),
            (BOOM_BAP, 76.0),
        ] {
            let d = render(grid, bpm, 50.0, 2, 0.0);
            let e = estimate_bpm(&d, SR).unwrap_or_else(|| panic!("{bpm} : rien trouvé"));
            assert!(close(e.bpm, bpm, 0.1), "{bpm} → {e:?}");
            assert!(e.loop_beats.is_some(), "{bpm} → {e:?}");
            assert_eq!(e.reliability(), "élevée", "{bpm} → {e:?}");
        }
    }

    #[test]
    fn loops_with_a_tail_or_swing_stay_close() {
        // Avec une fin qui résonne, la durée ne dit plus rien : seule la périodicité compte.
        for &(grid, bpm, swing) in &[
            (BOOM_BAP, 92.0f32, 50.0f32),
            (BOOM_BAP, 95.0, 62.0),
            (FOUR_ON_FLOOR, 122.0, 58.0),
            (FOUR_ON_FLOOR, 100.0, 50.0),
        ] {
            let d = render(grid, bpm, swing, 3, 0.73);
            let e = estimate_bpm(&d, SR).unwrap_or_else(|| panic!("{bpm} : rien trouvé"));
            assert!(close(e.bpm, bpm, 0.3), "{bpm} swing {swing} → {e:?}");
            assert_eq!(e.loop_beats, None, "{e:?}");
        }
    }

    #[test]
    fn ambiguous_grooves_land_on_the_tempo_its_half_or_its_double() {
        // Un rythme « half-time » à 150 s'entend aussi bien à 75, une boucle très lente aussi bien
        // au double : les deux réponses se défendent, et l'app propose ×2 / ÷2.
        for &(grid, bpm) in &[
            (HALF_TIME, 150.0f32),
            (FOUR_ON_FLOOR, 174.0),
            (BOOM_BAP, 165.0),
            (BOOM_BAP, 70.0),
            (BOOM_BAP, 62.0),
        ] {
            let d = render(grid, bpm, 50.0, 3, 0.5);
            let e = estimate_bpm(&d, SR).unwrap();
            assert!(
                [0.5, 1.0, 2.0]
                    .iter()
                    .any(|m| close(e.bpm, bpm * m, 0.5 * m)),
                "{bpm} → {e:?}"
            );
        }
    }

    #[test]
    fn real_drums_from_the_demo_kit() {
        // Vraie batterie jouée à la main (kit du dépôt), grille acoustique, couleur MPC60.
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
        let mut e = Engine::new(SR);
        let mut files: Vec<_> = std::fs::read_dir(dir.join("kit-acoustique"))
            .unwrap()
            .map(|f| f.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "wav"))
            .collect();
        files.sort();
        let colour = crate::machine::Machine::Mpc60.colour().unwrap();
        for (pad, f) in files.iter().enumerate() {
            let s = crate::sample::Sample::load_file(f, SR, Some(&colour)).unwrap();
            e.set_sample(pad, Arc::new(s));
        }
        let grid = std::fs::read_to_string(dir.join("acoustique.txt")).unwrap();
        e.set_pattern(Pattern::parse(&grid).unwrap());
        for bpm in [78.0f32, 92.0, 104.0] {
            e.set_tempo(bpm);
            let d: Vec<f32> = e
                .render_loops(2, 1.0)
                .chunks(2)
                .map(|f| 0.5 * (f[0] + f[1]))
                .collect();
            let t = estimate_bpm(&d, SR).unwrap();
            assert!(close(t.bpm, bpm, 0.3), "{bpm} → {t:?}");
            assert_ne!(t.reliability(), "faible", "{t:?}");
        }
        // Chaque son du kit, seul, n'a pas de tempo.
        for f in &files {
            let (mono, sr) = crate::sample::read_audio_mono(f).unwrap();
            assert_eq!(estimate_bpm(&mono, sr), None, "{}", f.display());
        }
    }

    #[test]
    fn melodic_loops_with_soft_attacks() {
        // Accords de piano (attaque 30 ms) et cordes liées (attaque 150 ms, un accord tous les
        // deux temps), sans aucune batterie.
        let sr = SR as f32;
        let bpm = 90.0f32;
        let beat = 60.0 / bpm;
        let n = (sr * beat * 16.0).round() as usize;
        let chords = [
            [220.0f32, 277.0, 330.0],
            [196.0, 247.0, 294.0],
            [175.0, 220.0, 262.0],
        ];
        let render = |step: usize, attack: f32, decay: f32| -> Vec<f32> {
            (0..n)
                .map(|i| {
                    let t = i as f32 / sr;
                    let k = (t / (beat * step as f32)) as usize;
                    let tt = t - k as f32 * beat * step as f32;
                    let env = (tt / attack).min(1.0) * (-tt * decay).exp();
                    chords[k % 3]
                        .iter()
                        .map(|f| 0.15 * env * (2.0 * std::f32::consts::PI * f * tt).sin())
                        .sum()
                })
                .collect()
        };
        for (name, d) in [
            ("piano", render(1, 0.03, 2.5)),
            ("cordes", render(2, 0.15, 0.0)),
        ] {
            let e = estimate_bpm(&d, SR).unwrap_or_else(|| panic!("{name} : rien trouvé"));
            assert!(close(e.bpm, bpm, 0.1), "{name} → {e:?}");
        }
    }

    #[test]
    fn a_cut_out_excerpt_is_found_too() {
        // Un extrait qui ne commence pas sur le temps.
        let d = render(BOOM_BAP, 98.0, 54.0, 4, 0.0);
        let excerpt = &d[SR as usize / 3..d.len() - SR as usize / 2];
        let e = estimate_bpm(excerpt, SR).unwrap();
        assert!(close(e.bpm, 98.0, 0.3), "{e:?}");
    }

    #[test]
    fn sounds_without_rhythm_give_no_tempo() {
        let sr = SR as f32;
        // Nappe tenue.
        let pad: Vec<f32> = (0..SR as usize * 4)
            .map(|i| {
                let t = i as f32 / sr;
                0.3 * (2.0 * std::f32::consts::PI * 220.0 * t).sin()
                    + 0.2 * (2.0 * std::f32::consts::PI * 331.0 * t).sin()
            })
            .collect();
        assert_eq!(estimate_bpm(&pad, SR), None);
        // Coup isolé.
        let mut one = synth::kick(SR);
        one.resize(SR as usize * 3, 0.0);
        assert_eq!(estimate_bpm(&one, SR), None);
        // Bruit blanc.
        let mut x = 0x1234_5678u32;
        let noise: Vec<f32> = (0..SR as usize * 4)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x as f32 / u32::MAX as f32) - 0.5
            })
            .collect();
        assert_eq!(estimate_bpm(&noise, SR), None);
        // Silence et son trop court.
        assert_eq!(estimate_bpm(&vec![0.0; SR as usize * 2], SR), None);
        assert_eq!(estimate_bpm(&synth::snare(SR), SR), None);
    }

    #[test]
    fn irregular_hits_are_not_trusted() {
        // Des coups placés au hasard : pas de tempo, ou au mieux une fiabilité faible.
        let snare = synth::snare(SR);
        for seed in [0x9e37_79b9u32, 0x1234_5678, 0xdead_beef, 0x0bad_cafe, 42] {
            let mut d = vec![0.0f32; SR as usize * 6];
            let mut x = seed;
            let mut at = 0usize;
            while at + snare.len() < d.len() {
                for (o, s) in d[at..].iter_mut().zip(&snare) {
                    *o += s;
                }
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                at += SR as usize / 10 + (x as usize % (SR as usize * 7 / 10));
            }
            if let Some(e) = estimate_bpm(&d, SR) {
                assert_eq!(e.reliability(), "faible", "graine {seed:x} → {e:?}");
            }
        }
    }

    #[test]
    fn a_bar_lasts_240_over_bpm() {
        assert!((bar_seconds(120.0) - 2.0).abs() < 1e-9);
        assert!((bar_seconds(90.0) - 240.0 / 90.0).abs() < 1e-9);
    }

    #[test]
    fn auto_loop_from_the_zone_start_is_one_or_two_bars_long() {
        let data = vec![0.1f32; SR as usize * 10];
        let (a, b) = auto_loop(&data, SR, 1000, 90.0, 1, LoopAnchor::ZoneStart).unwrap();
        assert_eq!(a, 1000);
        assert_eq!(b - a, (240.0 / 90.0 * SR as f64).round() as usize);
        let (a2, b2) = auto_loop(&data, SR, 1000, 90.0, 2, LoopAnchor::ZoneStart).unwrap();
        assert_eq!(a2, 1000);
        assert_eq!(b2 - a2, (480.0 / 90.0 * SR as f64).round() as usize);
    }

    #[test]
    fn auto_loop_skips_leading_silence_to_the_first_hit() {
        let mut data = vec![0.0f32; SR as usize * 6];
        let hit = 12_345;
        for i in 0..2000 {
            data[hit + i] = 0.9 * (-(i as f32) / 300.0).exp() * if i % 2 == 0 { 1.0 } else { -1.0 };
        }
        // Un peu de souffle avant le coup : ignoré.
        for x in data[..hit].iter_mut().step_by(7) {
            *x = 0.003;
        }
        assert_eq!(first_hit(&data, SR), Some(hit));
        let (a, b) = auto_loop(&data, SR, 0, 120.0, 1, LoopAnchor::FirstHit).unwrap();
        assert_eq!((a, b), (hit, hit + 2 * SR as usize));
        // Le départ est cherché après DÉBUT, pas avant.
        let (a, _) =
            auto_loop(&data, SR, hit + 5000, 120.0, 1, LoopAnchor::FirstHit).unwrap_or((0, 0));
        assert_ne!(a, hit);
    }

    #[test]
    fn auto_loop_refuses_what_it_cannot_do() {
        let data = vec![0.2f32; SR as usize * 3]; // 3 s : une mesure à 120, pas deux
        assert!(auto_loop(&data, SR, 0, 120.0, 1, LoopAnchor::ZoneStart).is_ok());
        match auto_loop(&data, SR, 0, 120.0, 2, LoopAnchor::ZoneStart) {
            Err(AutoLoopError::TooShort { bars }) => assert!((bars - 1.5).abs() < 0.01),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            auto_loop(&data, SR, 0, f32::NAN, 1, LoopAnchor::ZoneStart),
            Err(AutoLoopError::NoTempo)
        );
        let silence = vec![0.0f32; SR as usize * 5];
        assert_eq!(
            auto_loop(&silence, SR, 0, 120.0, 1, LoopAnchor::FirstHit),
            Err(AutoLoopError::NoHit)
        );
    }

    /// De bout en bout : on rend 4 mesures de boom bap précédées d'un blanc, on détecte le tempo,
    /// on fait une boucle d'une mesure au premier coup : elle tombe pile sur la première mesure
    /// et son tempo, mesuré à nouveau, est le même.
    #[test]
    fn auto_loop_on_a_rendered_groove() {
        let bpm = 92.0;
        let groove = render(BOOM_BAP, bpm, 50.0, 4, 0.0);
        let lead = SR as usize / 4;
        let mut data = vec![0.0f32; lead];
        data.extend_from_slice(&groove);
        let est = estimate_bpm(&data[lead..], SR).expect("tempo");
        assert!(close(est.bpm, bpm, 0.3), "{est:?}");
        for bars in [1u32, 2] {
            let (a, b) = auto_loop(&data, SR, 0, est.bpm, bars, LoopAnchor::FirstHit).unwrap();
            assert!(
                a.abs_diff(lead) <= SR as usize / 200,
                "départ {a} vs {lead}"
            );
            let secs = (b - a) as f32 / SR as f32;
            assert!(close(secs, bars as f32 * 240.0 / bpm, 0.01), "{secs}");
            let again = estimate_bpm(&data[a..b], SR).expect("tempo de la boucle");
            assert_eq!(again.loop_beats, Some(4 * bars), "{again:?}");
            assert!(close(again.bpm, bpm, 0.3), "{again:?}");
        }
    }
}
