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
/// `notify` reçoit (pad, vélocité) pour chaque note jouée, et (pad, 0) quand elle est relâchée ;
/// `wake` réveille l'interface. Si `repeat` est vrai, une note tenue lance le Note Repeat.
pub fn connect_all(
    controllers: Vec<Controller>,
    notify: Sender<(usize, u8)>,
    repeat: std::sync::Arc<std::sync::atomic::AtomicBool>,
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
        let repeat = repeat.clone();
        let conn = input.connect(
            port,
            "mpc-sampler-in",
            move |_t, msg, _| {
                if let [status, note, vel] = *msg {
                    let on = status & 0xF0 == 0x90 && vel > 0;
                    let off = status & 0xF0 == 0x80 || (status & 0xF0 == 0x90 && vel == 0);
                    if let Some(pad) = note_to_pad(note).filter(|_| on || off) {
                        let velocity = if on { vel } else { 0 };
                        if repeat.load(std::sync::atomic::Ordering::Relaxed) {
                            ctrl.send(Command::NoteRepeat { pad, velocity });
                        } else if on {
                            ctrl.send(Command::Trigger { pad, velocity });
                        }
                        let _ = notify.send((pad, velocity));
                        wake();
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

/// Sortie MIDI : chaque coup joué (séquence, pads, Note Repeat) est envoyé en note sur le canal 10,
/// notes 36 à 51, avec une fin de note 30 ms plus tard.
pub struct MidiOut {
    conn: std::sync::Arc<std::sync::Mutex<Option<midir::MidiOutputConnection>>>,
    pub port_name: Option<String>,
}

/// Noms des sorties MIDI disponibles.
pub fn output_names() -> Vec<String> {
    let Ok(out) = midir::MidiOutput::new("mpc-sampler") else {
        return Vec::new();
    };
    out.ports()
        .iter()
        .filter_map(|p| out.port_name(p).ok())
        .collect()
}

impl MidiOut {
    /// Démarre le fil d'envoi, qui lit les coups produits par le moteur.
    pub fn start(mut hits: rtrb::Consumer<(usize, u8)>) -> Self {
        let conn: std::sync::Arc<std::sync::Mutex<Option<midir::MidiOutputConnection>>> =
            Default::default();
        let shared = conn.clone();
        std::thread::Builder::new()
            .name("midi-out".into())
            .spawn(move || {
                let mut pending_off: Vec<(std::time::Instant, u8)> = Vec::new();
                loop {
                    let now = std::time::Instant::now();
                    let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
                    while let Ok((pad, vel)) = hits.pop() {
                        let note = FIRST_NOTE + pad as u8;
                        if let Some(c) = guard.as_mut() {
                            let _ = c.send(&[0x99, note, vel.clamp(1, 127)]);
                            pending_off.push((now + std::time::Duration::from_millis(30), note));
                        }
                    }
                    pending_off.retain(|&(at, note)| {
                        if at <= now {
                            if let Some(c) = guard.as_mut() {
                                let _ = c.send(&[0x89, note, 0]);
                            }
                            false
                        } else {
                            true
                        }
                    });
                    drop(guard);
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            })
            .expect("fil MIDI");
        Self {
            conn,
            port_name: None,
        }
    }

    /// Choisit la sortie (`None` = aucune).
    pub fn select(&mut self, name: Option<&str>) -> anyhow::Result<()> {
        let mut guard = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        *guard = None;
        self.port_name = None;
        let Some(name) = name else { return Ok(()) };
        let out = midir::MidiOutput::new("mpc-sampler")?;
        let port = out
            .ports()
            .into_iter()
            .find(|p| out.port_name(p).ok().as_deref() == Some(name))
            .ok_or_else(|| anyhow::anyhow!("sortie MIDI introuvable : {name}"))?;
        let c = out
            .connect(&port, "mpc-sampler-out")
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        *guard = Some(c);
        self.port_name = Some(name.to_string());
        Ok(())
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
