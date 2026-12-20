//! Les machines dont on reproduit le son et l'horloge : Akai MPC60, E-mu SP-1200, Akai MPC3000.
//!
//! Chaque machine fournit :
//! - sa couleur sonore ([`ColourParams`]) : fréquence d'échantillonnage, résolution, courbe du
//!   convertisseur, repliement, filtres de sortie ;
//! - sa polyphonie ;
//! - son horloge ([`ClockModel`]) : résolution d'enregistrement et valeurs de swing possibles.
//!
//! Sources des chiffres : manuels d'origine (SP-1200 Owner's Manual, MPC3000 Operator's Manual),
//! Rossum Electro-Music, Sound On Sound (test MPC3000, 1994). Les fréquences de coupure des filtres
//! analogiques ne sont pas publiées : elles sont approchées et se règlent à l'oreille.

use serde::{Deserialize, Serialize};

use crate::dsp::{ColourParams, Conversion};
use crate::sequencer::{PPQN, SWING_MAX, SWING_MIN};

/// La machine émulée.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Machine {
    /// Akai MPC60 / MPC60 II (1988) : 12 bits non linéaires à 40 kHz, 16 voix, 96 PPQN.
    #[default]
    Mpc60,
    /// E-mu SP-1200 (1987) : 12 bits linéaires à 26,04 kHz, sans interpolation, 8 voix.
    Sp1200,
    /// Akai MPC3000 (1994) : 16 bits linéaires à 44,1 kHz, 32 voix, 96 PPQN.
    Mpc3000,
    /// Aucune machine : le son d'origine, sans coloration (32 voix, 96 PPQN, interpolation).
    Neutre,
}

impl Machine {
    pub const ALL: [Machine; 4] = [
        Machine::Mpc60,
        Machine::Sp1200,
        Machine::Mpc3000,
        Machine::Neutre,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Machine::Mpc60 => "Akai MPC60",
            Machine::Sp1200 => "E-mu SP-1200",
            Machine::Mpc3000 => "Akai MPC3000",
            Machine::Neutre => "Neutre",
        }
    }

    /// Résumé court de la couleur, pour l'interface.
    pub fn summary(self) -> &'static str {
        match self {
            Machine::Mpc60 => "12 bits non linéaires · 40 kHz · 16 voix · 96 PPQN",
            Machine::Sp1200 => "12 bits linéaires · 26,04 kHz · repliement · 8 voix · 24 PPQN",
            Machine::Mpc3000 => "16 bits linéaires · 44,1 kHz · 32 voix · 96 PPQN",
            Machine::Neutre => "son d'origine, sans coloration · 32 voix · 96 PPQN",
        }
    }

    /// Couleur sonore de la machine (`None` pour « Neutre » : son d'origine).
    pub fn colour(self) -> Option<ColourParams> {
        Some(match self {
            Machine::Neutre => return None,
            Machine::Mpc60 => ColourParams::default(),
            Machine::Sp1200 => ColourParams {
                // 26 040 Hz : « each second requires 26,000 samples » (manuel), 26,04 kHz (Rossum).
                sample_rate: 26_040,
                bits: 12,
                mu: 0.0, // convertisseur 12 bits linéaire
                drive: 0.2,
                // Filtre d'entrée doux, au-dessus du Nyquist (13 kHz) : laisse passer du repliement.
                cutoff_hz: 16_000.0,
                conversion: Conversion::Aliasing,
                // Filtres analogiques de sortie (SSM2044 sur les voies 1-2, filtres fixes 3-6) :
                // passe-bas 4 pôles, coupure non publiée, approchée.
                output_cutoff_hz: 11_000.0,
                output_poles: 4,
            },
            Machine::Mpc3000 => ColourParams {
                sample_rate: 44_100,
                bits: 16,
                mu: 0.0,
                // Étage de sortie analogique réputé « chaud » : légère saturation.
                drive: 0.08,
                cutoff_hz: 20_000.0,
                conversion: Conversion::Clean,
                output_cutoff_hz: 20_000.0,
                output_poles: 2,
            },
        })
    }

    /// Nombre de voix jouables en même temps.
    pub fn voices(self) -> usize {
        match self {
            Machine::Mpc60 => 16,
            Machine::Sp1200 => 8,
            Machine::Mpc3000 | Machine::Neutre => 32,
        }
    }

    /// Interpolation à la lecture d'un son accordé. Le SP-1200 n'interpole pas (« drop-sample »).
    pub fn interpolates(self) -> bool {
        !matches!(self, Machine::Sp1200)
    }

    pub fn clock(self) -> ClockModel {
        match self {
            Machine::Mpc60 | Machine::Mpc3000 | Machine::Neutre => ClockModel {
                ppqn: 96,
                swing_steps: None,
            },
            Machine::Sp1200 => ClockModel {
                // Pas le plus fin en enregistrement : « HiRes » = triolets de quadruple-croche (1/64t),
                // soit 24 positions par noire.
                ppqn: 24,
                swing_steps: Some(&SP1200_SWING),
            },
        }
    }
}

