//! Écran « HARMONISER » (touche à côté d'AUTOTUNE, à droite des pads) : on choisit deux pads,
//! l'écran montre le tempo et la tonalité de chacun, et « Harmoniser » ramène le second sur le
//! premier (la référence, qui ne change pas) pour les jouer ensemble.

use std::sync::Arc;

use eframe::egui::{self, Color32, Vec2};

use super::{compute_peaks, zone_in_source, App};
use crate::autotune::NOTES;
use crate::engine::{self, Command};
use crate::harmonie::{self, Analyse, Plan, Tonalite};
use crate::sample::Sample;
use crate::sequencer::NUM_PADS;
use crate::stretch;
use crate::tempo;

const ORANGE: Color32 = Color32::from_rgb(230, 160, 60);

/// Un son source partagé : échantillons mono et fréquence.
type Source = Arc<(Vec<f32>, u32)>;

/// Tempo et tonalité d'un pad (son lu à vitesse normale), corrigés à la main au besoin.
/// Refaits seulement quand le son ou sa zone change.
struct Fiche {
    pad: usize,
    source: Source,
    zone: (usize, usize),
    analyse: Analyse,
}

/// État de l'écran.
pub(super) struct Harmonie {
    /// Pads choisis : [référence, son à harmoniser].
    pub(super) paire: [Option<usize>; 2],
    fiches: [Option<Fiche>; 2],
    pub(super) tempo: bool,
    pub(super) tonalite: bool,
    /// Décaler DÉBUT du second pour que les premiers coups tombent ensemble.
    pub(super) aligner: bool,
    /// Régler aussi le tempo du projet sur celui de la référence.
    pub(super) projet: bool,
}

impl Default for Harmonie {
    fn default() -> Self {
        Self {
            paire: [None; 2],
            fiches: [None, None],
            tempo: true,
            tonalite: true,
            aligner: true,
            projet: false,
        }
    }
}

impl App {
    /// Ouvre l'écran Harmoniser. Paire proposée : la dernière si elle a encore ses deux sons,
    /// sinon le pad sélectionné et le premier autre pad qui a un son (le plus petit numéro est la
    /// référence).
    pub(super) fn open_harmonie(&mut self) {
        self.harmonie_open = true;
        self.autotune_open = false;
        self.mixer_open = false;
        self.sample_open = false;
        self.harmonie_check_pair();
        if self.harmonie.paire.iter().any(|p| p.is_none()) {
            let mut pads: Vec<usize> = std::iter::once(self.selected)
                .chain((0..NUM_PADS).filter(|&p| p != self.selected))
                .filter(|&p| self.pads[p].full.is_some())
                .take(2)
                .collect();
            pads.sort_unstable();
            self.harmonie.paire = [pads.first().copied(), pads.get(1).copied()];
        }
    }

    /// Oublie les pads vidés depuis (annulation, ligne retirée…).
    fn harmonie_check_pair(&mut self) {
        for p in &mut self.harmonie.paire {
            if p.is_some_and(|p| self.pads[p].full.is_none()) {
                *p = None;
            }
        }
    }

    /// Choisit le pad du côté `i`. S'il est déjà de l'autre côté, les deux s'échangent.
    pub(super) fn harmonie_choose(&mut self, i: usize, pad: usize) {
        if self.harmonie.paire[1 - i] == Some(pad) {
            self.harmonie_swap();
        } else {
            self.harmonie.paire[i] = Some(pad);
        }
    }

    fn harmonie_swap(&mut self) {
        self.harmonie.paire.swap(0, 1);
        self.harmonie.fiches.swap(0, 1);
    }

    /// Zone DÉBUT–FIN du pad, en échantillons du son source.
    fn harmonie_zone(&self, pad: usize) -> Option<(Source, (usize, usize))> {
        let p = &self.pads[pad];
        let (source, full) = (p.source.clone()?, p.full.as_ref()?);
        let zone = zone_in_source(p.start, p.end, full.data.len(), source.0.len());
        Some((source, zone))
    }

    /// Vitesse de lecture du pad (accord et réglette PITCH) : elle change ce qu'on entend.
    fn harmonie_speed(&self, pad: usize) -> f64 {
        engine::speed_ratio(&self.pads[pad].params)
    }

