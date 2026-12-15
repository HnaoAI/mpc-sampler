//! Chargement des samples (WAV) et préparation au taux du moteur, avec ou sans couleur MPC.

use std::path::Path;

use anyhow::{Context, Result};

use crate::dsp::{self, ColourParams};

/// Un son prêt à jouer : mono, au taux d'échantillonnage du moteur.
#[derive(Clone, Debug)]
pub struct Sample {
    pub name: String,
    pub data: Vec<f32>,
}

impl Sample {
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
        Self {
            name: name.to_string(),
            data,
        }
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
