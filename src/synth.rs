//! Batterie synthétique minimale, pour essayer l'app sans fichiers de samples.

use std::f32::consts::PI;

/// Pseudo-aléatoire déterministe (xorshift), pour que le rendu soit reproductible.
struct Noise(u32);
impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

pub fn kick(sr: u32) -> Vec<f32> {
    let n = (sr as f32 * 0.45) as usize;
    let mut phase = 0.0f32;
    (0..n)
        .map(|i| {
            let t = i as f32 / sr as f32;
            let freq = 45.0 + 110.0 * (-t * 30.0).exp();
            phase += 2.0 * PI * freq / sr as f32;
            0.95 * phase.sin() * (-t * 7.0).exp()
        })
        .collect()
}

pub fn snare(sr: u32) -> Vec<f32> {
    let n = (sr as f32 * 0.25) as usize;
    let mut noise = Noise(0x1234_5678);
    let mut lp = 0.0f32;
    (0..n)
        .map(|i| {
            let t = i as f32 / sr as f32;
            let w = noise.next();
            lp += 0.6 * (w - lp);
            let body = (2.0 * PI * 185.0 * t).sin() * (-t * 25.0).exp();
            0.5 * body + 0.6 * (w - 0.5 * lp) * (-t * 18.0).exp()
        })
        .collect()
}

pub fn hat(sr: u32) -> Vec<f32> {
    let n = (sr as f32 * 0.08) as usize;
    let mut noise = Noise(0x9e37_79b9);
    let mut prev = 0.0f32;
    (0..n)
        .map(|i| {
            let t = i as f32 / sr as f32;
            let w = noise.next();
            let hp = w - prev; // passe-haut simple
            prev = w;
            0.35 * hp * (-t * 60.0).exp()
        })
        .collect()
}

/// Les sons du kit de démo, dans l'ordre des pads 1, 2, 3.
pub fn demo_kit(sr: u32) -> Vec<(&'static str, Vec<f32>)> {
    vec![("kick", kick(sr)), ("snare", snare(sr)), ("hat", hat(sr))]
}
