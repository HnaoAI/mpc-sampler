//! Étirement temporel (« time-stretch ») : change la durée, donc le tempo, d'un son sans
//! changer sa hauteur.
//!
//! On utilise [Signalsmith Stretch](https://signalsmith-audio.co.uk/code/stretch/) (licence MIT,
//! via la crate `signalsmith-stretch`) : un vocodeur de phase qui garde les fréquences de chaque
//! composante et recolle les phases. Tout est calculé sur la machine, sans réseau.
//!
//! Limites, à garder en tête :
//! - entre −10 % et +10 % de tempo, la différence est très difficile à entendre ;
//! - au-delà d'environ ±25 %, les attaques (caisse claire, charleston) deviennent un peu moins
//!   sèches et les sons tenus prennent une légère couleur « métallique » ou « phasée » ;
//! - on se limite à ×0,5…×2 en durée (moitié ou double du tempo) : plus loin, le son se dégrade
//!   nettement, quel que soit l'algorithme.

use signalsmith_stretch::Stretch;

/// Rapport de durée le plus court accepté (le son va deux fois plus vite).
pub const MIN_RATIO: f64 = 0.5;
/// Rapport de durée le plus long accepté (le son va deux fois moins vite).
pub const MAX_RATIO: f64 = 2.0;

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
pub fn quality(ratio: f64) -> &'static str {
    let change = (ratio - 1.0).abs().max((1.0 / ratio - 1.0).abs());
    if change <= 0.10 {
        "transparent"
    } else if change <= 0.25 {
        "très bon"
    } else {
        "audible : attaques un peu adoucies"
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

/// Étire un son mono : la durée est multipliée par `ratio`, la hauteur ne change pas.
/// Le résultat fait exactement [`stretched_len`] échantillons.
pub fn stretch(data: &[f32], sample_rate: u32, ratio: f64) -> Vec<f32> {
    let out_len = stretched_len(data.len(), ratio);
    if data.is_empty() || out_len == 0 || sample_rate == 0 {
        return vec![0.0; out_len];
    }
    if (ratio - 1.0).abs() < 1e-9 {
        return data.to_vec();
    }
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

    #[test]
    fn la_hauteur_ne_change_pas() {
        let a = sine(440.0, 2.0);
        for ratio in [0.8, 1.25, 1.5] {
            let out = stretch(&a, SR, ratio);
            assert_eq!(out.len(), stretched_len(a.len(), ratio));
            let f = freq(&out);
            assert!((f - 440.0).abs() < 3.0, "ratio {ratio} : {f} Hz");
        }
    }

    #[test]
    fn le_volume_est_garde() {
        let a = sine(220.0, 2.0);
        let out = stretch(&a, SR, 1.2);
        let rms = |d: &[f32]| (d.iter().map(|x| x * x).sum::<f32>() / d.len() as f32).sqrt();
        let (r0, r1) = (
            rms(&a),
            rms(&out[SR as usize / 4..out.len() - SR as usize / 4]),
        );
        assert!((r1 / r0 - 1.0).abs() < 0.15, "{r0} → {r1}");
    }

    #[test]
    fn sons_tres_courts_et_vides() {
        assert!(stretch(&[], SR, 1.5).is_empty());
        let short = sine(1000.0, 0.01);
        let out = stretch(&short, SR, 1.5);
        assert_eq!(out.len(), stretched_len(short.len(), 1.5));
        assert!(out.iter().all(|x| x.is_finite()));
    }

    #[test]
    fn limites_et_rapport() {
        assert!((ratio_for(100.0, 80.0) - 1.25).abs() < 1e-9);
        assert!(ratio_ok(1.25) && !ratio_ok(2.5) && !ratio_ok(0.4) && !ratio_ok(f64::NAN));
        assert_eq!(quality(1.05), "transparent");
        assert_eq!(quality(0.85), "très bon");
        assert_eq!(map_position(1000, 1.5), 1500);
    }
}
