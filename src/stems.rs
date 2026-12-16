//! Séparation d'un morceau en 4 stems : voix, batterie, basse et autres.
//!
//! Le calcul est fait par HT-Demucs v4 (licence MIT) au format ONNX, lancé par
//! ONNX Runtime (crate `stem-splitter-core`). Sur Mac, ONNX Runtime passe par Core ML,
//! ce qui fait tourner le réseau sur le GPU / Neural Engine : environ 12 s par minute
//! de musique sur un M3 Pro, 4 à 5 Go de mémoire pendant le calcul.
//!
//! Le modèle (~200 Mo) n'est pas livré avec l'application : il est téléchargé au premier
//! usage puis gardé en cache (`~/Library/Caches/dev.StemSplitter.stem-splitter-core`).
//! Le téléchargement est une étape à part ([`ensure_model`]) qui n'entre pas dans la
//! durée mesurée de la séparation ([`Separation::elapsed`]).
//!
//! Le morceau d'entrée peut être dans tous les formats lus par l'application (WAV, AIFF,
//! MP3, FLAC, OGG, M4A…) : il est décodé ici, puis confié au réseau en WAV stéréo.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use stem_splitter_core::{SplitOptions, SplitProgress};

use crate::dsp::ColourParams;
use crate::formats;
use crate::sample::Sample;

/// Les 4 stems produits par HT-Demucs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StemKind {
    Voix,
    Batterie,
    Basse,
    Autres,
}

impl StemKind {
    /// Ordre de sortie du modèle (et ordre de pose sur les pads).
    pub const ALL: [StemKind; 4] = [
        StemKind::Voix,
        StemKind::Batterie,
        StemKind::Basse,
        StemKind::Autres,
    ];

    /// Nom affiché.
    pub fn label(self) -> &'static str {
        match self {
            StemKind::Voix => "Voix",
            StemKind::Batterie => "Batterie",
            StemKind::Basse => "Basse",
            StemKind::Autres => "Autres",
        }
    }

    /// Suffixe des fichiers écrits par le modèle.
    fn model_suffix(self) -> &'static str {
        match self {
            StemKind::Voix => "vocals",
            StemKind::Batterie => "drums",
            StemKind::Basse => "bass",
            StemKind::Autres => "other",
        }
    }
}

/// Avancement, pour une barre de progression.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Progress {
    /// Téléchargement du modèle (octets reçus, taille totale ou 0 si inconnue).
    Telechargement {
        recu: u64,
        total: u64,
    },
    /// Décodage du morceau et chargement du modèle (compilation Core ML au tout premier
    /// lancement, environ 35 s une seule fois).
    Preparation,
    /// Calcul du réseau, de 0 à 1.
    Analyse(f32),
    /// Écriture des 4 fichiers, de 0 à 1.
    Ecriture(f32),
    Termine,
}

/// Résultat d'une séparation.
#[derive(Clone, Debug)]
pub struct Separation {
    /// Dossier qui contient les 4 fichiers.
    pub dossier: PathBuf,
    /// Un fichier WAV stéréo 44,1 kHz par stem, dans l'ordre de [`StemKind::ALL`].
    pub stems: Vec<(StemKind, PathBuf)>,
    /// Durée du morceau.
    pub duree_morceau: Duration,
    /// Durée du calcul, téléchargement du modèle exclu.
    pub elapsed: Duration,
}

impl Separation {
    /// Chemin du fichier d'un stem.
    pub fn path(&self, kind: StemKind) -> Option<&Path> {
        self.stems
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, p)| p.as_path())
    }

    /// Charge les 4 stems comme samples prêts pour les pads (mono, à la fréquence du
    /// moteur, avec la couleur de la machine si `colour` est donné).
    pub fn load_samples(
        &self,
        sr_engine: u32,
        colour: Option<&ColourParams>,
    ) -> Result<Vec<(StemKind, Sample)>> {
        self.stems
            .iter()
            .map(|(kind, path)| {
                let mut s = Sample::load_file(path, sr_engine, colour)?;
                s.name = kind.label().to_string();
                Ok((*kind, s))
            })
            .collect()
    }
}

/// Réglages avancés (surtout pour les tests).
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Adresse d'un autre manifeste de modèle que celui de HT-Demucs.
    pub manifest_url: Option<String>,
}

const MODEL_NAME: &str = "htdemucs_ort_v1";

/// Une seule séparation à la fois : le réseau occupe 4 à 5 Go et son moteur est global.
static RUN: Mutex<()> = Mutex::new(());
/// Où envoyer l'avancement de la séparation en cours.
type Sink = Box<dyn Fn(Progress) + Send + 'static>;
static SINK: Mutex<Option<Sink>> = Mutex::new(None);
static HOOKS: Once = Once::new();