    /// Ce qu'on entend du côté `i` : tempo et tonalité, accord et réglette du pad compris.
    pub(super) fn harmonie_analysis(&mut self, i: usize) -> Option<Analyse> {
        let pad = self.harmonie.paire[i]?;
        let (source, zone) = self.harmonie_zone(pad)?;
        let fresh = self.harmonie.fiches[i]
            .as_ref()
            .is_some_and(|f| f.pad == pad && f.zone == zone && Arc::ptr_eq(&f.source, &source));
        if !fresh {
            let analyse = harmonie::analyser(&source.0[zone.0..zone.1], source.1);
            self.harmonie.fiches[i] = Some(Fiche {
                pad,
                source,
                zone,
                analyse,
            });
        }
        let speed = self.harmonie_speed(pad);
        self.harmonie.fiches[i]
            .as_ref()
            .map(|f| f.analyse.a_la_vitesse(speed))
    }

    /// Corrige à la main ce qui a été trouvé du côté `i` (valeurs telles qu'on les entend).
    pub(super) fn harmonie_correct(&mut self, i: usize, heard: Analyse) {
        let Some(pad) = self.harmonie.paire[i] else {
            return;
        };
        let speed = self.harmonie_speed(pad);
        if let Some(f) = &mut self.harmonie.fiches[i] {
            f.analyse = heard.a_la_vitesse(1.0 / speed);
        }
    }

    /// Ce que « Harmoniser » va faire, avec les options cochées.
    pub(super) fn harmonie_plan(&mut self) -> Option<Plan> {
        let (r, s) = (self.harmonie_analysis(0)?, self.harmonie_analysis(1)?);
        Some(Plan::new(
            &r,
            &s,
            self.harmonie.tempo,
            self.harmonie.tonalite,
        ))
    }

