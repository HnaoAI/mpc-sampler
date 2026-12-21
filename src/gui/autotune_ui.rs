//! Section « Autotune » de l'inspecteur : corrige la justesse de la voix du pad choisi
//! (zone DÉBUT–FIN) vers une gamme.

use std::sync::Arc;

use eframe::egui::{self, Color32};

use super::{compute_peaks, zone_in_source, App};
use crate::autotune::{self, Gamme};
use crate::sample::Sample;

/// Son source d'un pad (échantillons mono, fréquence).
type Source = Arc<(Vec<f32>, u32)>;

impl App {
    /// Résumé de la section, quand elle est repliée : « La mineur · 20 ms ».
    pub(super) fn autotune_summary(&self) -> String {
        let r = &self.autotune;
        format!("{} · {}", r.tonalite_label(), vitesse_label(r.vitesse_ms))
    }

    pub(super) fn autotune_ui(&mut self, ui: &mut egui::Ui) {
        let pad = self.selected;
        let mut r = self.autotune;
        egui::Grid::new("insp-autotune")
            .num_columns(2)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                ui.label("Tonalité");
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(r.gamme != Gamme::Chromatique, |ui| {
                        egui::ComboBox::from_id_salt("autotune-tonique")
                            .width(52.0)
                            .selected_text(autotune::NOTES[r.tonique as usize % 12])
                            .show_ui(ui, |ui| {
                                for (i, n) in autotune::NOTES.iter().enumerate() {
                                    ui.selectable_value(&mut r.tonique, i as u8, *n);
                                }
                            })
                            .response
                            .on_disabled_hover_text(
                                "En gamme chromatique, chaque note va sur le demi-ton le plus \
                                 proche : la tonique ne compte pas.",
                            );
                    });
                    egui::ComboBox::from_id_salt("autotune-gamme")
                        .width(150.0)
                        .selected_text(r.gamme.label())
                        .show_ui(ui, |ui| {
                            for g in Gamme::ALL {
                                ui.selectable_value(&mut r.gamme, g, g.label());
                            }
                        });
                });
                ui.end_row();

                ui.label("");
                if ui
                    .button("Trouver la tonalité")
                    .on_hover_text(
                        "Écoute la voix entre DÉBUT et FIN et devine sa tonalité (majeur ou \
                         mineur). Vérifie à l'oreille : un morceau peut hésiter entre deux.",
                    )
                    .clicked()
                {
                    self.detect_key(pad, &mut r);
                }
                ui.end_row();

                ui.label("Vitesse");
                ui.add(
                    egui::Slider::new(&mut r.vitesse_ms, 0.0..=200.0)
                        .step_by(1.0)
                        .custom_formatter(|v, _| vitesse_label(v as f32)),
                )
                .on_hover_text(
                    "Temps que met la note à rejoindre la bonne hauteur. 0 = tout de suite : \
                     effet robot, les notes sautent d'une marche à l'autre. 50 à 200 ms : \
                     correction discrète, le vibrato et les glissés restent.",
                );
                ui.end_row();

                ui.label("Force");
                let mut pct = r.force * 100.0;
                ui.add(
                    egui::Slider::new(&mut pct, 0.0..=100.0)
                        .step_by(1.0)
                        .fixed_decimals(0)
                        .suffix(" %"),
                )
                .on_hover_text(
                    "Part de la correction : 100 % = note parfaitement juste, 50 % = la note \
                     fait la moitié du chemin.",
                );
                r.force = pct / 100.0;
                ui.end_row();
            });
        self.autotune = r;

        let has_sound = self.pads[pad].full.is_some();
        let pal = self.skin.palette();
        ui.add_space(2.0);
        if ui
            .add_enabled(
                has_sound,
                egui::Button::new(
                    egui::RichText::new("♪ Appliquer l'autotune").color(Color32::WHITE),
                )
                .fill(pal.accent),
            )
            .on_hover_text(
                "Corrige la justesse entre DÉBUT et FIN sur ce pad. Rappuyer corrige encore ; \
                 Cmd+Z revient au son d'avant.",
            )
            .clicked()
        {
            self.autotune_zone(pad);
        }
        ui.weak(
            "Pour une voix ou un instrument seul (une note à la fois). Sur un morceau \
             entier, isole d'abord la voix avec « ✂ Stems ».",
        );
    }

    /// Zone DÉBUT–FIN du pad dans son son source, ou `None` (message dans la barre d'état).
    fn autotune_zone_bounds(&mut self, pad: usize) -> Option<(Source, usize, usize)> {
        let p = &self.pads[pad];
        let (Some(full), Some(source)) = (p.full.clone(), p.source.clone()) else {
            self.status = "Charge d'abord un son sur ce pad".into();
            return None;
        };
        let (a, b) = zone_in_source(p.start, p.end, full.data.len(), source.0.len());
        if b <= a + 1 {
            self.status = "La zone entre DÉBUT et FIN est vide".into();
            return None;
        }
        Some((source, a, b))
    }

    /// « Trouver la tonalité » : règle la tonique et la gamme d'après la voix de la zone.
    fn detect_key(&mut self, pad: usize, r: &mut autotune::Reglages) {
        let Some((source, a, b)) = self.autotune_zone_bounds(pad) else {
            return;
        };
        let an = autotune::analyser(&source.0[a..b], source.1);
        match autotune::detecter_tonalite(&an) {
            Some((tonique, gamme)) => {
                r.tonique = tonique;
                r.gamme = gamme;
                self.status = format!(
                    "Tonalité trouvée : {}. Vérifie à l'oreille, puis « Appliquer l'autotune ».",
                    r.tonalite_label()
                );
            }
            None => {
                self.status = "Pas assez de notes chantées dans la zone pour trouver la \
                               tonalité (il faut au moins une demi-seconde de voix)."
                    .into();
            }
        }
    }

    /// « Appliquer l'autotune » : corrige la zone DÉBUT–FIN du pad dans sa propre copie du
    /// son. Les marqueurs ne bougent pas (la durée ne change pas) ; les tranches qui
    /// partageaient le même son gardent l'original. Cmd+Z revient.
    pub(super) fn autotune_zone(&mut self, pad: usize) {
        let Some((source, a, b)) = self.autotune_zone_bounds(pad) else {
            return;
        };
        let r = self.autotune;
        let sr = source.1;
        let zone = &source.0[a..b];
        let an = autotune::analyser(zone, sr);
        if autotune::duree_chantee(&an) < 0.05 {
            self.status = "Aucune note nette dans la zone : l'autotune marche sur une voix ou \
                           un instrument qui joue une note à la fois."
                .into();
            return;
        }
        let avant = autotune::ecart_moyen_cents(&an, r.tonique, r.gamme);
        let corrige = autotune::corriger_avec(zone, &an, &r);
        let apres =
            autotune::ecart_moyen_cents(&autotune::analyser(&corrige, sr), r.tonique, r.gamme);
        let mut data = source.0.clone();
        data[a..b].copy_from_slice(&corrige);
        let new_src = Arc::new((data, sr));
        let p = &self.pads[pad];
        let prepared = Arc::new(Sample::prepare(
            &p.name,
            &new_src.0,
            new_src.1,
            self.sample_rate,
            self.colour_params().as_ref(),
        ));
        let (start, end) = (p.start, p.end);
        let p = &mut self.pads[pad];
        p.peaks = compute_peaks(&prepared.data);
        p.end = end.min(prepared.data.len());
        p.start = start.min(p.end.saturating_sub(1));
        p.source = Some(new_src);
        p.full = Some(prepared);
        // Le son n'est plus celui du fichier : le projet en gardera une copie WAV.
        p.path = None;
        self.apply_region(pad);
        let ecart = match (avant, apres) {
            (Some(x), Some(y)) => format!(" (écart moyen {x:.0} → {y:.0} cents)"),
            _ => String::new(),
        };
        self.status = format!(
            "Autotune appliqué au pad {} en {}{ecart}. Cmd+Z pour revenir.",
            pad + 1,
            r.tonalite_label()
        );
    }
}

fn vitesse_label(ms: f32) -> String {
    if ms < 0.5 {
        "0 ms (robot)".into()
    } else {
        format!("{ms:.0} ms")
    }
}