/// Réglages de swing du SP-1200 (manuel : 50 %, puis 54, 58, 63, 67 ou 71 %).
/// Sur une horloge à 96 PPQN, ils tombent exactement à 24, 26, 28, 30, 32 et 34 ticks.
pub const SP1200_SWING: [f32; 6] = [50.0, 54.0, 58.0, 63.0, 67.0, 71.0];

/// L'horloge d'une machine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClockModel {
    /// Résolution d'enregistrement, en pulsations par noire.
    pub ppqn: u32,
    /// Valeurs de swing possibles (`None` = continu de 50 à 75 %).
    pub swing_steps: Option<&'static [f32]>,
}

impl ClockModel {
    /// Nombre de ticks du séquenceur (96 PPQN) par pulsation de la machine.
    pub fn ticks_per_pulse(&self) -> u32 {
        (PPQN / self.ppqn.clamp(1, PPQN)).max(1)
    }

    /// Ramène une position en ticks sur la grille de la machine (pulsation la plus proche, en arrière
    /// en cas d'égalité, comme une horloge qui ne déclenche qu'à ses propres pulsations).
    pub fn snap_tick(&self, tick: u32) -> u32 {
        let q = self.ticks_per_pulse();
        (tick + (q - 1) / 2) / q * q
    }

    /// Swing le plus proche parmi ceux que la machine propose.
    pub fn snap_swing(&self, swing: f32) -> f32 {
        let s = swing.clamp(SWING_MIN, SWING_MAX);
        match self.swing_steps {
            None => s,
            Some(steps) => steps
                .iter()
                .copied()
                .min_by(|a, b| (a - s).abs().total_cmp(&(b - s).abs()))
                .unwrap_or(s),
        }
    }

    /// Plage du réglage de swing dans l'interface.
    pub fn swing_range(&self) -> (f32, f32) {
        match self.swing_steps {
            Some(steps) => (steps[0], steps[steps.len() - 1]),
            None => (SWING_MIN, SWING_MAX),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sequencer::swung_tick;

    #[test]
    fn sp1200_swing_values_land_on_whole_ticks() {
        // 2e double-croche de la 1re croche : tick 24 sans swing.
        let ticks: Vec<u32> = SP1200_SWING.iter().map(|&s| swung_tick(24, s)).collect();
        assert_eq!(ticks, vec![24, 26, 28, 30, 32, 34]);
    }

    #[test]
    fn swing_snaps_to_machine_values() {
        let sp = Machine::Sp1200.clock();
        assert_eq!(sp.snap_swing(60.0), 58.0);
        assert_eq!(sp.snap_swing(75.0), 71.0);
        assert_eq!(Machine::Mpc3000.clock().snap_swing(61.3), 61.3);
    }

    #[test]
    fn sp1200_records_at_24_ppqn() {
        let sp = Machine::Sp1200.clock();
        assert_eq!(sp.ticks_per_pulse(), 4);
        assert_eq!(sp.snap_tick(0), 0);
        assert_eq!(sp.snap_tick(1), 0);
        assert_eq!(sp.snap_tick(3), 4);
        assert_eq!(sp.snap_tick(25), 24);
        assert_eq!(Machine::Mpc60.clock().snap_tick(25), 25);
    }

    #[test]
    fn mpc60_keeps_its_original_colour() {
        assert_eq!(Machine::Mpc60.colour(), Some(ColourParams::default()));
        assert_eq!(Machine::default(), Machine::Mpc60);
    }

    #[test]
    fn neutre_has_no_colour() {
        assert_eq!(Machine::Neutre.colour(), None);
        assert!(Machine::ALL[..3].iter().all(|m| m.colour().is_some()));
        assert_eq!(Machine::Neutre.voices(), 32);
        assert!(Machine::Neutre.interpolates());
        assert_eq!(Machine::Neutre.clock().snap_tick(25), 25);
    }
}
