//! Les 16 pads de la MPC, en 4 × 4 sous le séquenceur, disposés comme sur la machine : pad 1
//! en bas à gauche, pad 16 en haut à droite (mêmes rangées que le clavier : WXCV, QSDF, AZER,
//! 1234). À gauche, la molette de vélocité et les touches TABLE DE MIXAGE et SAMPLE ; à droite,
//! FULL LEVEL, 16 LEVELS, 16 HAUTEURS, NOTE REPEAT et les touches AUTOTUNE et HARMONISER.
//!
//! Dans la page Sample, une version réduite des pads sert seulement à choisir le pad à éditer.

use std::time::Duration;

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Vec2};

use super::{
    library, mixer, pitch_label, sixteen_level_velocity, sixteen_pitch, App, Tab,
    PAD_LABELS_AZERTY, PITCH_OCTAVES,
};

/// Écart entre deux pads.
const GAP: f32 = 10.0;
/// Marge du cadre autour des 4 × 4 pads.
const FRAME: f32 = 12.0;
/// Largeur de la colonne de droite : deux grandes touches côte à côte (AUTOTUNE, HARMONISER).
const RIGHT_W: f32 = 2.0 * mixer::KEY_W + 8.0;
/// Durée pendant laquelle un pad frappé reste allumé.
const LIT_MS: u128 = 140;

/// Ordre d'affichage, ligne par ligne depuis le haut : 13–16, 9–12, 5–8, 1–4.
fn pad_at(row: usize, col: usize) -> usize {
    (3 - row) * 4 + col
}

/// Hauteur de la zone des pads pour une fenêtre dont la partie centrale fait `avail` pixels :
/// le séquenceur garde au moins ~330 px, les pads entre 260 et 440 px.
pub(super) fn panel_height(avail: f32) -> f32 {
    (avail - 330.0).clamp(260.0, 440.0)
}

