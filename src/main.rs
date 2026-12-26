//! Ligne de commande de l'étape 2 (l'interface graphique arrive à l'étape 3).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};

use mpc_sampler::dsp::ColourParams;
use mpc_sampler::engine::Engine;
use mpc_sampler::formats;
use mpc_sampler::machine::Machine;
use mpc_sampler::sample::{self, Sample};
use mpc_sampler::sequencer::{Pattern, NUM_PADS};
use mpc_sampler::synth;
use mpc_sampler::{autotune, harmonie, stretch, tempo};

#[derive(Parser)]
#[command(
    name = "mpc-sampler",
    version,
    about = "Sampler au son 12 bits / 40 kHz façon MPC fin des années 80"
)]
struct Cli {
    /// Sans sous-commande, ouvre la fenêtre de l'application.
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Ouvre la fenêtre (par défaut).
    #[cfg(feature = "gui")]
    Gui {
        /// Dossier de samples à charger au démarrage.
        #[arg(long)]
        kit: Option<PathBuf>,
    },
    /// Applique la couleur MPC à un fichier audio (lecture : wav, aiff, mp3, flac, ogg, m4a ; écriture : wav, aiff, flac, mp3).
    Process {
        input: PathBuf,
        output: PathBuf,
        #[command(flatten)]
        colour: ColourArgs,
    },
    /// Rend une boucle dans un fichier .wav, .aiff, .flac ou .mp3 (sans carte son).
    Render {
        output: PathBuf,
        #[command(flatten)]
        song: SongArgs,
        /// Nombre de tours de boucle.
        #[arg(long, default_value_t = 4)]
        loops: u32,
    },
    /// Affiche le tempo (BPM) détecté dans un ou plusieurs fichiers audio.
    Bpm {
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// Change le tempo d'un son sans changer sa hauteur (étirement temporel) et l'écrit en WAV.
    Etirer {
        input: PathBuf,
        output: PathBuf,
        /// Tempo voulu (BPM).
        #[arg(long)]
        vers: f32,
        /// Tempo du son ; détecté automatiquement s'il est absent.
        #[arg(long)]
        depuis: Option<f32>,
        /// « fluide » pour le vocodeur de phase (nappes, voix tenues) ; par défaut, les
        /// attaques et le grain d'origine sont gardés.
        #[arg(long)]
        fluide: bool,
    },
    /// Corrige la justesse d'une voix (autotune) et l'écrit en WAV.
    Autotune {
        input: PathBuf,
        output: PathBuf,
        /// Tonique : do, do#, ré (ou re), …, si. Absente : devinée d'après la voix.
        #[arg(long)]
        tonalite: Option<String>,
        /// chromatique, majeur, mineur, mineur-harmonique, penta-majeure, penta-mineure.
        #[arg(long)]
        gamme: Option<String>,
        /// Temps de réponse (ms) : 0 = effet robot.
        #[arg(long, default_value_t = 20.0)]
        vitesse: f32,
        /// Part de la correction, de 0 à 100 %.
        #[arg(long, default_value_t = 100.0)]
        force: f32,
    },
    /// Ramène un son sur le tempo et la tonalité d'un autre (la référence) et l'écrit en WAV.
    Harmoniser {
        /// Son de référence : il n'est pas modifié.
        reference: PathBuf,
        /// Son à harmoniser.
        input: PathBuf,
        output: PathBuf,
        /// Ne pas changer le tempo.
        #[arg(long)]
        sans_tempo: bool,
        /// Ne pas changer la hauteur.
        #[arg(long)]
        sans_tonalite: bool,
        /// Vocodeur de phase (nappes, voix tenues) au lieu de la méthode « son d'origine ».
        #[arg(long)]
        fluide: bool,
    },
    /// Sépare un morceau en 4 stems (voix, batterie, basse, autres) avec HT-Demucs.
    /// Le modèle (~200 Mo) est téléchargé au premier usage.
    #[cfg(feature = "stems")]
    Stems {
        input: PathBuf,
        /// Dossier où créer « <morceau> - stems » (par défaut : à côté du morceau).
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Joue la boucle en temps réel sur la carte son. Entrée pour arrêter.
    #[cfg(feature = "playback")]
    Play {
        #[command(flatten)]
        song: SongArgs,
    },
}

#[derive(Args, Clone)]
struct ColourArgs {
    /// Désactive la couleur MPC (son d'origine).
    #[arg(long)]
    clean: bool,
    /// Machine émulée : mpc60, sp1200, mpc3000 ou neutre (son d'origine). Remplace les réglages ci-dessous.
    #[arg(long, value_parser = parse_machine)]
    machine: Option<Machine>,
    /// Saturation d'entrée, 0 à 1.
    #[arg(long, default_value_t = 0.15)]
    drive: f64,
    /// Courbe non linéaire du convertisseur (0 = linéaire).
    #[arg(long, default_value_t = 24.0)]
    mu: f64,
    /// Résolution simulée en bits.
    #[arg(long, default_value_t = 12)]
    bits: u32,
    /// Fréquence d'échantillonnage simulée en Hz.
    #[arg(long, default_value_t = 40_000)]
    rate: u32,
    /// Coupure des filtres en Hz.
    #[arg(long, default_value_t = 18_000.0)]
    cutoff: f64,
}

impl ColourArgs {
    fn params(&self) -> Option<ColourParams> {
        if self.clean {
            return None;
        }
        match self.machine {
            Some(m) => m.colour(),
            None => Some(ColourParams {
                sample_rate: self.rate,
                bits: self.bits.clamp(4, 16),
                mu: self.mu,
                drive: self.drive.clamp(0.0, 1.0),
                cutoff_hz: self.cutoff,
                ..ColourParams::default()
            }),
        }
    }
}

fn parse_machine(s: &str) -> Result<Machine, String> {
    match s.to_ascii_lowercase().replace(['-', ' '], "").as_str() {
        "mpc60" => Ok(Machine::Mpc60),
        "sp1200" => Ok(Machine::Sp1200),
        "mpc3000" => Ok(Machine::Mpc3000),
        "neutre" | "aucune" => Ok(Machine::Neutre),
        _ => Err("machines possibles : mpc60, sp1200, mpc3000, neutre".into()),
    }
}

#[derive(Args, Clone)]
struct SongArgs {
    /// Dossier de samples (wav, aiff, mp3, flac, ogg, m4a) : triés par nom, ils vont sur les pads 1 à 16.
    /// Sans dossier, une batterie synthétique est utilisée (1 kick, 2 snare, 3 hat).
    #[arg(long)]
    kit: Option<PathBuf>,
    /// Fichier de grille texte (voir README). Sans fichier, une boucle de démo.
    #[arg(long)]
    pattern: Option<PathBuf>,
    #[arg(long, default_value_t = 90.0)]
    bpm: f32,
    /// Swing en %, de 50 (droit) à 75.
    #[arg(long, default_value_t = 58.0)]
    swing: f32,
    #[command(flatten)]
    colour: ColourArgs,
}

fn main() -> Result<()> {
    let cmd = match Cli::parse().cmd {
        Some(c) => c,
        #[cfg(feature = "gui")]
        None => Cmd::Gui { kit: None },
        #[cfg(not(feature = "gui"))]
        None => bail!("précisez une commande (voir --help)"),
    };
    match cmd {
        #[cfg(feature = "gui")]
        Cmd::Gui { kit } => mpc_sampler::gui::run(kit)?,
        Cmd::Process {
            input,
            output,
            colour,
        } => {
            let (mono, sr) = sample::read_audio_mono(&input)?;
            let s = Sample::prepare("in", &mono, sr, sr, colour.params().as_ref());
            formats::write_file(&output, &s.data, 1, sr)?;
            println!("Écrit {}", output.display());
        }
        Cmd::Render {
            output,
            song,
            loops,
        } => {
            let sr = 44_100;
            let mut engine = build_engine(&song, sr)?;
            let audio = engine.render_loops(loops.max(1), 1.0);
            formats::write_file(&output, &audio, 2, sr)?;
            println!(
                "Écrit {} ({} tours, {} BPM, swing {} %)",
                output.display(),
                loops,
                song.bpm,
                song.swing
            );
        }
        Cmd::Bpm { files } => {
            for f in files {
                let (mono, sr) = sample::read_audio_mono(&f)?;
                match tempo::estimate_bpm(&mono, sr) {
                    Some(t) => println!(
                        "{} : {:.1} BPM (fiabilité {}, {:.0} %{})",
                        f.display(),
                        t.bpm,
                        t.reliability(),
                        t.confidence * 100.0,
                        t.loop_beats
                            .map(|n| format!(", boucle de {n} temps"))
                            .unwrap_or_default()
                    ),
                    None => println!("{} : pas de tempo net", f.display()),
                }
            }
        }
        Cmd::Etirer {
            input,
            output,
            vers,
            depuis,
            fluide,
        } => {
            let (mono, sr) = sample::read_audio_mono(&input)?;
            let from = match depuis {
                Some(b) => b,
                None => match tempo::estimate_bpm(&mono, sr) {
                    Some(t) => t.bpm,
                    None => bail!(
                        "pas de tempo net dans {} : précisez --depuis",
                        input.display()
                    ),
                },
            };
            let ratio = stretch::ratio_for(from, vers);
            if !stretch::ratio_ok(ratio) {
                bail!("de {from:.1} à {vers:.1} BPM : hors limites (moitié ou double au plus)");
            }
            let t0 = std::time::Instant::now();
            let methode = if fluide {
                stretch::Methode::Fluide
            } else {
                stretch::Methode::Origine
            };
            let out = stretch::stretch_with(&mono, sr, ratio, methode);
            sample::write_wav_mono(&output, &out, sr)?;
            println!(
                "Écrit {} : {from:.1} → {vers:.1} BPM (durée ×{ratio:.3}, méthode {}, {}, {:.2} s de calcul)",
                output.display(),
                methode.label(),
                stretch::quality(ratio, methode),
                t0.elapsed().as_secs_f32()
            );
        }
        Cmd::Autotune {
            input,
            output,
            tonalite,
            gamme,
            vitesse,
            force,
        } => {
            let (mono, sr) = sample::read_audio_mono(&input)?;
            let t0 = std::time::Instant::now();
            let an = autotune::analyser(&mono, sr);
            let gamme = match gamme.as_deref() {
                None => None,
                Some(g) => Some(
                    autotune::Gamme::ALL
                        .into_iter()
                        .find(|x| x.label().replace(' ', "-").replace("pentatonique", "penta") == g)
                        .ok_or_else(|| anyhow::anyhow!("gamme inconnue : {g}"))?,
                ),
            };
            let tonique = match tonalite.as_deref() {
                None => None,
                Some(t) => {
                    let t = t.to_lowercase().replace("re", "ré");
                    Some(
                        autotune::NOTES
                            .iter()
                            .position(|n| n.to_lowercase() == t)
                            .ok_or_else(|| anyhow::anyhow!("tonalité inconnue : {t}"))?
                            as u8,
                    )
                }
            };
            let (tonique, gamme) = match (tonique, gamme) {
                (Some(t), Some(g)) => (t, g),
                (t, g) => match autotune::detecter_tonalite(&an) {
                    Some((dt, dg)) => (t.unwrap_or(dt), g.unwrap_or(dg)),
                    None => (t.unwrap_or(0), g.unwrap_or(autotune::Gamme::Chromatique)),
                },
            };
            let reg = autotune::Reglages {
                tonique,
                gamme,
                vitesse_ms: vitesse,
                force: force / 100.0,
            };
            let avant = autotune::ecart_moyen_cents(&an, tonique, gamme);
            let out = autotune::corriger_avec(&mono, &an, &reg);
            let apres = autotune::ecart_moyen_cents(&autotune::analyser(&out, sr), tonique, gamme);
            sample::write_wav_mono(&output, &out, sr)?;
            println!(
                "Écrit {} : {}, vitesse {vitesse:.0} ms, force {force:.0} %, écart moyen {} → {} cents ({:.2} s de calcul)",
                output.display(),
                reg.tonalite_label(),
                avant.map_or("?".into(), |v| format!("{v:.0}")),
                apres.map_or("?".into(), |v| format!("{v:.0}")),
                t0.elapsed().as_secs_f32()
            );
        }
        Cmd::Harmoniser {
            reference,
            input,
            output,
            sans_tempo,
            sans_tonalite,
            fluide,
        } => {
            let analyse = |f: &Path| -> Result<_> {
                let (mono, sr) = sample::read_audio_mono(f)?;
                let a = harmonie::analyser(&mono, sr);
                println!(
                    "{} : {}, {}",
                    f.display(),
                    a.tempo
                        .map_or("pas de tempo net".into(), |t| format!("{t:.1} BPM")),
                    a.tonalite.map_or("pas de tonalité".into(), |k| format!(
                        "{} ({:+.0} cents)",
                        k.label(),
                        k.cents
                    ))
                );
                Ok((mono, sr, a))
            };
            let (_, _, r) = analyse(&reference)?;
            let (mono, sr, s) = analyse(&input)?;
            let plan = harmonie::Plan::new(&r, &s, !sans_tempo, !sans_tonalite);
            if !plan.possible() {
                bail!("écart trop grand : il faudrait étirer le son plus que ×2");
            }
            let methode = if fluide {
                stretch::Methode::Fluide
            } else {
                stretch::Methode::Origine
            };
            let out = plan.appliquer(&mono, sr, methode);
            sample::write_wav_mono(&output, &out, sr)?;
            println!(
                "Écrit {} : durée ×{:.3}, {:+.2} demi-ton(s)",
                output.display(),
                plan.ratio,
                plan.demi_tons
            );
        }
        #[cfg(feature = "stems")]
        Cmd::Stems { input, out } => {
            use mpc_sampler::stems::{self, Progress};
            use std::io::Write;
            let out = match out {
                Some(o) => o,
                None => input
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| PathBuf::from(".")),
            };
            if !stems::model_is_cached() {
                println!("Premier usage : téléchargement du modèle HT-Demucs (~200 Mo)…");
            }
            let sep = stems::separate(&input, &out, &Default::default(), |p| {
                let line = match p {
                    Progress::Telechargement { recu, total } if total > 0 => {
                        format!("Téléchargement {:>3} %", recu * 100 / total)
                    }
                    Progress::Telechargement { recu, .. } => {
                        format!("Téléchargement {} Mo", recu / 1_000_000)
                    }
                    Progress::Preparation => "Préparation…".into(),
                    Progress::Analyse(x) => format!("Séparation {:>3.0} %", x * 100.0),
                    Progress::Ecriture(x) => format!("Écriture {:>3.0} %", x * 100.0),
                    Progress::Termine => "Terminé".into(),
                };
                print!("\r{line:<30}");
                let _ = std::io::stdout().flush();
            })?;
            println!();
            for (kind, path) in &sep.stems {
                println!("{:<9} {}", kind.label(), path.display());
            }
            println!(
                "{:.1} s de musique séparés en {:.1} s (téléchargement exclu)",
                sep.duree_morceau.as_secs_f64(),
                sep.elapsed.as_secs_f64()
            );
        }
        #[cfg(feature = "playback")]
        Cmd::Play { song } => {
            let sr = mpc_sampler::audio::default_sample_rate()?;
            let mut engine = build_engine(&song, sr)?;
            engine.play();
            let _out = mpc_sampler::audio::start(engine)?;
            println!(
                "Lecture à {} BPM, swing {} %. Appuyez sur Entrée pour arrêter.",
                song.bpm, song.swing
            );
            let mut line = String::new();
            std::io::stdin().read_line(&mut line)?;
        }
    }
    Ok(())
}

fn build_engine(song: &SongArgs, sr: u32) -> Result<Engine> {
    let colour = song.colour.params();
    let mut engine = Engine::new(sr);
    let samples = match &song.kit {
        Some(dir) => load_kit(dir, sr, colour.as_ref())?,
        None => synth::demo_kit(44_100)
            .into_iter()
            .map(|(name, data)| Sample::prepare(name, &data, 44_100, sr, colour.as_ref()))
            .collect(),
    };
    for (pad, s) in samples.into_iter().enumerate() {
        println!("Pad {:>2} : {}", pad + 1, s.name);
        engine.set_sample(pad, Arc::new(s));
    }
    let pattern = match &song.pattern {
        Some(p) => Pattern::parse(
            &std::fs::read_to_string(p).with_context(|| format!("lecture de {}", p.display()))?,
        )?,
        None => Pattern::demo(),
    };
    engine.set_tempo(song.bpm);
    if let Some(m) = song.colour.machine {
        engine.set_machine(m);
    }
    engine.set_swing(song.swing);
    engine.set_pattern(pattern);
    Ok(engine)
}

fn load_kit(dir: &Path, sr: u32, colour: Option<&ColourParams>) -> Result<Vec<Sample>> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .with_context(|| format!("lecture du dossier {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| is_audio(p))
        .collect();
    files.sort();
    if files.is_empty() {
        bail!("aucun fichier audio dans {}", dir.display());
    }
    files
        .into_iter()
        .take(NUM_PADS)
        .map(|f| Sample::load_file(&f, sr, colour))
        .collect()
}

fn is_audio(p: &Path) -> bool {
    p.extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| formats::READ_EXTENSIONS.contains(&x.to_ascii_lowercase().as_str()))
}
