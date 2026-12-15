//! Entrée MIDI : chaque contrôleur branché joue les pads (notes 36 à 51 = pads 1 à 16).
//!
//! Les notes vont directement au moteur audio (latence minimale) et sont aussi signalées
//! à l'interface, pour l'enregistrement dans la grille.

use std::sync::mpsc::Sender;

use midir::{Ignore, MidiInput, MidiInputConnection};

use crate::engine::{Command, Controller};
use crate::sequencer::NUM_PADS;

/// Première note MIDI (Do 1 / C1 = 36), envoyée par défaut par le pad 1 de la plupart des contrôleurs.
pub const FIRST_NOTE: u8 = 36;

/// Convertit une note MIDI en numéro de pad (0..16).
pub fn note_to_pad(note: u8) -> Option<usize> {
    let pad = note.checked_sub(FIRST_NOTE)? as usize;
    (pad < NUM_PADS).then_some(pad)
}

/// Les connexions ouvertes ; elles se ferment quand on les lâche.
pub struct MidiInputs {
    _conns: Vec<MidiInputConnection<()>>,
    pub names: Vec<String>,
}

/// Nombre d'entrées MIDI disponibles (pour créer un [`Controller`] par entrée).
pub fn port_count() -> usize {
    MidiInput::new("mpc-sampler")
        .map(|m| m.ports().len())
        .unwrap_or(0)
}

/// Se connecte à toutes les entrées MIDI. `controllers` doit en contenir une par port.
/// `notify` reçoit (pad, vélocité) pour chaque note jouée ; `wake` réveille l'interface.
pub fn connect_all(
    controllers: Vec<Controller>,
    notify: Sender<(usize, u8)>,
    wake: impl Fn() + Send + Clone + 'static,
) -> MidiInputs {
    let mut conns = Vec::new();
    let mut names = Vec::new();
    let Ok(probe) = MidiInput::new("mpc-sampler") else {
        return MidiInputs {
            _conns: conns,
            names,
        };
    };
    let ports = probe.ports();
    for (port, mut ctrl) in ports.iter().zip(controllers) {
        let Ok(mut input) = MidiInput::new("mpc-sampler") else {
            continue;
        };
        input.ignore(Ignore::All);
        let name = input.port_name(port).unwrap_or_else(|_| "MIDI".into());
        let notify = notify.clone();
        let wake = wake.clone();
        let conn = input.connect(
            port,
            "mpc-sampler-in",
            move |_t, msg, _| {
                if let [status, note, vel] = *msg {
                    if status & 0xF0 == 0x90 && vel > 0 {
                        if let Some(pad) = note_to_pad(note) {
                            ctrl.send(Command::Trigger { pad, velocity: vel });
                            let _ = notify.send((pad, vel));
                            wake();
                        }
                    }
                }
            },
            (),
        );
        if let Ok(c) = conn {
            conns.push(c);
            names.push(name);
        }
    }
    MidiInputs {
        _conns: conns,
        names,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_map_to_pads() {
        assert_eq!(note_to_pad(36), Some(0));
        assert_eq!(note_to_pad(51), Some(15));
        assert_eq!(note_to_pad(35), None);
        assert_eq!(note_to_pad(52), None);
    }
}
