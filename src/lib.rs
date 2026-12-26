//! mpc-sampler : moteur d'un sampler inspiré du son des MPC de la fin des années 80.
//!
//! - [`dsp`] : la « couleur » sonore (saturation, 40 kHz, 12 bits non linéaires, filtres).
//! - [`sample`] : chargement des fichiers WAV et application de la couleur.
//! - [`sequencer`] : horloge 96 PPQN, swing 50–75 %, patterns en grille de pas.
//! - [`engine`] : voix, mixage et transport, appelé par le thread audio.
//! - [`machine`] : MPC60, SP-1200, MPC3000 (couleur, polyphonie, horloge).
//! - `stems` (feature `stems`) : séparation voix / batterie / basse / autres (HT-Demucs).
//! - [`autotune`] : correction de justesse d'une voix vers une gamme.
//! - [`harmonie`] : ramener un son sur le tempo et la tonalité d'un autre.
//! - [`stretch`] : étirement temporel (changer le tempo d'un son sans changer sa hauteur).
//! - [`synth`] : petite batterie synthétique pour tester sans samples.

pub mod autotune;
pub mod dsp;
pub mod engine;
pub mod formats;
pub mod fx;
pub mod harmonie;
pub mod machine;
pub mod sample;
pub mod sequencer;
#[cfg(feature = "stems")]
pub mod stems;
pub mod stretch;
pub mod synth;
pub mod tempo;

#[cfg(feature = "playback")]
pub mod audio;

#[cfg(feature = "gui")]
pub mod gui;

#[cfg(feature = "gui")]
pub mod help;

#[cfg(feature = "gui")]
pub mod midi;

#[cfg(feature = "gui")]
pub mod recorder;

#[cfg(feature = "gui")]
pub mod skin;

#[cfg(feature = "gui")]
pub mod update;