impl App {
    /// La zone des pads sous le séquenceur (hauteur fixée par le panneau qui la contient).
    pub(super) fn pads_panel_ui(&mut self, ui: &mut egui::Ui) {
        let h = ui.available_height();
        // Côté d'un pad : ce que permet la hauteur, et la largeur une fois les colonnes posées.
        let by_h = (h - 2.0 * FRAME - 3.0 * GAP - 8.0) / 4.0;
        let by_w = (ui.available_width() - 110.0 - RIGHT_W - 2.0 * FRAME - 3.0 * GAP - 40.0) / 4.0;
        let size = by_h.min(by_w).clamp(48.0, 104.0);
        let grid_w = 4.0 * size + 3.0 * GAP + 2.0 * FRAME;
        let total = 104.0 + 16.0 + grid_w + 16.0 + RIGHT_W;
        ui.horizontal_top(|ui| {
            ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                self.velocity_knob_ui(ui);
                self.mixer_key_ui(ui);
                self.sample_key_ui(ui);
            });
            ui.add_space(16.0);
            self.pad_grid(ui, size);
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.set_width(RIGHT_W);
                self.pad_modes_ui(ui);
            });
        });
    }

    pub(super) fn mixer_key_ui(&mut self, ui: &mut egui::Ui) {
        let clicked = mixer::mixer_key(ui, self.skin)
            .on_hover_text("Table de mixage : volume, égaliseur, panoramique, effets, mute et solo de chaque piste, avec vu-mètres")
            .clicked();
        if clicked {
            self.mixer_open = true;
            self.sample_open = false;
            self.autotune_open = false;
            self.harmonie_open = false;
        }
    }

    fn sample_key_ui(&mut self, ui: &mut egui::Ui) {
        let clicked = mixer::sample_key(ui, self.skin)
            .on_hover_text("Page Sample : forme d'onde du pad choisi, découpe, tempo, réglages du son, enregistrement, Song et MIDI")
            .clicked();
        if clicked {
            self.sample_open = true;
            self.mixer_open = false;
            self.autotune_open = false;
            self.harmonie_open = false;
        }
    }

    /// FULL LEVEL, 16 LEVELS, 16 HAUTEURS et NOTE REPEAT, en touches allumées quand elles sont actives.
    fn pad_modes_ui(&mut self, ui: &mut egui::Ui) {
        let w = RIGHT_W;
        ui.add_space(8.0);
        if ui
            .add_sized([w, 30.0], egui::Button::new("FULL LEVEL").selected(self.full_level))
            .on_hover_text("Tous les coups des pads à la vélocité maximale (127), sans tenir compte de la molette")
            .clicked()
        {
            self.set_full_level(!self.full_level);
        }
        let sixteen = self.sixteen_levels.is_some();
        if ui
            .add_sized([w, 30.0], egui::Button::new("16 LEVELS").selected(sixteen))
            .on_hover_text(
                "Le son du pad choisi joue sur les 16 pads, du plus doux (pad 1) au plus fort (pad 16). \
                 Rappuie pour revenir aux 16 sons.",
            )
            .clicked()
        {
            self.set_sixteen_levels(!sixteen);
        }
        let pitches = self.sixteen_pitches.is_some();
        let playable = pitches || self.pads[self.selected].full.is_some();
        if ui
            .add_enabled_ui(playable, |ui| {
                ui.add_sized(
                    [w, 30.0],
                    egui::Button::new("16 HAUTEURS").selected(pitches),
                )
            })
            .inner
            .on_hover_text(
                "Le son du pad choisi joue comme un clavier sur les 16 pads : un demi-ton de plus \
                 par pad. Rappuie pour revenir aux 16 sons.",
            )
            .on_disabled_hover_text("Choisis d'abord un pad qui a un son")
            .clicked()
        {
            self.set_sixteen_pitches(!pitches);
        }
        if self.sixteen_pitches.is_some() {
            self.octave_ui(ui);
        }
        let mut repeat = self.note_repeat;
        if ui
            .add_sized(
                [w, 30.0],
                egui::Button::new("⟳ NOTE REPEAT").selected(repeat),
            )
            .on_hover_text(
                "Tenir un pad le rejoue en rythme (pas réglé dans la barre de la séquence)",
            )
            .clicked()
        {
            repeat = !repeat;
            self.set_note_repeat(repeat);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if mixer::autotune_key(ui, self.skin)
                .on_hover_text(
                    "Autotune : corrige la justesse d'une voix sur toute une piste, vers les \
                     notes d'une gamme",
                )
                .clicked()
            {
                self.open_autotune();
            }
            if mixer::harmonie_key(ui, self.skin)
                .on_hover_text(
                    "Harmoniser : ramène un son sur le tempo et la tonalité d'un autre, pour les \
                     jouer ensemble",
                )
                .clicked()
            {
                self.open_harmonie();
            }
        });
        ui.add_space(6.0);
        let hint = match self.spread_pad() {
            Some(src) => format!(
                "{} : pad {} ({}) sur les 16 pads.",
                if self.sixteen_pitches.is_some() {
                    "16 HAUTEURS"
                } else {
                    "16 LEVELS"
                },
                src + 1,
                self.pad_name(src)
            ),
            None => "Clic sur un pad : joue le son et le choisit.\nGlisser un son de la bibliothèque sur un pad pour l'y charger.".into(),
        };
        ui.add(egui::Label::new(egui::RichText::new(hint).weak()).wrap());
    }

    /// Octave des pads en mode 16 HAUTEURS : − et + de part et d'autre de la valeur.
    fn octave_ui(&mut self, ui: &mut egui::Ui) {
        let octave = self.pitch_octave;
        let mut wanted = octave;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let key = |ui: &mut egui::Ui, text, on, tip| {
                ui.add_enabled_ui(on, |ui| ui.add_sized([32.0, 24.0], egui::Button::new(text)))
                    .inner
                    .on_hover_text(tip)
                    .clicked()
            };
            if key(
                ui,
                "−",
                octave > *PITCH_OCTAVES.start(),
                "Une octave plus grave",
            ) {
                wanted -= 1;
            }
            ui.add_sized(
                [RIGHT_W - 74.0, 24.0],
                egui::Label::new(format!("Octave {}", pitch_label(octave))),
            );
            if key(
                ui,
                "+",
                octave < *PITCH_OCTAVES.end(),
                "Une octave plus aiguë",
            ) {
                wanted += 1;
            }
        });
        if wanted != octave {
            self.set_pitch_octave(wanted);
        }
    }

    fn pad_name(&self, pad: usize) -> &str {
        if self.pads[pad].name.is_empty() {
            "(vide)"
        } else {
            &self.pads[pad].name
        }
    }

    /// Les 4 × 4 pads jouables.
    fn pad_grid(&mut self, ui: &mut egui::Ui, size: f32) {
        let pal = self.skin.palette();
        let side = 4.0 * size + 3.0 * GAP + 2.0 * FRAME;
        let (frame, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
        ui.painter()
            .rect_filled(frame, CornerRadius::same(pal.radius), pal.well);
        let mut any_lit = false;
        for row in 0..4 {
            for col in 0..4 {
                let pad = pad_at(row, col);
                let min = frame.min
                    + Vec2::new(
                        FRAME + col as f32 * (size + GAP),
                        FRAME + row as f32 * (size + GAP),
                    );
                let rect = Rect::from_min_size(min, Vec2::splat(size));
                let resp = ui.interact(
                    rect,
                    ui.make_persistent_id(("mpc-pad", pad)),
                    Sense::click(),
                );
                // Un pad joue dès qu'on appuie (comme sur la machine), pas au relâché.
                if resp.is_pointer_button_down_on() && self.mouse_repeat != Some(pad) {
                    if let Some(old) = self.mouse_repeat.take() {
                        self.pad_up(old);
                    }
                    self.mouse_repeat = Some(pad);
                    if self.spread_pad().is_none() {
                        self.selected = pad;
                    }
                    self.pad_down(pad);
                }
                let lit = self.held[pad]
                    || self.mouse_repeat == Some(pad)
                    || self.pad_lit[pad].is_some_and(|t| t.elapsed().as_millis() < LIT_MS)
                    || (self.spread_pad().is_none()
                        && self.flash[pad].is_some_and(|t| t.elapsed().as_millis() < LIT_MS));
                any_lit |= lit;
                let selected = self.spread_pad().is_none() && self.selected == pad;
                let pitch = sixteen_pitch(pad, self.pitch_octave);
                let label = if self.sixteen_levels.is_some() {
                    format!("vél. {}", sixteen_level_velocity(pad))
                } else if self.sixteen_pitches.is_none() {
                    self.pad_name(pad).to_string()
                } else if pitch == 0 {
                    "origine".into()
                } else {
                    format!("{} dt", pitch_label(pitch))
                };
                let empty = self.spread_pad().is_none() && self.pads[pad].full.is_none();
                let hover = resp.hovered();
                draw_pad(
                    ui, self.skin, rect, pad, &label, lit, selected, empty, hover, true,
                );
                let tip = match self.spread_pad() {
                    Some(src) if self.sixteen_pitches.is_some() => format!(
                        "Pad {} : {} à {} demi-tons (touche {})",
                        pad + 1,
                        self.pad_name(src),
                        pitch_label(pitch),
                        PAD_LABELS_AZERTY[pad]
                    ),
                    Some(src) => format!(
                        "Pad {} : {} à la vélocité {}",
                        pad + 1,
                        self.pad_name(src),
                        sixteen_level_velocity(pad)
                    ),
                    None => format!(
                        "Pad {} : {} (touche {})",
                        pad + 1,
                        self.pad_name(pad),
                        PAD_LABELS_AZERTY[pad]
                    ),
                };
                let resp = resp.on_hover_text(tip);
                // Son glissé depuis la bibliothèque : il ira sur ce pad.
                if resp.dnd_hover_payload::<library::LibDrag>().is_some() {
                    ui.painter().rect_stroke(
                        rect,
                        CornerRadius::same(6),
                        Stroke::new(2.5, pal.accent),
                        egui::StrokeKind::Outside,
                    );
                }
                if let Some(d) = resp.dnd_release_payload::<library::LibDrag>() {
                    self.library.drop = Some((pad, d.0.clone()));
                }
            }
        }
        if any_lit {
            ui.ctx().request_repaint_after(Duration::from_millis(30));
        }
    }

    /// Page Sample : petits pads 4 × 4 pour choisir le pad à éditer (un clic le choisit sans
    /// le jouer).
    pub(super) fn pad_picker_ui(&mut self, ui: &mut egui::Ui) {
        let size = 44.0;
        let gap = 8.0;
        ui.vertical_centered(|ui| ui.weak("CHOISIR LE PAD"));
        ui.add_space(4.0);
        let pal = self.skin.palette();
        let side = 4.0 * size + 3.0 * gap + 16.0;
        let (frame, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
        ui.painter()
            .rect_filled(frame, CornerRadius::same(pal.radius), pal.well);
        for row in 0..4 {
            for col in 0..4 {
                let pad = pad_at(row, col);
                let min = frame.min
                    + Vec2::new(
                        8.0 + col as f32 * (size + gap),
                        8.0 + row as f32 * (size + gap),
                    );
                let rect = Rect::from_min_size(min, Vec2::splat(size));
                let resp = ui.interact(
                    rect,
                    ui.make_persistent_id(("pick-pad", pad)),
                    Sense::click(),
                );
                let empty = self.pads[pad].full.is_none();
                let lit = self.flash[pad].is_some_and(|t| t.elapsed().as_millis() < LIT_MS);
                draw_pad(
                    ui,
                    self.skin,
                    rect,
                    pad,
                    "",
                    lit,
                    self.selected == pad,
                    empty,
                    resp.hovered(),
                    false,
                );
                let resp = resp.on_hover_text(format!("Pad {} : {}", pad + 1, self.pad_name(pad)));
                if resp.clicked() {
                    self.selected = pad;
                    if self.tab != Tab::Sample && self.tab != Tab::Record {
                        self.tab = Tab::Sample;
                    }
                }
                if let Some(d) = resp.dnd_release_payload::<library::LibDrag>() {
                    self.library.drop = Some((pad, d.0.clone()));
                }
            }
        }
        ui.add_space(6.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(format!(
                    "Pad {} : {}",
                    self.selected + 1,
                    self.pad_name(self.selected)
                ))
                .small(),
            )
            .truncate(),
        );
    }
}

