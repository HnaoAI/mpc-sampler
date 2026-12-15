//! Lecture et écriture des formats audio courants.
//!
//! - Lecture (symphonia) : WAV, AIFF, MP3, FLAC, OGG Vorbis, M4A/AAC, ALAC, CAF.
//! - Écriture : WAV (16 bits), AIFF (16 bits), FLAC (16 bits), MP3 (LAME, 320 kb/s).

use std::fs::File;
use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

/// Extensions proposées dans les boîtes de dialogue d'ouverture.
pub const READ_EXTENSIONS: &[&str] = &[
    "wav", "aif", "aiff", "mp3", "flac", "ogg", "m4a", "aac", "mp4", "caf",
];

/// Un son décodé : échantillons entrelacés en f32, nombre de canaux, fréquence.
pub struct Decoded {
    pub samples: Vec<f32>,
    pub channels: usize,
    pub sample_rate: u32,
}

impl Decoded {
    pub fn to_mono(&self) -> Vec<f32> {
        let ch = self.channels.max(1);
        self.samples
            .chunks(ch)
            .map(|f| f.iter().sum::<f32>() / ch as f32)
            .collect()
    }
}

/// Décode n'importe quel fichier audio pris en charge.
pub fn decode_file(path: &Path) -> Result<Decoded> {
    let file = File::open(path).with_context(|| format!("ouverture de {}", path.display()))?;
    let mss = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .with_context(|| format!("format non reconnu : {}", path.display()))?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| anyhow!("aucune piste audio"))?;
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| anyhow!("paramètres audio absents"))?
        .clone();
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .context("codec non pris en charge")?;

    let mut samples: Vec<f32> = Vec::new();
    let mut chunk: Vec<f32> = Vec::new();
    let mut channels = params.channels.as_ref().map(|c| c.count()).unwrap_or(0);
    let mut sample_rate = params.sample_rate.unwrap_or(0);
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(SymError::ResetRequired) => break,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e.into()),
        };
        if packet.track_id != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(buf) => {
                channels = buf.spec().channels().count();
                sample_rate = buf.spec().rate();
                buf.copy_to_vec_interleaved(&mut chunk);
                samples.extend_from_slice(&chunk);
            }
            Err(SymError::DecodeError(_)) => continue, // paquet abîmé : on saute
            Err(e) => return Err(e.into()),
        }
    }
    if channels == 0 || sample_rate == 0 {
        bail!("fichier audio vide ou illisible : {}", path.display());
    }
    Ok(Decoded {
        samples,
        channels,
        sample_rate,
    })
}

/// Formats d'export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Wav,
    Aiff,
    Flac,
    Mp3,
}

impl ExportFormat {
    pub const ALL: [ExportFormat; 4] = [
        ExportFormat::Wav,
        ExportFormat::Aiff,
        ExportFormat::Flac,
        ExportFormat::Mp3,
    ];

    pub fn extension(self) -> &'static str {
        match self {
            Self::Wav => "wav",
            Self::Aiff => "aiff",
            Self::Flac => "flac",
            Self::Mp3 => "mp3",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Wav => "WAV",
            Self::Aiff => "AIFF",
            Self::Flac => "FLAC",
            Self::Mp3 => "MP3 320 kb/s",
        }
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "wav" => Self::Wav,
            "aif" | "aiff" => Self::Aiff,
            "flac" => Self::Flac,
            "mp3" => Self::Mp3,
            _ => return None,
        })
    }
}

