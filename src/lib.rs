//! mpc-sampler : moteur d'un sampler inspiré du son des MPC de la fin des années 80.
//!
//! - [`dsp`] : la « couleur » sonore (saturation, 40 kHz, 12 bits non linéaires, filtres).
//! - [`sample`] : chargement des fichiers WAV et application de la couleur.
//! - [`sequencer`] : horloge 96 PPQN, swing 50–75 %, patterns en grille de pas.
//! - [`engine`] : voix, mixage et transport, appelé par le thread audio.
//! - [`synth`] : petite batterie synthétique pour tester sans samples.

pub mod dsp;
pub mod engine;
pub mod formats;
pub mod fx;
pub mod sample;
pub mod sequencer;
pub mod synth;

#[cfg(feature = "playback")]
pub mod audio;

#[cfg(feature = "gui")]
pub mod gui;

#[cfg(feature = "gui")]
pub mod midi;

#[cfg(feature = "gui")]
pub mod recorder;

#[cfg(feature = "gui")]
pub mod skin;