    /// L'écran, à la place du séquenceur et des pads.
    pub(super) fn harmonie_screen_ui(&mut self, ui: &mut egui::Ui) {
        self.harmonie_check_pair();
        ui.horizontal(|ui| {
            if ui
                .add_sized([150.0, 30.0], egui::Button::new("◀ Séquenceur"))
                .on_hover_text("Revenir au séquenceur et aux pads (Échap)")
                .clicked()
            {
                self.harmonie_open = false;
            }
            ui.add_space(8.0);
            ui.heading("HARMONISER");
            ui.add_space(16.0);
            self.transport_keys(ui);
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.weak("Choisis deux sons : le second prend le tempo et la tonalité du premier.");
                ui.weak("La référence ne change pas. Cmd+Z revient au son d'avant.");
                ui.weak("Une batterie n'a pas de tonalité : seul son tempo est calé.");
            });
        });
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);
        let w = ((ui.available_width() - 150.0) / 2.0).clamp(280.0, 560.0);
        ui.horizontal_top(|ui| {
            self.harmonie_card(ui, 0, w);
            ui.vertical(|ui| {
                ui.set_width(110.0);
                ui.add_space(60.0);
                if ui
                    .add_sized([110.0, 30.0], egui::Button::new("Échanger"))
                    .on_hover_text("La référence devient le son à harmoniser, et inversement")
                    .clicked()
                {
                    self.harmonie_swap();
                }
            });
            self.harmonie_card(ui, 1, w);
        });
        ui.add_space(14.0);
        self.harmonie_actions(ui);
    }

    /// Carte d'un des deux sons : pad, tempo, tonalité, écoute.
    fn harmonie_card(&mut self, ui: &mut egui::Ui, i: usize, w: f32) {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(w - 14.0);
                ui.set_min_height(150.0);
                ui.label(
                    egui::RichText::new(if i == 0 {
                        "1. RÉFÉRENCE (ne change pas)"
                    } else {
                        "2. SON À HARMONISER"
                    })
                    .strong(),
                );
                ui.add_space(4.0);
                let pad = self.harmonie.paire[i];
                let mut wanted = None;
                egui::ComboBox::from_id_salt(("harmonie-pad", i))
                    .width(w - 40.0)
                    .selected_text(match pad {
                        Some(p) => format!("Pad {} · {}", p + 1, self.pads[p].name),
                        None => "Choisir un pad…".into(),
                    })
                    .show_ui(ui, |ui| {
                        for p in (0..NUM_PADS).filter(|&p| self.pads[p].full.is_some()) {
                            let text = format!("Pad {} · {}", p + 1, self.pads[p].name);
                            if ui.selectable_label(pad == Some(p), text).clicked() {
                                wanted = Some(p);
                            }
                        }
                    });
                if let Some(p) = wanted {
                    self.harmonie_choose(i, p);
                }
                ui.add_space(8.0);
                let Some(pad) = self.harmonie.paire[i] else {
                    ui.weak("Il faut deux pads avec un son. Charge un son depuis la bibliothèque.");
                    return;
                };
                let Some(before) = self.harmonie_analysis(i) else {
                    return;
                };
                let mut a = before;
                tempo_row(ui, &mut a);
                ui.add_space(4.0);
                key_row(ui, i, &mut a);
                if a != before {
                    self.harmonie_correct(i, a);
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_sized([110.0, 28.0], egui::Button::new("▶ Écouter"))
                        .on_hover_text("Écouter ce son seul")
                        .clicked()
                    {
                        self.harmonie_stop();
                        self.listen_pad(pad);
                    }
                });
            });
        });
    }

    fn harmonie_stop(&mut self) {
        for pad in self.harmonie.paire.into_iter().flatten() {
            self.ctrl.send(Command::StopPad(pad));
        }
    }

    fn harmonie_actions(&mut self, ui: &mut egui::Ui) {
        let (Some(r), Some(_)) = (self.harmonie_analysis(0), self.harmonie_analysis(1)) else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            let h = &mut self.harmonie;
            ui.checkbox(&mut h.tempo, "Caler le tempo")
                .on_hover_text("Étire le second son au tempo du premier, sans changer sa hauteur");
            ui.checkbox(&mut h.tonalite, "Accorder la tonalité")
                .on_hover_text(
                "Monte ou descend le second son, au plus court, jusqu'à la tonalité du premier \
                     (ou sa relative : La mineur va avec Do majeur). Sa durée ne change pas.",
            );
            ui.checkbox(&mut h.aligner, "Aligner les départs")
                .on_hover_text(
                    "Déplace DÉBUT du second son pour que les deux premiers coups tombent \
                     ensemble. Une boucle déjà coupée juste n'est pas touchée.",
                );
            ui.add_enabled(
                r.tempo.is_some(),
                egui::Checkbox::new(&mut h.projet, "Régler aussi le tempo du projet"),
            )
            .on_hover_text(
                "Met le séquenceur au tempo de la référence, pour poser les deux sons dans la \
                 grille",
            );
        });
        let Some(plan) = self.harmonie_plan() else {
            return;
        };
        ui.add_space(6.0);
        for (text, ok) in self.harmonie_summary(&plan) {
            let text = egui::RichText::new(text);
            ui.label(if ok {
                text.strong()
            } else {
                text.color(ORANGE)
            });
        }
        ui.add_space(8.0);
        let accent = self.skin.palette().accent;
        let ready = self.harmonie_ready(&plan);
        let methode = self.stretch_method.label();
        ui.horizontal(|ui| {
            let button = egui::Button::new(
                egui::RichText::new("♪ Harmoniser le son 2").color(Color32::WHITE),
            )
            .fill(accent)
            .min_size(Vec2::new(230.0, 34.0));
            if ui
                .add_enabled(ready, button)
                .on_hover_text(format!(
                    "Transforme tout le son du second pad (méthode d'étirement « {methode} », \
                     réglable dans la page Sample). Cmd+Z revient au son d'avant."
                ))
                .on_disabled_hover_text("Rien à changer, ou écart trop grand")
                .clicked()
            {
                self.harmoniser();
            }
            if ui
                .add_sized([170.0, 34.0], egui::Button::new("▶ Écouter les deux"))
                .on_hover_text("Lance les deux sons en même temps, chacun depuis son DÉBUT")
                .clicked()
            {
                self.harmonie_stop();
                for pad in self.harmonie.paire.into_iter().flatten() {
                    self.listen_pad(pad);
                }
            }
            if ui
                .add_sized([90.0, 34.0], egui::Button::new("■ Stop"))
                .clicked()
            {
                self.harmonie_stop();
            }
        });
        ui.add_space(6.0);
        ui.weak(
            "Le tempo et la tonalité trouvés sont des estimations : écoute, et corrige-les \
             ci-dessus s'ils sont faux.",
        );
    }

    /// Ce qui va se passer, en clair : (texte, tout va bien).
    fn harmonie_summary(&mut self, plan: &Plan) -> Vec<(String, bool)> {
        let (Some(r), Some(s)) = (self.harmonie_analysis(0), self.harmonie_analysis(1)) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if self.harmonie.tempo {
            out.push(match plan.tempo {
                None => {
                    let who = if r.tempo.is_none() {
                        "de la référence"
                    } else {
                        "du son 2"
                    };
                    (
                        format!("Tempo {who} introuvable : règle-le ci-dessus, sinon il ne sera pas calé."),
                        false,
                    )
                }
                Some((_, to)) if plan.ratio == 1.0 => {
                    (format!("Tempo : déjà ensemble à {to:.1} BPM."), true)
                }
                Some((from, to)) => (
                    format!(
                        "Tempo : {from:.1} → {to:.1} BPM (durée ×{:.3}).",
                        plan.ratio
                    ),
                    true,
                ),
            });
        }
        if self.harmonie.tonalite {
            out.push(match (r.tonalite, s.tonalite) {
                (Some(_), Some(k)) if plan.demi_tons == 0.0 => {
                    (format!("Tonalité : déjà en accord ({}).", k.label()), true)
                }
                (Some(r), Some(k)) => (
                    format!(
                        "Tonalité : {} → {} ({}){}.",
                        k.label(),
                        k.transposee(plan.demi_tons).label(),
                        shift_label(plan.demi_tons),
                        if r.mineur == k.mineur {
                            String::new()
                        } else {
                            format!(", mêmes notes que {}", r.label())
                        }
                    ),
                    true,
                ),
                _ => (
                    "Tonalité : l'un des deux sons n'en a pas (batterie, bruit), la hauteur ne \
                     change pas."
                        .into(),
                    true,
                ),
            });
        }
        if !plan.possible() {
            out.push((
                "Écart trop grand : il faudrait étirer le son plus que ×2. Corrige un tempo ou \
                 décoche une option."
                    .into(),
                false,
            ));
        }
        out
    }

    /// Premier temps du pad : le repère « 1 » posé à la main, sinon le premier coup de la zone.
    fn harmonie_first_beat(&self, pad: usize) -> Option<usize> {
        let p = &self.pads[pad];
        let full = p.full.as_ref()?;
        let end = p.end.min(full.data.len());
        p.beat_anchor
            .filter(|a| (p.start..end).contains(a))
            .or_else(|| {
                let zone = full.data.get(p.start..end)?;
                tempo::first_hit(zone, self.sample_rate).map(|h| p.start + h)
            })
    }

    /// Où mettre DÉBUT du second son pour que les deux premiers coups tombent ensemble. `None` si
    /// ce n'est pas demandé, si c'est une boucle déjà coupée, ou s'il n'y a pas assez de son avant
    /// son premier coup.
    fn harmonie_aligned_start(&self, heard: &Analyse) -> Option<usize> {
        let [Some(reference), Some(pad)] = self.harmonie.paire else {
            return None;
        };
        if !self.harmonie.aligner || heard.boucle || self.pads[pad].looping {
            return None;
        }
        let wait = self.harmonie_first_beat(reference)? - self.pads[reference].start;
        // La même attente, en échantillons du second son (lu à sa propre vitesse).
        let wait = wait as f64 / self.harmonie_speed(reference) * self.harmonie_speed(pad);
        self.harmonie_first_beat(pad)?
            .checked_sub(wait.round() as usize)
    }

    /// « Harmoniser » a-t-il quelque chose à faire, et est-ce possible ?
    pub(super) fn harmonie_ready(&mut self, plan: &Plan) -> bool {
        let (Some(r), Some(heard)) = (self.harmonie_analysis(0), self.harmonie_analysis(1)) else {
            return false;
        };
        if !plan.rien_a_faire() {
            return plan.possible();
        }
        let project = self.harmonie.projet
            && r.tempo
                .is_some_and(|t| (t.clamp(30.0, 300.0) - self.bpm).abs() >= 0.005);
        // Moins de 2 ms d'écart : déjà ensemble.
        let tolerance = self.sample_rate as usize / 500;
        project
            || self
                .harmonie_aligned_start(&heard)
                .zip(self.harmonie.paire[1])
                .is_some_and(|(s, pad)| s.abs_diff(self.pads[pad].start) > tolerance)
    }

    /// Étire et transpose tout le son de `pad`, dans sa propre copie ; ses marqueurs suivent.
    fn harmonie_transform(&mut self, pad: usize, plan: &Plan, heard: &Analyse) {
        let Some(source) = self.pads[pad].source.clone() else {
            return;
        };
        let sr = source.1;
        let new_src = Arc::new((plan.appliquer(&source.0, sr, self.stretch_method), sr));
        let full = Arc::new(Sample::prepare(
            &self.pads[pad].name,
            &new_src.0,
            sr,
            self.sample_rate,
            self.colour_params().as_ref(),
        ));
        let len = full.data.len();
        let map = |pos: usize| stretch::map_position(pos, plan.ratio).min(len);
        let p = &mut self.pads[pad];
        p.peaks = compute_peaks(&full.data);
        p.end = map(p.end);
        p.start = map(p.start).min(p.end.saturating_sub(1));
        p.beat_anchor = p.beat_anchor.map(map);
        p.source = Some(new_src);
        p.full = Some(full);
        // Le son n'est plus celui du fichier : le projet en gardera une copie WAV.
        p.path = None;
        self.apply_region(pad);
        // On connaît le résultat : pas de nouvelle estimation, qui pourrait hésiter.
        let speed = self.harmonie_speed(pad);
        if let Some((source, zone)) = self.harmonie_zone(pad) {
            self.harmonie.fiches[1] = Some(Fiche {
                pad,
                source,
                zone,
                analyse: Analyse {
                    tempo: heard.tempo.map(|t| (t as f64 / plan.ratio) as f32),
                    boucle: heard.boucle,
                    tonalite: heard.tonalite.map(|k| k.transposee(plan.demi_tons)),
                }
                .a_la_vitesse(1.0 / speed),
            });
        }
    }

    /// « Harmoniser » : le son du second pad prend le tempo et la tonalité du premier. Tout le
    /// son est transformé, dans la copie de ce pad ; ses marqueurs suivent. Cmd+Z revient.
    pub(super) fn harmoniser(&mut self) {
        let [Some(reference), Some(pad)] = self.harmonie.paire else {
            return;
        };
        let (Some(plan), Some(r), Some(heard)) = (
            self.harmonie_plan(),
            self.harmonie_analysis(0),
            self.harmonie_analysis(1),
        ) else {
            return;
        };
        if !self.harmonie_ready(&plan) {
            return;
        }
        // Cherché avant l'étirement, qui adoucit un peu les attaques.
        let mut start = self.harmonie_aligned_start(&heard);
        if !plan.rien_a_faire() {
            // Dans le son étiré, l'attente avant le premier coup reste celle de la référence.
            let beat = self.harmonie_first_beat(pad);
            let lead = beat.zip(start).map(|(b, s)| b - s);
            self.harmonie_transform(pad, &plan, &heard);
            let beat = beat.map(|b| stretch::map_position(b, plan.ratio));
            start = beat.zip(lead).and_then(|(b, l)| b.checked_sub(l));
        }
        let end = self.pads[pad].end;
        let aligned = match start.filter(|s| *s < end) {
            Some(start) => {
                self.pads[pad].start = start;
                self.apply_region(pad);
                // Même son, zone à peine décalée : ce qu'on sait de lui reste vrai.
                let zone = self.harmonie_zone(pad).map(|z| z.1);
                if let (Some(f), Some(zone)) = (&mut self.harmonie.fiches[1], zone) {
                    f.zone = zone;
                }
                true
            }
            None => false,
        };
        let mut what = Vec::new();
        if let Some((from, to)) = plan.tempo.filter(|_| plan.ratio != 1.0) {
            what.push(format!("{from:.1} → {to:.1} BPM"));
        }
        if plan.demi_tons != 0.0 {
            what.push(shift_label(plan.demi_tons));
        }
        if aligned {
            what.push("départs alignés".into());
        }
        if let (true, Some(bpm)) = (self.harmonie.projet, r.tempo) {
            self.bpm = bpm.clamp(30.0, 300.0);
            self.ctrl.send(Command::SetTempo(self.bpm));
            what.push(format!("projet à {:.1} BPM", self.bpm));
        }
        self.status = format!(
            "Pad {} harmonisé avec le pad {} : {}. Cmd+Z pour revenir.",
            pad + 1,
            reference + 1,
            what.join(", ")
        );
    }
}

