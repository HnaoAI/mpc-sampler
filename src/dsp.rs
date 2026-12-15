//! Traitement « couleur MPC » appliqué une fois, au chargement de chaque sample.
//!
//! Chaîne : saturation douce -> filtre anti-repliement + passage à 40 kHz ->
//! quantification 12 bits non linéaire -> filtre de reconstruction + retour au taux du moteur.
//! La courbe non linéaire exacte de la machine n'est pas publiée : on l'approche par une
//! loi µ paramétrable (`mu`), à régler à l'oreille.

use std::f64::consts::PI;

/// Réglages de la couleur sonore.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColourParams {
    /// Fréquence d'échantillonnage interne simulée (Hz). MPC60 : 40 000.
    pub sample_rate: u32,
    /// Résolution du convertisseur simulé. MPC60 : 12.
    pub bits: u32,
    /// Intensité de la courbe non linéaire (0 = linéaire). Plus elle est forte,
    /// plus les sons faibles sont fins et les sons forts granuleux.
    pub mu: f64,
    /// Saturation de l'étage d'entrée (0 = aucune, 1 = forte).
    pub drive: f64,
    /// Fréquence de coupure des filtres d'entrée et de sortie (Hz). MPC60 : ~18 000.
    pub cutoff_hz: f64,
}

impl Default for ColourParams {
    fn default() -> Self {
        Self {
            sample_rate: 40_000,
            bits: 12,
            mu: 24.0,
            drive: 0.15,
            cutoff_hz: 18_000.0,
        }
    }
}

/// Applique la couleur MPC à un signal mono échantillonné à `sr_in`, rendu à `sr_out`.
pub fn mpc_colour(input: &[f32], sr_in: u32, sr_out: u32, p: &ColourParams) -> Vec<f32> {
    let saturated: Vec<f32> = input.iter().map(|&x| saturate(x, p.drive)).collect();
    let mut inner = resample(&saturated, sr_in, p.sample_rate, p.cutoff_hz);
    for x in inner.iter_mut() {
        *x = quantize_nonlinear(*x, p.bits, p.mu);
    }
    resample(&inner, p.sample_rate, sr_out, p.cutoff_hz)
}

/// Saturation douce (tanh) normalisée : gain unitaire pour les petits signaux, 0 dBFS conservé.
pub fn saturate(x: f32, drive: f64) -> f32 {
    if drive <= 0.0 {
        return x;
    }
    let k = 1.0 + 4.0 * drive;
    ((k * x as f64).tanh() / k.tanh()) as f32
}

/// Quantification sur `bits` bits après compression par loi µ, puis expansion inverse.
pub fn quantize_nonlinear(x: f32, bits: u32, mu: f64) -> f32 {
    let x = (x as f64).clamp(-1.0, 1.0);
    let levels = ((1u64 << (bits - 1)) - 1) as f64; // 2047 pour 12 bits
    if mu <= 0.0 {
        return ((x * levels).round() / levels) as f32;
    }
    let ln1mu = (1.0 + mu).ln();
    let y = x.signum() * (1.0 + mu * x.abs()).ln() / ln1mu;
    let q = (y * levels).round() / levels;
    (q.signum() * ((1.0 + mu).powf(q.abs()) - 1.0) / mu) as f32
}

/// Rééchantillonnage par sinus cardinal fenêtré (Blackman), avec filtre passe-bas intégré.
/// La coupure effective est `min(cutoff_hz, 0.95 × Nyquist le plus bas)`.
pub fn resample(input: &[f32], sr_in: u32, sr_out: u32, cutoff_hz: f64) -> Vec<f32> {
    if input.is_empty() {
        return Vec::new();
    }
    const HALF: i64 = 32;
    let nyq = 0.5 * sr_in.min(sr_out) as f64;
    let fc = cutoff_hz.min(0.95 * nyq) / sr_in as f64; // coupure normalisée (cycles/échantillon d'entrée)
    let ratio = sr_in as f64 / sr_out as f64;
    let out_len = ((input.len() as f64) / ratio).ceil() as usize;
    let mut out = Vec::with_capacity(out_len);
    for n in 0..out_len {
        let t = n as f64 * ratio;
        let centre = t.floor() as i64;
        let (mut acc, mut wsum) = (0.0f64, 0.0f64);
        for k in (centre - HALF + 1)..=(centre + HALF) {
            let d = t - k as f64;
            let w = kernel(d, fc, HALF as f64);
            wsum += w;
            if k >= 0 && (k as usize) < input.len() {
                acc += w * input[k as usize] as f64;
            }
        }
        out.push(if wsum.abs() > 1e-12 {
            (acc / wsum) as f32
        } else {
            0.0
        });
    }
    out
}

fn kernel(d: f64, fc: f64, half: f64) -> f64 {
    if d.abs() >= half {
        return 0.0;
    }
    let x = 2.0 * fc * d;
    let sinc = if x.abs() < 1e-12 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    };
    let w = 0.42 + 0.5 * (PI * d / half).cos() + 0.08 * (2.0 * PI * d / half).cos();
    2.0 * fc * sinc * w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantize_has_4095_levels_at_12_bits() {
        let mut seen: Vec<i64> = (0..200_001)
            .map(|i| -1.0 + i as f32 * 1e-5)
            .map(|x| (quantize_nonlinear(x, 12, 0.0) * 2047.0).round() as i64)
            .collect();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), 4095);
    }

    #[test]
    fn nonlinear_is_finer_near_zero() {
        // Un signal très faible garde plus de précision en non linéaire qu'en linéaire.
        let x = 0.0003f32;
        let lin_err = (quantize_nonlinear(x, 12, 0.0) - x).abs();
        let nl_err = (quantize_nonlinear(x, 12, 24.0) - x).abs();
        assert!(nl_err < lin_err, "nl {nl_err} vs lin {lin_err}");
        // Et 0 dBFS reste 0 dBFS.
        assert!((quantize_nonlinear(1.0, 12, 24.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn resample_keeps_length_ratio_and_dc() {
        let input = vec![0.5f32; 44_100];
        let out = resample(&input, 44_100, 40_000, 18_000.0);
        assert_eq!(out.len(), 40_000);
        assert!((out[20_000] - 0.5).abs() < 1e-3);
    }

    #[test]
    fn resample_removes_content_above_cutoff() {
        // Sinusoïde à 21 kHz (au-dessus de la coupure de 18 kHz) : doit quasiment disparaître.
        let sr = 48_000;
        let input: Vec<f32> = (0..sr)
            .map(|i| (2.0 * PI * 21_000.0 * i as f64 / sr as f64).sin() as f32)
            .collect();
        let out = mpc_colour(
            &input,
            sr,
            sr,
            &ColourParams {
                drive: 0.0,
                ..Default::default()
            },
        );
        let rms = (out[1000..sr as usize - 1000]
            .iter()
            .map(|x| (x * x) as f64)
            .sum::<f64>()
            / (sr as f64 - 2000.0))
            .sqrt();
        assert!(rms < 0.05, "rms {rms}");
    }
}