fn to_i16(x: f32) -> i16 {
    (x.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16
}

/// Écrit un signal entrelacé (`channels` canaux) dans le format déduit de l'extension du fichier.
pub fn write_file(
    path: &Path,
    interleaved: &[f32],
    channels: usize,
    sample_rate: u32,
) -> Result<()> {
    let fmt = ExportFormat::from_path(path).ok_or_else(|| {
        anyhow!(
            "extension inconnue (wav, aiff, flac ou mp3) : {}",
            path.display()
        )
    })?;
    let bytes = match fmt {
        ExportFormat::Wav => {
            let spec = hound::WavSpec {
                channels: channels as u16,
                sample_rate,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            let mut w = hound::WavWriter::create(path, spec)
                .with_context(|| format!("création de {}", path.display()))?;
            for &x in interleaved {
                w.write_sample(to_i16(x))?;
            }
            w.finalize()?;
            return Ok(());
        }
        ExportFormat::Aiff => encode_aiff(interleaved, channels, sample_rate),
        ExportFormat::Flac => encode_flac(interleaved, channels, sample_rate)?,
        ExportFormat::Mp3 => encode_mp3(interleaved, channels, sample_rate)?,
    };
    std::fs::write(path, bytes).with_context(|| format!("écriture de {}", path.display()))
}

/// AIFF 16 bits gros-boutiste.
pub fn encode_aiff(interleaved: &[f32], channels: usize, sample_rate: u32) -> Vec<u8> {
    let frames = (interleaved.len() / channels.max(1)) as u32;
    let data_len = interleaved.len() as u32 * 2;
    let mut out = Vec::with_capacity(54 + data_len as usize);
    out.extend_from_slice(b"FORM");
    out.extend_from_slice(&(4 + 26 + 16 + data_len).to_be_bytes());
    out.extend_from_slice(b"AIFF");
    out.extend_from_slice(b"COMM");
    out.extend_from_slice(&18u32.to_be_bytes());
    out.extend_from_slice(&(channels as u16).to_be_bytes());
    out.extend_from_slice(&frames.to_be_bytes());
    out.extend_from_slice(&16u16.to_be_bytes());
    out.extend_from_slice(&f80_be(sample_rate as f64));
    out.extend_from_slice(b"SSND");
    out.extend_from_slice(&(8 + data_len).to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes()); // offset
    out.extend_from_slice(&0u32.to_be_bytes()); // block size
    for &x in interleaved {
        out.extend_from_slice(&to_i16(x).to_be_bytes());
    }
    out
}

/// Flottant étendu 80 bits (IEEE 754), utilisé par AIFF pour la fréquence d'échantillonnage.
fn f80_be(v: f64) -> [u8; 10] {
    let mut out = [0u8; 10];
    if v <= 0.0 {
        return out;
    }
    let exp = v.log2().floor() as i32;
    let mantissa = (v / 2f64.powi(exp) * (1u64 << 63) as f64) as u64;
    let e = (exp + 16383) as u16;
    out[..2].copy_from_slice(&e.to_be_bytes());
    out[2..].copy_from_slice(&mantissa.to_be_bytes());
    out
}

/// FLAC 16 bits (encodeur pur Rust).
pub fn encode_flac(interleaved: &[f32], channels: usize, sample_rate: u32) -> Result<Vec<u8>> {
    use flacenc::component::BitRepr;
    use flacenc::error::Verify;
    let samples: Vec<i32> = interleaved.iter().map(|&x| to_i16(x) as i32).collect();
    let config = flacenc::config::Encoder::default()
        .into_verified()
        .map_err(|e| anyhow!("configuration FLAC : {e:?}"))?;
    let source =
        flacenc::source::MemSource::from_samples(&samples, channels, 16, sample_rate as usize);
    let stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size)
        .map_err(|e| anyhow!("encodage FLAC : {e:?}"))?;
    let mut sink = flacenc::bitsink::ByteSink::new();
    stream
        .write(&mut sink)
        .map_err(|e| anyhow!("écriture FLAC : {e:?}"))?;
    Ok(add_flac_padding(sink.as_slice()))
}

/// Corrige STREAMINFO et ajoute un bloc PADDING après lui, comme le font la plupart des encodeurs :
/// certains lecteurs (dont symphonia) refusent un fichier dont le seul bloc de métadonnées est STREAMINFO.
fn add_flac_padding(flac: &[u8]) -> Vec<u8> {
    // "fLaC" (4) + en-tête de bloc (4) + STREAMINFO (34)
    const END: usize = 4 + 4 + 34;
    if flac.len() < END || &flac[..4] != b"fLaC" || flac[4] & 0x7F != 0 || flac[4] & 0x80 == 0 {
        return flac.to_vec();
    }
    let pad_len: u32 = 1024;
    let mut out = Vec::with_capacity(flac.len() + 4 + pad_len as usize);
    out.extend_from_slice(&flac[..END]);
    out[4] &= 0x7F; // STREAMINFO n'est plus le dernier bloc
                    // flacenc compte le dernier bloc (plus court) dans la taille minimale, ce que la norme exclut
                    // et que symphonia refuse : on aligne la taille minimale sur la taille fixe des blocs.
    let (min, max) = (8, 10);
    let max_block = [out[max], out[max + 1]];
    out[min..min + 2].copy_from_slice(&max_block);
    out.push(0x80 | 1); // PADDING, dernier bloc
    out.extend_from_slice(&pad_len.to_be_bytes()[1..]);
    out.resize(out.len() + pad_len as usize, 0);
    out.extend_from_slice(&flac[END..]);
    out
}

/// MP3 320 kb/s (LAME).
pub fn encode_mp3(interleaved: &[f32], channels: usize, sample_rate: u32) -> Result<Vec<u8>> {
    use mp3lame_encoder::{Bitrate, Builder, DualPcm, FlushNoGap, Quality};
    let mut b = Builder::new().ok_or_else(|| anyhow!("LAME indisponible"))?;
    b.set_num_channels(2).map_err(|e| anyhow!("{e:?}"))?;
    b.set_sample_rate(sample_rate)
        .map_err(|e| anyhow!("{e:?}"))?;
    b.set_brate(Bitrate::Kbps320)
        .map_err(|e| anyhow!("{e:?}"))?;
    b.set_quality(Quality::Best).map_err(|e| anyhow!("{e:?}"))?;
    let mut enc = b.build().map_err(|e| anyhow!("{e:?}"))?;
    let ch = channels.max(1);
    let left: Vec<i16> = interleaved.chunks(ch).map(|f| to_i16(f[0])).collect();
    let right: Vec<i16> = interleaved
        .chunks(ch)
        .map(|f| to_i16(f[(ch > 1) as usize]))
        .collect();
    let mut out = Vec::new();
    for (l, r) in left.chunks(8192).zip(right.chunks(8192)) {
        out.reserve(mp3lame_encoder::max_required_buffer_size(l.len()));
        enc.encode_to_vec(DualPcm { left: l, right: r }, &mut out)
            .map_err(|e| anyhow!("encodage MP3 : {e:?}"))?;
    }
    out.reserve(7200);
    enc.flush_to_vec::<FlushNoGap>(&mut out)
        .map_err(|e| anyhow!("fin MP3 : {e:?}"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(sr: u32, secs: f32) -> Vec<f32> {
        let n = (sr as f32 * secs) as usize;
        (0..n)
            .flat_map(|i| {
                let v = 0.5 * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / sr as f32).sin();
                [v, v]
            })
            .collect()
    }

    fn round_trip(ext: &str) -> Decoded {
        let dir = std::env::temp_dir().join(format!("mpc-sampler-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("tone.{ext}"));
        write_file(&path, &tone(44_100, 1.0), 2, 44_100).unwrap();
        let d = decode_file(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        d
    }

    fn check(d: &Decoded, min_frames: usize) {
        assert_eq!(d.channels, 2);
        assert_eq!(d.sample_rate, 44_100);
        let frames = d.samples.len() / 2;
        assert!(frames >= min_frames, "{frames} frames");
        let peak = d.samples.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!((peak - 0.5).abs() < 0.05, "crête {peak}");
    }

    #[test]
    fn wav_round_trip() {
        check(&round_trip("wav"), 44_100);
    }

    #[test]
    fn aiff_round_trip() {
        check(&round_trip("aiff"), 44_100);
    }

    #[test]
    fn flac_round_trip() {
        check(&round_trip("flac"), 44_100);
    }

    #[test]
    fn mp3_round_trip() {
        check(&round_trip("mp3"), 43_000); // MP3 ajoute ou retire quelques centaines d'échantillons
    }

    #[test]
    fn f80_of_44100() {
        assert_eq!(f80_be(44_100.0), [0x40, 0x0E, 0xAC, 0x44, 0, 0, 0, 0, 0, 0]);
    }
}
