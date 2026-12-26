//! Écran « AUTOTUNE » (touche sous NOTE REPEAT, à droite des pads), comme la table de
//! mixage : on choisit une piste, la tonalité, la vitesse et la force, et la correction de
//! justesse s'applique à tout le son de la piste. La courbe montre la hauteur chantée (gris)
//! et la hauteur corrigée (couleur d'accent) sur les lignes des notes.

use std::sync::Arc;

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Vec2};

use super::{compute_peaks, App};
use crate::autotune::{self, Analyse, Gamme};
use crate::engine::Command;
use crate::sample::Sample;
use crate::sequencer::NUM_PADS;

/// Analyse de la hauteur gardée pour l'affichage : (pad, adresse du son source, analyse).
pub(super) type AutotuneCache = Option<(usize, usize, Arc<Analyse>)>;

/// Largeur de la liste des pistes.
const LIST_W: f32 = 250.0;

impl App {
    /// Ouvre l'écran Autotune (et ferme les autres écrans pleine fenêtre).
    pub(super) fn open_autotune(&mut self) {
        self.autotune_open = true;
        self.harmonie_open = false;
        self.mixer_open = false;
        self.sample_open = false;
    }

    /// Analyse de la hauteur du son entier de `pad`, recalculée seulement si le son a changé.
    fn autotune_analysis(&mut self, pad: usize) -> Option<Arc<Analyse>> {
        let source = self.pads[pad].source.clone()?;
        let key = Arc::as_ptr(&source) as usize;
        if let Some((p, k, an)) = &self.autotune_cache {
            if *p == pad && *k == key {
                return Some(an.clone());
            }
        }
        let an = Arc::new(autotune::analyser(&source.0, source.1));
        self.autotune_cache = Some((pad, key, an.clone()));
        Some(an)
    }