/// Dessine un pad : face en caoutchouc gris, numéro en haut à gauche, touche du clavier en haut
/// à droite, nom du son en bas. Allumé (orange) quand il joue ; contour clair s'il est choisi.
#[allow(clippy::too_many_arguments)]
fn draw_pad(
    ui: &egui::Ui,
    skin: crate::skin::Skin,
    rect: Rect,
    pad: usize,
    label: &str,
    lit: bool,
    selected: bool,
    empty: bool,
    hover: bool,
    big: bool,
) {
    let p = skin.palette();
    let painter = ui.painter_at(rect.expand(4.0));
    let r = CornerRadius::same(6);
    let light = skin.is_light();
    let (face, lip) = if lit {
        (p.accent, p.accent.gamma_multiply(0.7))
    } else if light {
        let f = if hover { 205 } else { 218 };
        (Color32::from_gray(f), Color32::from_gray(178))
    } else {
        let f = if hover { 84 } else { 74 };
        (Color32::from_gray(f), Color32::from_gray(58))
    };
    // Lèvre du bas : le pad a un peu d'épaisseur.
    painter.rect_filled(rect, r, lip);
    painter.rect_filled(
        Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.max.y - 4.0)),
        r,
        face,
    );
    if lit {
        painter.rect_stroke(
            rect.expand(1.5),
            r,
            Stroke::new(2.0, p.accent.gamma_multiply(0.5)),
            egui::StrokeKind::Outside,
        );
    }
    if selected {
        painter.rect_stroke(
            rect.expand(2.5),
            CornerRadius::same(8),
            Stroke::new(2.0, p.ink),
            egui::StrokeKind::Outside,
        );
    }
    let ink = if lit {
        Color32::from_gray(25)
    } else if light {
        Color32::from_gray(40)
    } else {
        Color32::from_gray(215)
    };
    let dim = if lit {
        Color32::from_gray(45)
    } else if light {
        Color32::from_gray(110)
    } else {
        Color32::from_gray(140)
    };
    let small = if big { 10.5 } else { 9.5 };
    let num = if big {
        format!("PAD {}", pad + 1)
    } else {
        format!("{}", pad + 1)
    };
    painter.text(
        rect.min + Vec2::new(6.0, 5.0),
        Align2::LEFT_TOP,
        num,
        FontId::monospace(small),
        ink,
    );
    // Touche du clavier, dans un petit cadre.
    let key = painter.layout_no_wrap(
        PAD_LABELS_AZERTY[pad].to_string(),
        FontId::monospace(small),
        dim,
    );
    let kr = Rect::from_min_size(
        Pos2::new(rect.max.x - 6.0 - key.size().x - 6.0, rect.min.y + 4.0),
        key.size() + Vec2::new(6.0, 2.0),
    );
    painter.rect_stroke(kr, 1.0, Stroke::new(1.0, dim), egui::StrokeKind::Inside);
    painter.galley(kr.min + Vec2::new(3.0, 1.0), key, dim);
    if big && !label.is_empty() {
        let text_w = rect.width() - 12.0;
        let colour = if empty { dim } else { ink };
        let galley = painter.layout(label.to_string(), FontId::monospace(small), colour, text_w);
        // Deux lignes au plus, collées en bas du pad.
        let lines = galley.rows.len().min(2) as f32;
        let row_h = galley.rows.first().map_or(12.0, |r| r.height());
        let y = rect.max.y - 8.0 - lines * row_h;
        let clip = Rect::from_min_max(
            Pos2::new(rect.min.x, y),
            Pos2::new(rect.max.x, rect.max.y - 6.0),
        );
        painter
            .with_clip_rect(clip)
            .galley(Pos2::new(rect.min.x + 6.0, y), galley, colour);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sequencer::NUM_PADS;

    #[test]
    fn pads_are_laid_out_like_the_mpc() {
        // Pad 1 en bas à gauche, pad 16 en haut à droite.
        assert_eq!(pad_at(3, 0), 0);
        assert_eq!(pad_at(3, 3), 3);
        assert_eq!(pad_at(0, 0), 12);
        assert_eq!(pad_at(0, 3), 15);
        let mut all: Vec<usize> = (0..4)
            .flat_map(|r| (0..4).map(move |c| pad_at(r, c)))
            .collect();
        all.sort();
        assert_eq!(all, (0..NUM_PADS).collect::<Vec<_>>());
    }

    #[test]
    fn sixteen_levels_go_from_soft_to_full() {
        assert_eq!(sixteen_level_velocity(0), 8);
        assert_eq!(sixteen_level_velocity(15), 127);
        for p in 1..NUM_PADS {
            assert!(sixteen_level_velocity(p) > sixteen_level_velocity(p - 1));
        }
    }

    #[test]
    fn pad_zone_leaves_room_for_the_sequencer() {
        assert_eq!(panel_height(740.0), 410.0);
        assert_eq!(panel_height(400.0), 260.0);
        assert_eq!(panel_height(2000.0), 440.0);
    }
}
