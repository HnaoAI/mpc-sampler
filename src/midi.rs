//! Entrée MIDI : chaque contrôleur branché joue les pads (notes 36 à 51 = pads 1 à 16), ou un
//! seul son à toutes les hauteurs quand 16 HAUTEURS est allumé ([`PitchKeys`]).
//!
//! Les notes vont directement au moteur audio (latence minimale) et sont aussi signalées
//! à l'interface, pour l'enregistrement dans la grille.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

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

/// Écart le plus grand, en demi-tons, d'une note jouée au clavier MIDI en mode 16 HAUTEURS.
pub const MAX_PITCH: i32 = 36;

/// Mode 16 HAUTEURS partagé avec les fils MIDI : le pad joué à toutes les hauteurs et la hauteur
/// (demi-tons) de la note [`FIRST_NOTE`]. 0 = éteint, sinon pad + 1 et hauteur décalée de 128.
#[derive(Default)]
pub struct PitchKeys(AtomicU32);

impl PitchKeys {
    pub fn set(&self, mode: Option<(usize, i8)>) {
        let v = mode.map_or(0, |(pad, base)| {
            (pad as u32 + 1) | ((base as i32 + 128) as u32) << 8
        });
        self.0.store(v, Ordering::Relaxed);
    }

    fn get(&self) -> Option<(usize, i32)> {
        let v = self.0.load(Ordering::Relaxed);
        (v != 0).then(|| ((v & 0xFF) as usize - 1, (v >> 8) as i32 - 128))
    }

    /// Pad et hauteur joués par une note MIDI (`None` : la note ne joue rien).
    pub fn target(&self, note: u8) -> Option<(usize, i8)> {
        match self.get() {
            Some((pad, base)) => {
                let pitch = base + note as i32 - FIRST_NOTE as i32;
                (pitch.abs() <= MAX_PITCH).then_some((pad, pitch as i8))
            }
            None => note_to_pad(note).map(|pad| (pad, 0)),
        }
    }
}

/// Une note jouée au contrôleur, signalée à l'interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MidiHit {
    pub note: u8,
    pub pad: usize,
    pub velocity: u8,
    pub pitch: i8,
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
/// `notify` reçoit chaque note jouée ; `wake` réveille l'interface. Si `repeat` est vrai, une note
/// tenue lance le Note Repeat. `keys` dit si les notes jouent les pads ou les hauteurs d'un son.
pub fn connect_all(
    controllers: Vec<Controller>,
    notify: Sender<MidiHit>,
    repeat: Arc<AtomicBool>,
    keys: Arc<PitchKeys>,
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
        let keys = keys.clone();
        let conn = input.connect(
            port,
            "mpc-sampler-in",
            move |_t, msg, _| {
                if let [status, note, vel] = *msg {
                    let on = status & 0xF0 == 0x90 && vel > 0;
                    let off = status & 0xF0 == 0x80 || (status & 0xF0 == 0x90 && vel == 0);
                    let repeating = repeat.load(Ordering::Relaxed);
                    if off && repeating {
                        // L'arrêt vise la touche, même si le mode a changé pendant qu'elle était tenue.
                        ctrl.send(Command::NoteRepeat {
                            slot: note as usize,
                            pad: 0,
                            velocity: 0,
                            pitch: 0,
                        });
                    }
                    if let Some((pad, pitch)) = keys.target(note).filter(|_| on) {
                        ctrl.send(if repeating {
                            Command::NoteRepeat {
                                slot: note as usize,
                                pad,
                                velocity: vel,
                                pitch,
                            }
                        } else {
                            Command::Trigger {
                                pad,
                                velocity: vel,
                                pitch,
                            }
                        });
                        let _ = notify.send(MidiHit {
                            note,
                            pad,
                            velocity: vel,
                            pitch,
                        });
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

    #[test]
    fn a_midi_keyboard_plays_one_pad_at_every_pitch() {
        let keys = PitchKeys::default();
        assert_eq!(keys.target(38), Some((2, 0)));
        assert_eq!(keys.target(60), None);
        // Pad 16, une octave plus bas : la note 48 est la hauteur d'origine.
        keys.set(Some((15, -12)));
        assert_eq!(keys.target(36), Some((15, -12)));
        assert_eq!(keys.target(48), Some((15, 0)));
        assert_eq!(keys.target(60), Some((15, 12)));
        assert_eq!(keys.target(12), Some((15, -36)));
        assert_eq!(keys.target(11), None);
        assert_eq!(keys.target(127), None);
        keys.set(None);
        assert_eq!(keys.target(36), Some((0, 0)));
    }
}
