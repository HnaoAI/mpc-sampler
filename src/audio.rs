//! Sortie audio temps réel via cpal (Windows : WASAPI, macOS : CoreAudio, Linux : ALSA).

use anyhow::{anyhow, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};

use crate::engine::Engine;

/// Flux audio en cours ; le son s'arrête quand on le lâche.
pub struct AudioOutput {
    _stream: cpal::Stream,
    pub sample_rate: u32,
    pub channels: usize,
}

/// Taux d'échantillonnage de la carte son par défaut, pour préparer les samples avant d'ouvrir le flux.
pub fn default_sample_rate() -> Result<u32> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or_else(|| anyhow!("aucune sortie audio trouvée"))?;
    Ok(device
        .default_output_config()
        .context("configuration de la sortie audio")?
        .sample_rate())
}

/// Ouvre la sortie par défaut et y branche le moteur. Le moteur doit avoir été créé
/// au taux renvoyé par [`default_sample_rate`].
pub fn start(engine: Engine) -> Result<AudioOutput> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or_else(|| anyhow!("aucune sortie audio trouvée"))?;
    let supported = device
        .default_output_config()
        .context("configuration de la sortie audio")?;
    let sample_rate = supported.sample_rate();
    if sample_rate != engine.sample_rate() {
        return Err(anyhow!(
            "le moteur tourne à {} Hz mais la carte son à {sample_rate} Hz",
            engine.sample_rate()
        ));
    }
    let channels = supported.channels() as usize;
    let config = supported.config();
    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => build::<f32>(&device, config, engine, channels)?,
        cpal::SampleFormat::I16 => build::<i16>(&device, config, engine, channels)?,
        cpal::SampleFormat::U16 => build::<u16>(&device, config, engine, channels)?,
        cpal::SampleFormat::I32 => build::<i32>(&device, config, engine, channels)?,
        other => return Err(anyhow!("format audio non géré : {other:?}")),
    };
    stream.play().context("démarrage du flux audio")?;
    Ok(AudioOutput {
        _stream: stream,
        sample_rate,
        channels,
    })
}

fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut engine: Engine,
    channels: usize,
) -> Result<cpal::Stream>
where
    T: SizedSample + FromSample<f32>,
{
    let mut scratch: Vec<f32> = Vec::with_capacity(8192);
    let stream = device.build_output_stream(
        config,
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            scratch.resize(data.len(), 0.0);
            engine.process(&mut scratch, channels);
            for (d, s) in data.iter_mut().zip(scratch.iter()) {
                *d = T::from_sample(*s);
            }
        },
        |err| eprintln!("erreur audio : {err}"),
        None,
    )?;
    Ok(stream)
}
