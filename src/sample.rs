//! Chargement des samples (tous formats) et préparation au taux du moteur, avec ou sans couleur MPC.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};

use crate::dsp::{self, ColourParams};

/// Un son prêt à jouer : mono, au taux d'échantillonnage du moteur.
///
/// Les données sont partagées (`Arc`) : les tranches d'un même son découpé et les réglages
/// de début/fin ne recopient pas l'audio.
#[derive(Clone, Debug)]
pub struct Sample {
    pub name: String,
    pub data: Arc<Vec<f32>>,
    /// Zone jouée : de `start` (inclus) à `end` (exclu), en échantillons.
    pub start: usize,
    pub end: usize,
    /// Rejoue la zone en boucle jusqu'au prochain coup sur le même pad ou à l'arrêt.
    pub looping: bool,
}

impl Sample {
    /// Un son entier, sans boucle.
    pub fn new(name: &str, data: Vec<f32>) -> Self {
        let end = data.len();
        Self {
            name: name.to_string(),
            data: Arc::new(data),
            start: 0,
            end,
            looping: false,
        }
    }

    /// Le même audio avec une autre zone de lecture (bornée à la longueur du son).
    pub fn with_region(&self, start: usize, end: usize, looping: bool) -> Self {
        let len = self.data.len();
        let end = end.min(len);
        let start = start.min(end.saturating_sub(1));
        Self {
            name: self.name.clone(),
            data: self.data.clone(),
            start,
            end,
            looping,
        }
    }

    /// Longueur de la zone jouée.
    pub fn region_len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    /// Prépare un signal mono : couleur MPC si `colour` est fourni, sinon simple conversion de taux.
    pub fn prepare(
        name: &str,
        mono: &[f32],
        sr_in: u32,
        sr_engine: u32,
        colour: Option<&ColourParams>,
    ) -> Self {
        let data = match colour {
            Some(p) => dsp::mpc_colour(mono, sr_in, sr_engine, p),
            None if sr_in == sr_engine => mono.to_vec(),
            None => dsp::resample(mono, sr_in, sr_engine, f64::INFINITY),
        };
        Self::new(name, data)
    }

    /// Charge un fichier audio (WAV, AIFF, MP3, FLAC, OGG, M4A…), mixé en mono.
    pub fn load_file(path: &Path, sr_engine: u32, colour: Option<&ColourParams>) -> Result<Self> {
        let (mono, sr) = read_audio_mono(path)?;
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok(Self::prepare(&name, &mono, sr, sr_engine, colour))
    }
}

/// Lit un fichier audio de n'importe quel format pris en charge : (signal mono, fréquence).
pub fn read_audio_mono(path: &Path) -> Result<(Vec<f32>, u32)> {
    let d = crate::formats::decode_file(path)?;
    Ok((d.to_mono(), d.sample_rate))
}

/// Lit un WAV et renvoie (signal mono en f32, fréquence d'échantillonnage).
pub fn read_wav_mono(path: &Path) -> Result<(Vec<f32>, u32)> {
    let mut reader =
        hound::WavReader::open(path).with_context(|| format!("ouverture de {}", path.display()))?;
    let spec = reader.spec();
    let interleaved: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1i64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 * scale))
                .collect::<Result<_, _>>()?
        }
    };
    let ch = spec.channels.max(1) as usize;
    let mono = interleaved
        .chunks(ch)
        .map(|f| f.iter().sum::<f32>() / ch as f32)
        .collect();
    Ok((mono, spec.sample_rate))
}

/// Écrit un signal stéréo entrelacé en WAV 16 bits.
pub fn write_wav_stereo(path: &Path, interleaved: &[f32], sr: u32) -> Result<()> {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: sr,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec)
        .with_context(|| format!("création de {}", path.display()))?;
    for &x in interleaved {
        w.write_sample((x.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)?;
    }
    w.finalize()?;
    Ok(())
}

/// Écrit un signal mono en WAV 16 bits.
pub fn write_wav_mono(path: &Path, data: &[f32], sr: u32) -> Result<()> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: sr,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec)
        .with_context(|| format!("création de {}", path.display()))?;
    for &x in data {
        w.write_sample((x.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)?;
    }
    w.finalize()?;
    Ok(())
}

/// Détecte les attaques (débuts de coups) pour découper un son : renvoie les positions en échantillons,
/// la première étant toujours 0. `sensitivity` va de 0 (peu de tranches) à 1 (beaucoup).
pub fn detect_onsets(data: &[f32], sample_rate: u32, sensitivity: f32) -> Vec<usize> {
    let win = (sample_rate as usize / 200).max(1); // fenêtres de 5 ms
    let energies: Vec<f32> = data
        .chunks(win)
        .map(|c| c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32)
        .collect();
    let peak = energies.iter().cloned().fold(0.0f32, f32::max);
    if peak <= 0.0 {
        return vec![0];
    }
    let ratio = 8.0 - 6.0 * sensitivity.clamp(0.0, 1.0); // hausse d'énergie demandée
    let floor = peak * 0.002;
    let min_gap = (sample_rate as usize / 12).div_ceil(win); // ~80 ms entre deux attaques
    let mut onsets = vec![0usize];
    let mut last = 0usize;
    for i in 1..energies.len() {
        let prev = energies[i.saturating_sub(3)..i]
            .iter()
            .cloned()
            .fold(0.0f32, f32::max);
        if energies[i] > floor && energies[i] > prev * ratio && i - last >= min_gap {
            onsets.push(i * win);
            last = i;
        }
    }
    onsets
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_is_clamped_and_shares_audio() {
        let s = Sample::new("x", vec![0.0; 100]);
        let r = s.with_region(10, 500, true);
        assert_eq!((r.start, r.end, r.looping), (10, 100, true));
        assert!(Arc::ptr_eq(&s.data, &r.data));
        assert_eq!(r.region_len(), 90);
    }

    #[test]
    fn onsets_find_three_hits() {
        let sr = 10_000;
        let mut d = vec![0.0f32; sr as usize];
        for &at in &[0usize, 3000, 6500] {
            for i in 0..800 {
                d[at + i] = 0.8 * (-(i as f32) / 150.0).exp() * if i % 2 == 0 { 1.0 } else { -1.0 };
            }
        }
        let o = detect_onsets(&d, sr, 0.5);
        assert_eq!(o.len(), 3, "{o:?}");
        assert!(
            o[1].abs_diff(3000) < 60 && o[2].abs_diff(6500) < 60,
            "{o:?}"
        );
    }
}
