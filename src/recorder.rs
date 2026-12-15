//! Enregistrement d'un sample depuis une entrée audio (micro, carte son, ou BlackHole pour capter le son du Mac).

use anyhow::{anyhow, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample as _, SizedSample};

/// Noms des entrées audio disponibles (l'entrée par défaut en premier).
pub fn input_names() -> Vec<String> {
    let host = cpal::default_host();
    let default = host.default_input_device().map(|d| d.to_string());
    let mut names: Vec<String> = host
        .input_devices()
        .map(|it| it.map(|d| d.to_string()).collect())
        .unwrap_or_default();
    if let Some(def) = default {
        names.retain(|n| *n != def);
        names.insert(0, def);
    }
    names
}

/// Un enregistrement en cours ; s'arrête quand on le lâche.
pub struct Recording {
    _stream: cpal::Stream,
    rx: rtrb::Consumer<f32>,
    pub sample_rate: u32,
    /// Seuil de déclenchement (0 = démarre tout de suite).
    pub threshold: f32,
    started: bool,
    pub data: Vec<f32>,
    /// Niveau crête récent, pour le vu-mètre.
    pub level: f32,
}

impl Recording {
    /// Démarre l'enregistrement sur l'entrée `name` (ou l'entrée par défaut si `None`).
    pub fn start(name: Option<&str>, threshold: f32) -> Result<Self> {
        let host = cpal::default_host();
        let device = match name {
            Some(n) => host
                .input_devices()?
                .find(|d| d.to_string() == n)
                .ok_or_else(|| anyhow!("entrée introuvable : {n}"))?,
            None => host
                .default_input_device()
                .ok_or_else(|| anyhow!("aucune entrée audio"))?,
        };
        let supported = device
            .default_input_config()
            .context("configuration de l'entrée audio")?;
        let sample_rate = supported.sample_rate();
        let channels = supported.channels() as usize;
        let config = supported.config();
        // 4 secondes de marge entre le thread audio et l'interface.
        let (tx, rx) = rtrb::RingBuffer::new(sample_rate as usize * 4);
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => build::<f32>(&device, config, channels, tx)?,
            cpal::SampleFormat::I16 => build::<i16>(&device, config, channels, tx)?,
            cpal::SampleFormat::I32 => build::<i32>(&device, config, channels, tx)?,
            cpal::SampleFormat::U16 => build::<u16>(&device, config, channels, tx)?,
            other => return Err(anyhow!("format d'entrée non géré : {other:?}")),
        };
        stream.play().context("démarrage de l'enregistrement")?;
        Ok(Self {
            _stream: stream,
            rx,
            sample_rate,
            threshold,
            started: threshold <= 0.0,
            data: Vec::new(),
            level: 0.0,
        })
    }

    /// Récupère ce qui est arrivé depuis le dernier appel. À appeler régulièrement.
    pub fn poll(&mut self) {
        self.level *= 0.85;
        while let Ok(x) = self.rx.pop() {
            self.level = self.level.max(x.abs());
            if !self.started && x.abs() >= self.threshold {
                self.started = true;
            }
            if self.started {
                self.data.push(x);
            }
        }
    }

    /// Vrai une fois le seuil franchi.
    pub fn is_capturing(&self) -> bool {
        self.started
    }

    pub fn seconds(&self) -> f32 {
        self.data.len() as f32 / self.sample_rate as f32
    }

    /// Arrête et renvoie le son enregistré (mono) et sa fréquence.
    pub fn finish(mut self) -> (Vec<f32>, u32) {
        self.poll();
        (self.data, self.sample_rate)
    }
}

fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    channels: usize,
    mut tx: rtrb::Producer<f32>,
) -> Result<cpal::Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let stream = device.build_input_stream(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            for frame in data.chunks(channels.max(1)) {
                let mono =
                    frame.iter().map(|s| f32::from_sample(*s)).sum::<f32>() / frame.len() as f32;
                let _ = tx.push(mono);
            }
        },
        |err| eprintln!("erreur d'enregistrement : {err}"),
        None,
    )?;
    Ok(stream)
}