    /// L'écran Autotune, à la place du séquenceur et des pads.
    pub(super) fn autotune_screen_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui
                .add_sized([150.0, 30.0], egui::Button::new("◀ Séquenceur"))
                .on_hover_text("Revenir au séquenceur et aux pads (Échap)")
                .clicked()
            {
                self.autotune_open = false;
            }
            ui.add_space(8.0);
            ui.heading("AUTOTUNE");
            ui.add_space(16.0);
            self.transport_keys(ui);
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.weak("Choisis une piste à gauche, règle la tonalité, puis applique.");
                ui.weak("Toute la piste est corrigée. Cmd+Z revient au son d'avant.");
                ui.weak("Pour une voix ou un instrument seul (une note à la fois).");
            });
        });
        ui.add_space(8.0);
        ui.separator();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(LIST_W);
                self.autotune_track_list(ui);
            });
            ui.separator();
            ui.vertical(|ui| self.autotune_panel(ui));
        });
    }

    fn autotune_track_list(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("PISTES").strong());
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .id_salt("autotune-tracks")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let rows = self.visible_rows.min(NUM_PADS);
                for pad in 0..rows {
                    let has = self.pads[pad].full.is_some();
                    let name = if has {
                        self.pads[pad].name.clone()
                    } else {
                        "(vide)".into()
                    };
                    let secs = self.pads[pad]
                        .source
                        .as_ref()
                        .map(|s| s.0.len() as f32 / s.1 as f32);
                    let text = match secs {
                        Some(s) => format!("{:>2}  {name}  ·  {s:.1} s", pad + 1),
                        None => format!("{:>2}  {name}", pad + 1),
                    };
                    let resp = ui.add_enabled(
                        has,
                        egui::Button::selectable(self.selected == pad, text)
                            .truncate()
                            .min_size(Vec2::new(LIST_W - 8.0, 26.0)),
                    );
                    if resp.clicked() {
                        self.selected = pad;
                    }
                }
            });
    }

    fn autotune_panel(&mut self, ui: &mut egui::Ui) {
        let pad = self.selected;
        let Some(source) = self.pads[pad].source.clone() else {
            ui.add_space(20.0);
            ui.label("Cette piste est vide : choisis une piste qui a un son, à gauche.");
            return;
        };
        let secs = source.0.len() as f32 / source.1 as f32;
        ui.label(
            egui::RichText::new(format!(
                "Piste {} · {} · {secs:.2} s",
                pad + 1,
                self.pads[pad].name
            ))
            .strong()
            .size(16.0),
        );
        ui.add_space(6.0);
        let an = self.autotune_analysis(pad);
        let mut r = self.autotune;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().slider_width = 150.0;
            ui.label("Tonalité");
            ui.add_enabled_ui(r.gamme != Gamme::Chromatique, |ui| {
                egui::ComboBox::from_id_salt("autotune-tonique")
                    .width(56.0)
                    .selected_text(autotune::NOTES[r.tonique as usize % 12])
                    .show_ui(ui, |ui| {
                        for (i, n) in autotune::NOTES.iter().enumerate() {
                            ui.selectable_value(&mut r.tonique, i as u8, *n);
                        }
                    })
                    .response
                    .on_disabled_hover_text(
                        "En gamme chromatique, chaque note va sur le demi-ton le plus proche : \
                         la tonique ne compte pas.",
                    );
            });
            egui::ComboBox::from_id_salt("autotune-gamme")
                .width(160.0)
                .selected_text(r.gamme.label())
                .show_ui(ui, |ui| {
                    for g in Gamme::ALL {
                        ui.selectable_value(&mut r.gamme, g, g.label());
                    }
                });
            if ui
                .button("Trouver la tonalité")
                .on_hover_text(
                    "Écoute la piste et devine sa tonalité (majeur ou mineur). Vérifie à \
                     l'oreille : un morceau peut hésiter entre deux.",
                )
                .clicked()
            {
                match an.as_deref().and_then(autotune::detecter_tonalite) {
                    Some((t, g)) => {
                        r.tonique = t;
                        r.gamme = g;
                        self.status = format!(
                            "Tonalité trouvée : {}. Vérifie à l'oreille, puis « Appliquer ».",
                            autotune::tonalite_label(t, g)
                        );
                    }
                    None => {
                        self.status = "Pas assez de notes chantées pour trouver la tonalité \
                                       (il faut au moins une demi-seconde de voix)."
                            .into()
                    }
                }
            }
            ui.separator();
            ui.label("Vitesse");
            ui.add(
                egui::Slider::new(&mut r.vitesse_ms, 0.0..=200.0)
                    .step_by(1.0)
                    .custom_formatter(|v, _| vitesse_label(v as f32)),
            )
            .on_hover_text(
                "Temps que met la note à rejoindre la bonne hauteur. 0 = tout de suite : effet \
                 robot, les notes sautent d'une marche à l'autre. 50 à 200 ms : correction \
                 discrète, le vibrato et les glissés restent.",
            );
            ui.separator();
            ui.label("Force");
            let mut pct = r.force * 100.0;
            ui.add(
                egui::Slider::new(&mut pct, 0.0..=100.0)
                    .step_by(1.0)
                    .fixed_decimals(0)
                    .suffix(" %"),
            )
            .on_hover_text(
                "Part de la correction : 100 % = note parfaitement juste, 50 % = la note fait \
                 la moitié du chemin.",
            );
            r.force = pct / 100.0;
        });
        self.autotune = r;
        ui.add_space(6.0);
        let pal = self.skin.palette();
        ui.horizontal(|ui| {
            if ui
                .add_sized(
                    [240.0, 32.0],
                    egui::Button::new(
                        egui::RichText::new(format!("♪ Appliquer à toute la piste {}", pad + 1))
                            .color(Color32::WHITE),
                    )
                    .fill(pal.accent),
                )
                .on_hover_text(
                    "Corrige la justesse de tout le son de cette piste. Rappuyer corrige \
                     encore ; Cmd+Z revient au son d'avant.",
                )
                .clicked()
            {
                self.autotune_track(pad);
            }
            if ui
                .add_sized([110.0, 32.0], egui::Button::new("▶ Écouter"))
                .clicked()
            {
                self.listen_pad(pad);
            }
            if ui
                .add_sized([90.0, 32.0], egui::Button::new("■ Stop"))
                .clicked()
            {
                self.ctrl.send(Command::StopPad(pad));
            }
            if let Some(an) = &an {
                if let Some(c) = autotune::ecart_moyen_cents(an, r.tonique, r.gamme) {
                    ui.add_space(10.0);
                    ui.label(format!(
                        "Justesse : écart moyen {c:.0} cents avec {} (100 cents = un demi-ton)",
                        r.tonalite_label()
                    ));
                }
            }
        });
        ui.add_space(8.0);
        match &an {
            Some(an) if autotune::duree_chantee(an) > 0.0 => self.autotune_curve(ui, an, secs),
            _ => {
                ui.add_space(20.0);
                ui.label(
                    "Aucune note nette dans cette piste : l'autotune marche sur une voix ou un \
                     instrument qui joue une note à la fois. Sur un morceau entier, isole d'abord \
                     la voix avec « ✂ Stems » (page Sample).",
                );
            }
        }
    }

    /// La courbe de hauteur : lignes des notes (celles de la gamme plus marquées), hauteur
    /// chantée en gris, hauteur après correction en couleur d'accent.
    fn autotune_curve(&self, ui: &mut egui::Ui, an: &Analyse, secs: f32) {
        let pal = self.skin.palette();
        let r = &self.autotune;
        let pts = autotune::courbe(an, r);
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for (m, c) in pts.iter().flatten() {
            lo = lo.min(m.min(*c));
            hi = hi.max(m.max(*c));
        }
        let lo = (lo.floor() - 1.0).max(0.0);
        let hi = (hi.ceil() + 1.0).max(lo + 12.0);
        let h = (ui.available_height() - 30.0).max(260.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(
            rect,
            CornerRadius::same(pal.radius),
            ui.visuals().extreme_bg_color,
        );
        let lane = Rect::from_min_max(
            rect.min + Vec2::new(46.0, 8.0),
            rect.max - Vec2::new(8.0, 22.0),
        );
        let y_of = |m: f32| lane.bottom() - (m - lo) / (hi - lo) * lane.height();
        let x_of = |t: f32| lane.left() + t / secs.max(1e-3) * lane.width();
        let ink = ui.visuals().text_color();
        for n in lo as i32..=hi as i32 {
            let classe = (n - r.tonique as i32).rem_euclid(12) as u8;
            let in_scale = r.gamme.intervalles().contains(&classe);
            let y = y_of(n as f32);
            let stroke = if in_scale {
                Stroke::new(1.0, ink.gamma_multiply(0.28))
            } else {
                Stroke::new(1.0, ink.gamma_multiply(0.07))
            };
            painter.line_segment(
                [Pos2::new(lane.left(), y), Pos2::new(lane.right(), y)],
                stroke,
            );
            if in_scale || hi - lo <= 16.0 {
                let octave = n / 12 - 1;
                painter.text(
                    Pos2::new(lane.left() - 6.0, y),
                    Align2::RIGHT_CENTER,
                    format!("{}{octave}", autotune::NOTES[n.rem_euclid(12) as usize]),
                    FontId::monospace(10.0),
                    if in_scale {
                        ink
                    } else {
                        ink.gamma_multiply(0.4)
                    },
                );
            }
        }
        // Repères de temps (secondes) sous la courbe.
        let step = if secs > 120.0 {
            30.0
        } else if secs > 30.0 {
            10.0
        } else if secs > 8.0 {
            2.0
        } else {
            1.0
        };
        let mut t = 0.0;
        while t <= secs {
            painter.text(
                Pos2::new(x_of(t), lane.bottom() + 12.0),
                Align2::CENTER_CENTER,
                format!("{t:.0} s"),
                FontId::monospace(10.0),
                ink.gamma_multiply(0.6),
            );
            t += step;
        }
        let pas_s = an.pas as f32 / an.sr as f32;
        let grey = Color32::from_gray(150);
        let mut prev: Option<Pos2> = None;
        for (i, p) in pts.iter().enumerate() {
            let x = x_of(i as f32 * pas_s);
            match p {
                Some((m, c)) => {
                    painter.circle_filled(Pos2::new(x, y_of(*m)), 1.4, grey);
                    let q = Pos2::new(x, y_of(*c));
                    if let Some(pp) = prev {
                        painter.line_segment([pp, q], Stroke::new(2.0, pal.accent));
                    }
                    prev = Some(q);
                }
                None => prev = None,
            }
        }
        // Légende.
        let lx = lane.right() - 300.0;
        let ly = lane.top() + 10.0;
        painter.circle_filled(Pos2::new(lx, ly), 3.0, grey);
        painter.text(
            Pos2::new(lx + 8.0, ly),
            Align2::LEFT_CENTER,
            "hauteur chantée",
            FontId::proportional(12.0),
            ink,
        );
        painter.line_segment(
            [Pos2::new(lx + 130.0, ly), Pos2::new(lx + 148.0, ly)],
            Stroke::new(2.5, pal.accent),
        );
        painter.text(
            Pos2::new(lx + 154.0, ly),
            Align2::LEFT_CENTER,
            "après autotune",
            FontId::proportional(12.0),
            ink,
        );
    }

    /// « Appliquer à toute la piste » : corrige tout le son de la piste, dans sa propre copie
    /// (les autres pistes qui partageaient le même son gardent l'original). La durée ne change
    /// pas, les marqueurs DÉBUT et FIN restent en place. Cmd+Z revient.
    pub(super) fn autotune_track(&mut self, pad: usize) {
        let Some(source) = self.pads[pad].source.clone() else {
            self.status = "Cette piste est vide".into();
            return;
        };
        let Some(an) = self.autotune_analysis(pad) else {
            return;
        };
        if autotune::duree_chantee(&an) < 0.05 {
            self.status = "Aucune note nette dans cette piste : l'autotune marche sur une voix \
                           ou un instrument qui joue une note à la fois."
                .into();
            return;
        }
        let r = self.autotune;
        let sr = source.1;
        let avant = autotune::ecart_moyen_cents(&an, r.tonique, r.gamme);
        let data = autotune::corriger_avec(&source.0, &an, &r);
        let after = Arc::new(autotune::analyser(&data, sr));
        let apres = autotune::ecart_moyen_cents(&after, r.tonique, r.gamme);
        let new_src = Arc::new((data, sr));
        // L'analyse du son corrigé sert tout de suite à la courbe.
        self.autotune_cache = Some((pad, Arc::as_ptr(&new_src) as usize, after));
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
            "Autotune appliqué à toute la piste {} en {}{ecart}. Cmd+Z pour revenir.",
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