fn emit(p: Progress) {
    if let Ok(guard) = SINK.lock() {
        if let Some(cb) = guard.as_ref() {
            cb(p);
        }
    }
}

/// `stem-splitter-core` n'accepte qu'un seul rappel par processus : on le branche une fois
/// sur [`SINK`], qui change à chaque séparation.
fn install_hooks() {
    HOOKS.call_once(|| {
        stem_splitter_core::set_download_progress_callback(|recu, total| {
            emit(Progress::Telechargement { recu, total })
        });
        stem_splitter_core::set_split_progress_callback(|p| emit(map_progress(&p)));
    });
}

fn map_progress(p: &SplitProgress) -> Progress {
    match p {
        SplitProgress::Stage(_) => Progress::Preparation,
        SplitProgress::Chunks { percent, .. } => {
            Progress::Analyse((percent / 100.0).clamp(0.0, 1.0))
        }
        SplitProgress::Writing { percent, .. } => {
            Progress::Ecriture((percent / 100.0).clamp(0.0, 1.0))
        }
        SplitProgress::Finished => Progress::Termine,
    }
}

/// Remet le rappel à zéro à la fin d'une séparation, même en cas d'erreur.
struct SinkGuard;
impl Drop for SinkGuard {
    fn drop(&mut self) {
        if let Ok(mut g) = SINK.lock() {
            *g = None;
        }
    }
}

/// Dossier du cache des modèles.
pub fn model_cache_dir() -> Option<PathBuf> {
    stem_splitter_core::io::paths::models_cache_dir().ok()
}

/// Vrai si un modèle semble déjà téléchargé (pas de téléchargement au prochain usage).
pub fn model_is_cached() -> bool {
    let Some(dir) = model_cache_dir() else {
        return false;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    let names: Vec<String> = entries
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names
        .iter()
        .any(|n| n.starts_with("manifest-") && n.ends_with(".json"))
        && names
            .iter()
            .any(|n| n.ends_with(".onnx") || n.ends_with(".ort"))
}

/// Télécharge le modèle s'il n'est pas encore en cache (rien à faire sinon).
pub fn ensure_model(
    options: &Options,
    on_progress: impl Fn(Progress) + Send + 'static,
) -> Result<()> {
    let _run = RUN.lock().unwrap_or_else(|e| e.into_inner());
    install_hooks();
    *SINK.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(on_progress));
    let _reset = SinkGuard;
    stem_splitter_core::ensure_model(MODEL_NAME, options.manifest_url.as_deref())
        .map_err(|e| anyhow!("téléchargement du modèle de séparation : {e}"))?;
    Ok(())
}

/// Sépare `input` en 4 stems, écrits dans un nouveau dossier « <morceau> - stems » créé
/// dans `out_root`. Télécharge d'abord le modèle si besoin (hors chronométrage).
///
/// Bloquant (plusieurs secondes à plusieurs minutes) : à appeler hors du thread de
/// l'interface et du thread audio.
pub fn separate(
    input: &Path,
    out_root: &Path,
    options: &Options,
    on_progress: impl Fn(Progress) + Send + Sync + 'static,
) -> Result<Separation> {
    let on_progress = std::sync::Arc::new(on_progress);
    {
        let cb = on_progress.clone();
        ensure_model(options, move |p| cb(p))?;
    }

    let _run = RUN.lock().unwrap_or_else(|e| e.into_inner());
    install_hooks();
    {
        let cb = on_progress.clone();
        *SINK.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(move |p| cb(p)));
    }
    let _reset = SinkGuard;

    let started = Instant::now();
    emit(Progress::Preparation);

    let decoded =
        formats::decode_file(input).with_context(|| format!("lecture de {}", input.display()))?;
    let stereo = to_stereo(&decoded.samples, decoded.channels);
    let frames = stereo.len() / 2;
    if frames == 0 {
        bail!("{} ne contient pas de son", input.display());
    }
    let duree_morceau = Duration::from_secs_f64(frames as f64 / decoded.sample_rate as f64);

    let name = song_name(input);
    let dossier = unique_dir(out_root, &format!("{name} - stems"));
    fs::create_dir_all(&dossier).with_context(|| format!("création de {}", dossier.display()))?;

    // Le réseau lit du WAV : on lui donne le morceau décodé en WAV 32 bits flottants
    // (aucune perte), dans un dossier de travail effacé à la fin.
    let work = dossier.join(".preparation");
    fs::create_dir_all(&work)?;
    let result = (|| -> Result<Vec<(StemKind, PathBuf)>> {
        let source = work.join("source.wav");
        write_wav_f32_stereo(&source, &stereo, decoded.sample_rate)?;
        let opts = SplitOptions {
            output_dir: work.to_string_lossy().into_owned(),
            model_name: MODEL_NAME.into(),
            manifest_url_override: options.manifest_url.clone(),
        };
        let out = stem_splitter_core::split_file(&source.to_string_lossy(), opts)
            .map_err(|e| anyhow!("séparation : {e}"))?;
        let produced = [
            (StemKind::Voix, out.vocals_path),
            (StemKind::Batterie, out.drums_path),
            (StemKind::Basse, out.bass_path),
            (StemKind::Autres, out.other_path),
        ];
        let mut stems = Vec::with_capacity(4);
        for (kind, path) in produced {
            debug_assert!(path.ends_with(&format!("_{}.wav", kind.model_suffix())));
            let dest = dossier.join(format!("{name} - {}.wav", kind.label().to_lowercase()));
            fs::rename(&path, &dest)
                .with_context(|| format!("déplacement de {path} vers {}", dest.display()))?;
            stems.push((kind, dest));
        }
        Ok(stems)
    })();
    let _ = fs::remove_dir_all(&work);
    let stems = match result {
        Ok(s) => s,
        Err(e) => {
            // Ne laisse pas un dossier vide derrière une erreur.
            let _ = fs::remove_dir(&dossier);
            return Err(e);
        }
    };

    let elapsed = started.elapsed();
    emit(Progress::Termine);
    Ok(Separation {
        dossier,
        stems,
        duree_morceau,
        elapsed,
    })
}