/// « +2.35 demi-tons ».
fn shift_label(d: f32) -> String {
    format!("{d:+.2} demi-ton{}", if d.abs() >= 2.0 { "s" } else { "" })
}

fn tempo_row(ui: &mut egui::Ui, a: &mut Analyse) {
    ui.horizontal(|ui| {
        ui.add_sized([70.0, 22.0], egui::Label::new("Tempo"));
        let Some(mut bpm) = a.tempo else {
            ui.label(egui::RichText::new("introuvable").color(ORANGE));
            if ui
                .button("Le régler à la main")
                .on_hover_text("Aucun rythme net : si tu connais le tempo de ce son, tape-le")
                .clicked()
            {
                a.tempo = Some(90.0);
            }
            return;
        };
        if ui
            .add(
                egui::DragValue::new(&mut bpm)
                    .range(30.0..=300.0)
                    .speed(0.1)
                    .fixed_decimals(1)
                    .suffix(" BPM"),
            )
            .on_hover_text(
                "Tempo trouvé dans la zone DÉBUT–FIN. Glisse ou double-clique pour le corriger.",
            )
            .changed()
        {
            a.tempo = Some(bpm);
        }
        for (text, f) in [("×2", 2.0), ("÷2", 0.5)] {
            let ok = (30.0..=300.0).contains(&(bpm * f));
            if ui.add_enabled(ok, egui::Button::new(text)).clicked() {
                a.tempo = Some(bpm * f);
            }
        }
    });
}