/// Entrelacé à `channels` voies → stéréo entrelacée (mono dupliqué, voies en trop ignorées).
pub fn to_stereo(interleaved: &[f32], channels: usize) -> Vec<f32> {
    match channels {
        0 => Vec::new(),
        1 => interleaved.iter().flat_map(|&x| [x, x]).collect(),
        2 => interleaved.to_vec(),
        n => interleaved
            .chunks_exact(n)
            .flat_map(|f| [f[0], f[1]])
            .collect(),
    }
}

fn song_name(input: &Path) -> String {
    let raw = input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let clean: String = raw
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim().to_string();
    if clean.is_empty() {
        "morceau".into()
    } else {
        clean
    }
}

/// `root/base`, ou `root/base 2`, `root/base 3`… si le dossier existe déjà.
fn unique_dir(root: &Path, base: &str) -> PathBuf {
    let first = root.join(base);
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|i| root.join(format!("{base} {i}")))
        .find(|p| !p.exists())
        .expect("suite infinie")
}

fn write_wav_f32_stereo(path: &Path, interleaved: &[f32], sr: u32) -> Result<()> {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: sr,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(path, spec)
        .with_context(|| format!("création de {}", path.display()))?;
    for &x in interleaved {
        w.write_sample(x)?;
    }
    w.finalize()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_depuis_mono_stereo_et_multivoies() {
        assert_eq!(to_stereo(&[0.1, 0.2], 1), vec![0.1, 0.1, 0.2, 0.2]);
        assert_eq!(
            to_stereo(&[0.1, 0.2, 0.3, 0.4], 2),
            vec![0.1, 0.2, 0.3, 0.4]
        );
        assert_eq!(
            to_stereo(&[0.1, 0.2, 0.9, 0.3, 0.4, 0.9], 3),
            vec![0.1, 0.2, 0.3, 0.4]
        );
        assert!(to_stereo(&[0.5], 0).is_empty());
    }

    #[test]
    fn nom_du_morceau_sans_caracteres_interdits() {
        assert_eq!(song_name(Path::new("/x/Mon titre.mp3")), "Mon titre");
        assert_eq!(song_name(Path::new("/x/a:b.wav")), "a_b");
        assert_eq!(song_name(Path::new("/x/ .wav")), "morceau");
    }

    #[test]
    fn dossier_unique() {
        let root = std::env::temp_dir().join(format!("mpc-stems-uniq-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("a - stems")).unwrap();
        fs::create_dir_all(root.join("a - stems 2")).unwrap();
        assert_eq!(unique_dir(&root, "a - stems"), root.join("a - stems 3"));
        assert_eq!(unique_dir(&root, "b - stems"), root.join("b - stems"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn avancement_ramene_entre_0_et_1() {
        let p = map_progress(&SplitProgress::Chunks {
            done: 1,
            total: 4,
            percent: 25.0,
        });
        assert_eq!(p, Progress::Analyse(0.25));
        assert_eq!(map_progress(&SplitProgress::Finished), Progress::Termine);
        assert_eq!(
            map_progress(&SplitProgress::Stage("infer")),
            Progress::Preparation
        );
    }

    #[test]
    fn labels_et_ordre() {
        let labels: Vec<_> = StemKind::ALL.iter().map(|k| k.label()).collect();
        assert_eq!(labels, ["Voix", "Batterie", "Basse", "Autres"]);
    }
}