fn key_row(ui: &mut egui::Ui, i: usize, a: &mut Analyse) {
    ui.horizontal(|ui| {
        ui.add_sized([70.0, 22.0], egui::Label::new("Tonalité"));
        let mut tonic = a.tonalite.map(|k| k.tonique);
        egui::ComboBox::from_id_salt(("harmonie-tonique", i))
            .width(80.0)
            .selected_text(tonic.map_or("aucune", |t| NOTES[t as usize % 12]))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut tonic, None, "aucune");
                for (n, name) in NOTES.iter().enumerate() {
                    ui.selectable_value(&mut tonic, Some(n as u8), *name);
                }
            })
            .response
            .on_hover_text(
                "Tonalité trouvée dans la zone DÉBUT–FIN. Change-la si elle est fausse.",
            );
        let old = a.tonalite;
        a.tonalite = tonic.map(|tonique| Tonalite {
            tonique,
            mineur: old.is_some_and(|k| k.mineur),
            cents: old.map_or(0.0, |k| k.cents),
        });
        match &mut a.tonalite {
            Some(k) => {
                ui.selectable_value(&mut k.mineur, false, "majeur");
                ui.selectable_value(&mut k.mineur, true, "mineur");
                if k.cents.abs() >= 5.0 {
                    ui.weak(format!("{:+.0} cents", k.cents)).on_hover_text(
                        "Écart avec le diapason (La = 440 Hz), fréquent sur un vinyle. Il est \
                         corrigé lui aussi (100 cents = un demi-ton).",
                    );
                }
            }
            None => {
                ui.weak("batterie ou bruit");
            }
        }
    });
}
