//! Écran « 🎚 Table de mixage » : une tranche par piste du séquenceur, à la manière des grandes
//! consoles de studio (SSL) : égaliseur 4 bandes à boutons de couleur, envois réverbération et
//! delay, panoramique, Mute / Solo, long fader avec vu-mètre et bande de nom ; à droite, la
//! tranche MASTER (retours d'effets, vu-mètre stéréo, fader général).
//!
//! Les réglages sont ceux du pad (mêmes valeurs que l'inspecteur à droite, et
//! que le petit bouton de volume de la grille) : ils sont gardés dans le projet et annulables.

use std::f32::consts::PI;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Vec2};

use super::App;
use crate::engine::{Command, METERS};
use crate::fx::EQ_MAX_DB;
use crate::sequencer::NUM_PADS;
use crate::skin::{self, track_vol_gain, track_vol_label, track_vol_pos, Skin};

/// Largeur d'une tranche et de la tranche master.
const STRIP_W: f32 = 90.0;
const MASTER_W: f32 = 132.0;
/// Échelle des vu-mètres, en dB.
const METER_MIN_DB: f32 = -48.0;
const METER_MAX_DB: f32 = 6.0;
/// Retombée des vu-mètres (dB par seconde) et maintien de la crête.
const METER_FALL_DB_S: f32 = 26.0;
const PEAK_HOLD: Duration = Duration::from_millis(1500);
/// Graduations du fader, en dB (`None` = silence).
const FADER_MARKS: [(Option<f32>, &str); 7] = [
    (Some(6.0), "+6"),
    (Some(0.0), "0"),
    (Some(-5.0), "5"),
    (Some(-10.0), "10"),
    (Some(-20.0), "20"),
    (Some(-30.0), "30"),
    (None, "∞"),
];

/// Bandes de l'égaliseur, dans l'ordre d'une console (aigus en haut) : index de la bande du
/// pad, nom court, nom complet et couleur du bouton (rouge, vert, bleu, brun comme sur SSL).
const EQ_KNOBS: [(usize, &str, &str, Color32); 4] = [
    (3, "AIGUS", "Aigus", Color32::from_rgb(205, 52, 48)),
    (2, "HT-MÉD", "Hauts-médiums", Color32::from_rgb(46, 150, 84)),
    (1, "BS-MÉD", "Bas-médiums", Color32::from_rgb(48, 98, 190)),
    (0, "GRAVES", "Graves", Color32::from_rgb(120, 78, 46)),
];

/// État des vu-mètres côté interface : niveau affiché et crête maintenue.
pub(super) struct Meters {
    level: [f32; METERS],
    hold: [(f32, Instant); METERS],
    last: Instant,
}

impl Default for Meters {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            level: [0.0; METERS],
            hold: [(0.0, now); METERS],
            last: now,
        }
    }
}

impl Meters {
    /// Prend les crêtes envoyées par le moteur (et les remet à zéro), fait retomber le reste.
    /// Vrai si un vu-mètre bouge encore.
    fn update(&mut self, from_engine: &[std::sync::atomic::AtomicU32; METERS]) -> bool {
        let now = Instant::now();
        let dt = now.duration_since(self.last).as_secs_f32().min(0.25);
        self.last = now;
        let fall = 10f32.powf(-METER_FALL_DB_S * dt / 20.0);
        let mut moving = false;
        for i in 0..METERS {
            let v = f32::from_bits(from_engine[i].swap(0, Ordering::Relaxed));
            let v = if v.is_finite() { v } else { 0.0 };
            let l = (self.level[i] * fall).max(v);
            self.level[i] = if l < 1e-4 { 0.0 } else { l };
            let (h, t) = self.hold[i];
            if v >= h || now.duration_since(t) > PEAK_HOLD {
                self.hold[i] = (v.max(self.level[i]), now);
            }
            moving |= self.level[i] > 0.0 || self.hold[i].0 > 0.0;
        }
        moving
    }
}

fn to_db(g: f32) -> f32 {
    if g <= 1e-5 {
        -120.0
    } else {
        20.0 * g.log10()
    }
}

fn meter_frac(g: f32) -> f32 {
    ((to_db(g) - METER_MIN_DB) / (METER_MAX_DB - METER_MIN_DB)).clamp(0.0, 1.0)
}

/// Vu-mètre vertical à LED : vert, jaune au-dessus de −6 dB, rouge au-dessus de 0 dB.
fn draw_meter(painter: &egui::Painter, rect: Rect, level: f32, hold: f32) {
    painter.rect_filled(rect, CornerRadius::same(2), Color32::from_rgb(12, 12, 12));
    let inner = rect.shrink(2.0);
    let seg_h = 3.0;
    let gap = 1.0;
    let n = ((inner.height() + gap) / (seg_h + gap)).floor().max(1.0) as usize;
    let lit = meter_frac(level);
    let held = meter_frac(hold);
    for k in 0..n {
        let frac = (k as f32 + 0.5) / n as f32;
        let db = METER_MIN_DB + frac * (METER_MAX_DB - METER_MIN_DB);
        let on_c = if db > 0.0 {
            Color32::from_rgb(255, 50, 40)
        } else if db > -6.0 {
            Color32::from_rgb(250, 200, 40)
        } else {
            Color32::from_rgb(60, 220, 90)
        };
        let y1 = inner.bottom() - k as f32 * (seg_h + gap);
        let r = Rect::from_min_max(
            Pos2::new(inner.left(), y1 - seg_h),
            Pos2::new(inner.right(), y1),
        );
        let is_peak = hold > 1e-4 && (frac - held).abs() <= 0.5 / n as f32;
        let c = if frac <= lit || is_peak {
            on_c
        } else {
            on_c.gamma_multiply(0.13)
        };
        painter.rect_filled(r, CornerRadius::ZERO, c);
    }
}

/// Bouton rotatif de console. Glisser vers le haut (Maj = fin), molette, double-clic = valeur
/// par défaut. `bipolar` : l'arc part du centre (panoramique, égaliseur).
#[allow(clippy::too_many_arguments)]
fn knob(
    ui: &mut egui::Ui,
    rect: Rect,
    value: &mut f32,
    range: (f32, f32),
    default: f32,
    cap: Color32,
    bipolar: bool,
    dimmed: bool,
    wheel_acc: &mut f32,
) -> egui::Response {
    let resp = ui.allocate_rect(rect, Sense::click_and_drag());
    let (lo, hi) = range;
    let span = hi - lo;
    if resp.double_clicked() {
        *value = default;
    } else if resp.dragged() {
        let fine = if ui.input(|i| i.modifiers.shift) {
            0.2
        } else {
            1.0
        };
        let d = resp.drag_delta();
        let delta = (d.x - d.y) / 140.0 * span * fine;
        if delta != 0.0 {
            *value = (*value + delta).clamp(lo, hi);
        }
    }
    if resp.hovered() {
        let dy = ui.input(|i| i.smooth_scroll_delta.y + i.smooth_scroll_delta.x);
        if dy != 0.0 {
            ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
            *wheel_acc += dy;
            let steps = (*wheel_acc / 24.0).trunc();
            if steps != 0.0 {
                *wheel_acc -= steps * 24.0;
                *value = (*value + steps * span / 40.0).clamp(lo, hi);
            }
        }
    }
    let painter = ui.painter_at(rect.expand(2.0));
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.5 - 2.0;
    let (a0, sweep) = (0.75 * PI, 1.5 * PI);
    let at = |a: f32, rad: f32| c + Vec2::new(a.cos(), a.sin()) * rad;
    let t = ((*value - lo) / span).clamp(0.0, 1.0);
    // Graduations autour du bouton.
    for k in 0..=10 {
        let a = a0 + sweep * k as f32 / 10.0;
        painter.line_segment(
            [at(a, r + 0.5), at(a, r + 2.5)],
            Stroke::new(1.0, Color32::from_gray(150)),
        );
    }
    // Arc de la valeur.
    let from = if bipolar { 0.5 } else { 0.0 };
    let (s0, s1) = if t >= from { (from, t) } else { (t, from) };
    if s1 - s0 > 0.005 {
        let pts: Vec<Pos2> = (0..=20)
            .map(|i| at(a0 + sweep * (s0 + (s1 - s0) * i as f32 / 20.0), r - 1.0))
            .collect();
        let arc_c = if dimmed {
            Color32::from_gray(110)
        } else {
            Color32::from_rgb(255, 150, 40)
        };
        painter.add(egui::Shape::line(pts, Stroke::new(2.0, arc_c)));
    }
    // Jupe noire, puis le capuchon de couleur.
    let hot = resp.hovered() || resp.dragged();
    painter.circle_filled(
        c + Vec2::new(0.0, 1.5),
        r - 2.0,
        Color32::from_black_alpha(140),
    );
    painter.circle_filled(c, r - 2.5, Color32::from_rgb(28, 28, 30));
    let cap = if dimmed {
        cap.gamma_multiply(0.35)
    } else {
        cap
    };
    let cap = if hot { cap.linear_multiply(1.25) } else { cap };
    painter.circle_filled(c, r - 6.0, cap);
    painter.circle_stroke(c, r - 6.0, Stroke::new(1.0, Color32::from_white_alpha(40)));
    painter.line_segment(
        [at(a0 + sweep * t, 2.0), at(a0 + sweep * t, r - 3.0)],
        Stroke::new(2.0, Color32::WHITE),
    );
    resp
}

/// Petite étiquette centrée au-dessus d'un bouton.
fn caption(painter: &egui::Painter, pos: Pos2, text: &str, colour: Color32) {
    painter.text(
        pos,
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(9.5),
        colour,
    );
}

/// Bouton carré allumé / éteint (Mute, Solo, EQ).
fn lamp_button(
    ui: &mut egui::Ui,
    rect: Rect,
    text: &str,
    on: bool,
    on_c: Color32,
) -> egui::Response {
    let resp = ui.allocate_rect(rect, Sense::click());
    let painter = ui.painter_at(rect.expand(1.0));
    let pressed = resp.is_pointer_button_down_on();
    let face = if on {
        on_c
    } else if resp.hovered() {
        Color32::from_rgb(70, 70, 74)
    } else {
        Color32::from_rgb(52, 52, 56)
    };
    let r = if pressed { rect.shrink(1.0) } else { rect };
    painter.rect_filled(
        r.translate(Vec2::new(0.0, 1.5)),
        CornerRadius::same(3),
        Color32::from_black_alpha(150),
    );
    painter.rect_filled(r, CornerRadius::same(3), face);
    let txt = if on {
        if on_c.r() as u32 + on_c.g() as u32 > 380 {
            Color32::BLACK
        } else {
            Color32::WHITE
        }
    } else {
        Color32::from_gray(170)
    };
    painter.text(
        r.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(11.0),
        txt,
    );
    resp
}

/// Long fader de console avec son échelle en dB. Même course que le petit bouton de volume de
/// la grille : silence, puis −40 à +6 dB. Double-clic = 0 dB, molette = ±1 dB.
fn fader(
    ui: &mut egui::Ui,
    rect: Rect,
    gain: &mut f32,
    max_gain: f32,
    dimmed: bool,
    wheel_acc: &mut f32,
) -> egui::Response {
    let resp = ui.allocate_rect(rect, Sense::click_and_drag());
    let cap_h = 30.0;
    let top = rect.top() + cap_h * 0.5;
    let bottom = rect.bottom() - cap_h * 0.5;
    let travel = (bottom - top).max(1.0);
    let mut pos = track_vol_pos(*gain);
    if resp.double_clicked() {
        *gain = 1.0;
    } else if resp.dragged() {
        let fine = if ui.input(|i| i.modifiers.shift) {
            0.2
        } else {
            1.0
        };
        let dy = resp.drag_delta().y;
        if dy != 0.0 {
            pos = (pos - dy / travel * fine).clamp(0.0, 1.0);
            *gain = track_vol_gain(pos).min(max_gain);
        }
    }
    if resp.hovered() {
        let dy = ui.input(|i| i.smooth_scroll_delta.y + i.smooth_scroll_delta.x);
        if dy != 0.0 {
            ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
            *wheel_acc += dy;
            let steps = (*wheel_acc / 24.0).trunc();
            if steps != 0.0 {
                *wheel_acc -= steps * 24.0;
                let db = if *gain <= 1e-4 {
                    skin::TRACK_VOL_MIN_DB - 1.0
                } else {
                    20.0 * gain.log10()
                };
                let db = (db + steps).min(skin::TRACK_VOL_MAX_DB);
                *gain = if db < skin::TRACK_VOL_MIN_DB {
                    0.0
                } else {
                    10f32.powf(db / 20.0).min(max_gain)
                };
            }
        }
    }
    let painter = ui.painter_at(rect.expand(2.0));
    let slot_x = rect.right() - 12.0;
    // Échelle à gauche de la fente.
    for (db, label) in FADER_MARKS {
        let p = db.map_or(0.0, |d| track_vol_pos(10f32.powf(d / 20.0)));
        let y = bottom - p * travel;
        let c = if db == Some(0.0) {
            Color32::from_gray(235)
        } else {
            Color32::from_gray(150)
        };
        painter.line_segment(
            [Pos2::new(slot_x - 16.0, y), Pos2::new(slot_x - 12.0, y)],
            Stroke::new(1.0, c),
        );
        painter.text(
            Pos2::new(slot_x - 18.0, y),
            Align2::RIGHT_CENTER,
            label,
            FontId::proportional(9.0),
            c,
        );
    }
    // Fente.
    let slot = Rect::from_min_max(
        Pos2::new(slot_x - 2.0, top - 4.0),
        Pos2::new(slot_x + 2.0, bottom + 4.0),
    );
    painter.rect_filled(slot, CornerRadius::same(2), Color32::from_rgb(8, 8, 8));
    // Capuchon : gris clair avec un trait blanc, comme les faders de console.
    let y = bottom - track_vol_pos(*gain) * travel;
    let cap = Rect::from_center_size(Pos2::new(slot_x, y), Vec2::new(22.0, cap_h));
    let hot = resp.hovered() || resp.dragged();
    painter.rect_filled(
        cap.translate(Vec2::new(1.0, 2.5)),
        CornerRadius::same(3),
        Color32::from_black_alpha(170),
    );
    let (base, ridge) = if dimmed {
        (Color32::from_gray(90), Color32::from_gray(120))
    } else if hot {
        (Color32::from_gray(205), Color32::from_gray(235))
    } else {
        (Color32::from_gray(180), Color32::from_gray(215))
    };
    painter.rect_filled(cap, CornerRadius::same(3), base);
    for k in [-9.0, -5.0, 5.0, 9.0] {
        painter.line_segment(
            [
                Pos2::new(cap.left() + 2.0, y + k),
                Pos2::new(cap.right() - 2.0, y + k),
            ],
            Stroke::new(1.0, ridge),
        );
    }
    let line = if *gain > 1.0 + 1e-3 && !dimmed {
        Color32::from_rgb(230, 60, 45)
    } else {
        Color32::WHITE
    };
    painter.line_segment(
        [
            Pos2::new(cap.left() + 1.0, y),
            Pos2::new(cap.right() - 1.0, y),
        ],
        Stroke::new(2.0, line),
    );
    resp
}

/// Grande touche carrée à pictogramme (TABLE DE MIXAGE, SAMPLE), dans la colonne à gauche
/// des pads. `icon` dessine le pictogramme dans la face de la touche.
fn big_key(
    ui: &mut egui::Ui,
    skin: Skin,
    label: &str,
    icon: impl FnOnce(&egui::Painter, Rect),
) -> egui::Response {
    let p = skin.palette();
    let size = Vec2::new(KEY_W, 87.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter_at(rect.expand(2.0));
    let pressed = resp.is_pointer_button_down_on();
    let key = Rect::from_min_size(rect.min + Vec2::new(0.0, 4.0), Vec2::new(size.x, 58.0));
    let paper = skin.is_paper();
    let shadow = if pressed { 1.0 } else { 4.0 };
    if !paper {
        painter.rect_filled(
            key.translate(Vec2::new(0.0, shadow)),
            CornerRadius::same(6),
            Color32::from_black_alpha(150),
        );
    }
    let face = if paper {
        key
    } else {
        key.translate(Vec2::new(0.0, if pressed { 3.0 } else { 0.0 }))
    };
    let fill = match (paper, resp.hovered() || pressed) {
        (true, true) => p.widget_hover,
        (true, false) => Color32::from_rgb(40, 42, 45),
        (false, true) => Color32::from_rgb(56, 58, 62),
        (false, false) => Color32::from_rgb(40, 42, 45),
    };
    painter.rect_filled(face, CornerRadius::same(p.radius), fill);
    if paper {
        painter.rect_stroke(face, 0.0, Stroke::new(1.5, p.ink), egui::StrokeKind::Inside);
    }
    icon(&painter, face);
    painter.text(
        Pos2::new(rect.center().x, rect.bottom() - 10.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(10.5),
        p.text,
    );
    resp
}

/// Largeur des grandes touches à côté des pads (TABLE DE MIXAGE, SAMPLE, AUTOTUNE, HARMONISER).
pub(super) const KEY_W: f32 = skin::KEY_SIZE.x + 20.0;

/// Touche « AUTOTUNE » : une courbe de voix qui ondule puis se pose en marches (notes justes).
pub(super) fn autotune_key(ui: &mut egui::Ui, skin: Skin) -> egui::Response {
    let accent = skin.palette().accent;
    big_key(ui, skin, "AUTOTUNE", |painter, face| {
        let (l, r) = (face.left() + 10.0, face.right() - 10.0);
        let (t, b) = (face.top() + 12.0, face.bottom() - 12.0);
        // Lignes des notes.
        for k in 0..3 {
            let y = b - k as f32 * (b - t) / 2.0;
            painter.line_segment(
                [Pos2::new(l, y), Pos2::new(r, y)],
                Stroke::new(1.0, Color32::from_gray(80)),
            );
        }
        // Première moitié : voix qui ondule ; seconde : marches calées sur les notes.
        let mid = (l + r) / 2.0;
        let n = 24;
        let mut prev = None;
        for i in 0..=n {
            let x = l + (mid - l) * i as f32 / n as f32;
            let y = (t + b) / 2.0 + 6.0 * (i as f32 * 0.8).sin();
            let p = Pos2::new(x, y);
            if let Some(q) = prev {
                painter.line_segment([q, p], Stroke::new(1.5, Color32::from_gray(170)));
            }
            prev = Some(p);
        }
        let steps = [(t + b) / 2.0, t, b, (t + b) / 2.0];
        let w = (r - mid) / steps.len() as f32;
        for (k, y) in steps.iter().enumerate() {
            let x0 = mid + k as f32 * w;
            painter.line_segment(
                [Pos2::new(x0, *y), Pos2::new(x0 + w, *y)],
                Stroke::new(2.2, accent),
            );
            if k + 1 < steps.len() {
                painter.line_segment(
                    [Pos2::new(x0 + w, *y), Pos2::new(x0 + w, steps[k + 1])],
                    Stroke::new(1.2, accent),
                );
            }
        }
    })
}

/// Touche « HARMONISER » : deux ondes décalées qui se rejoignent.
pub(super) fn harmonie_key(ui: &mut egui::Ui, skin: Skin) -> egui::Response {
    let accent = skin.palette().accent;
    big_key(ui, skin, "HARMONISER", |painter, face| {
        let (l, r) = (face.left() + 10.0, face.right() - 10.0);
        let n = 48;
        for (side, colour) in [(-1.0f32, Color32::from_gray(190)), (1.0, accent)] {
            let points: Vec<Pos2> = (0..=n)
                .map(|i| {
                    let t = i as f32 / n as f32;
                    // Écart et déphasage fondent vers la droite.
                    let gap = (1.0 - t * 1.4).max(0.0);
                    let y = face.center().y
                        + side * (3.0 + 10.0 * gap)
                        + 6.0 * (t * 22.0 + side * 1.6 * gap).sin();
                    Pos2::new(l + (r - l) * t, y)
                })
                .collect();
            painter.add(egui::Shape::line(points, Stroke::new(1.8, colour)));
        }
    })
}

/// Touche « TABLE DE MIXAGE » : trois petits faders.
pub(super) fn mixer_key(ui: &mut egui::Ui, skin: Skin) -> egui::Response {
    big_key(ui, skin, "TABLE DE MIXAGE", |painter, face| {
        for (k, h) in [0.35f32, 0.7, 0.5].iter().enumerate() {
            let x = face.left() + face.width() * (0.3 + 0.2 * k as f32);
            let (t, b) = (face.top() + 10.0, face.bottom() - 10.0);
            painter.line_segment(
                [Pos2::new(x, t), Pos2::new(x, b)],
                Stroke::new(2.0, Color32::from_gray(15)),
            );
            let y = b - h * (b - t);
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(x, y), Vec2::new(12.0, 7.0)),
                CornerRadius::same(1),
                Color32::from_gray(210),
            );
            painter.line_segment(
                [Pos2::new(x - 5.0, y), Pos2::new(x + 5.0, y)],
                Stroke::new(1.0, Color32::from_rgb(255, 150, 40)),
            );
        }
    })
}

/// Touche « SAMPLE » : une forme d'onde de coup de batterie (attaque puis chute).
pub(super) fn sample_key(ui: &mut egui::Ui, skin: Skin) -> egui::Response {
    let accent = skin.palette().accent;
    big_key(ui, skin, "SAMPLE", |painter, face| {
        let (l, r) = (face.left() + 10.0, face.right() - 10.0);
        let mid = face.center().y;
        let h = face.height() / 2.0 - 9.0;
        painter.line_segment(
            [Pos2::new(l, mid), Pos2::new(r, mid)],
            Stroke::new(1.0, Color32::from_gray(150)),
        );
        let n = ((r - l) / 2.0) as usize;
        for i in 0..n {
            let t = i as f32 / n as f32;
            // Deux coups qui retombent, avec un peu d'irrégularité.
            let local = (t * 2.0).fract();
            let a = h * (-local * 4.0).exp() * (0.55 + 0.45 * ((i * 7 % 5) as f32 / 4.0));
            let x = l + i as f32 * 2.0;
            painter.line_segment(
                [Pos2::new(x, mid - a), Pos2::new(x, mid + a)],
                Stroke::new(1.2, accent),
            );
        }
    })
}

impl App {
    /// Lit les vu-mètres du moteur (à chaque image, même écran fermé, pour qu'ils restent à jour).
    pub(super) fn poll_meters(&mut self, ctx: &egui::Context) {
        let moving = self.meter_state.update(&self.meters);
        if self.mixer_open && (moving || self.playing) {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
    }

    /// L'écran de la table de mixage, à la place du séquenceur et des pads.
    pub(super) fn mixer_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui
                .add_sized([150.0, 30.0], egui::Button::new("◀ Séquenceur"))
                .on_hover_text("Revenir au séquenceur et aux pads (Échap)")
                .clicked()
            {
                self.mixer_open = false;
            }
            ui.add_space(8.0);
            ui.heading("TABLE DE MIXAGE");
            ui.add_space(16.0);
            self.transport_keys(ui);
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.weak("Glisser un bouton ou un fader vers le haut, molette pour régler fin.");
                ui.weak("Double-clic : retour à la valeur normale (0 dB, centre).");
                ui.weak("Clic sur un nom : choisit le pad (page Sample).");
            });
        });
        ui.add_space(6.0);
        let h = (ui.available_height() - 4.0).max(470.0);
        let rows = self.visible_rows.min(NUM_PADS);
        let strips_w = (ui.available_width() - MASTER_W - 12.0).max(STRIP_W);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            egui::ScrollArea::horizontal()
                .id_salt("mixer-strips")
                .max_width(strips_w)
                .auto_shrink([true, true])
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for pad in 0..rows {
                            self.channel_strip(ui, pad, h);
                        }
                    });
                });
            ui.add_space(10.0);
            self.master_strip(ui, h);
        });
    }

    fn channel_strip(&mut self, ui: &mut egui::Ui, pad: usize, h: f32) {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(STRIP_W, h), Sense::hover());
        let empty = self.pads[pad].full.is_none();
        let silenced = self.silenced(pad);
        let selected = self.selected == pad;
        let painter = ui.painter_at(rect.expand(1.0));
        // Panneau de la tranche, gris console.
        painter.rect_filled(rect, CornerRadius::same(4), Color32::from_rgb(58, 60, 64));
        painter.rect_stroke(
            rect,
            CornerRadius::same(4),
            if selected {
                Stroke::new(2.0, Color32::from_rgb(255, 150, 40))
            } else {
                Stroke::new(1.0, Color32::from_rgb(30, 30, 32))
            },
            egui::StrokeKind::Inside,
        );
        let label_c = Color32::from_gray(200);
        let dim_c = Color32::from_gray(140);
        let cx = rect.center().x;
        let mut y = rect.top() + 4.0;

        // Numéro de piste sur une bande de couleur.
        let tag = self.pads[pad].tag.unwrap_or(Color32::from_rgb(90, 94, 100));
        let head = Rect::from_min_size(
            Pos2::new(rect.left() + 4.0, y),
            Vec2::new(STRIP_W - 8.0, 18.0),
        );
        painter.rect_filled(head, CornerRadius::same(2), tag);
        painter.text(
            head.center(),
            Align2::CENTER_CENTER,
            format!("{}", pad + 1),
            FontId::proportional(12.0),
            Color32::WHITE,
        );
        y += 24.0;

        let mut p = self.pads[pad].params;
        let col = [cx - 21.0, cx + 21.0];
        let ks = 34.0;

        // Égaliseur : bouton EQ (actif) puis 4 boutons de couleur.
        let eq_btn = Rect::from_center_size(Pos2::new(cx, y + 8.0), Vec2::new(40.0, 16.0));
        if lamp_button(ui, eq_btn, "EQ", p.eq.on, Color32::from_rgb(60, 200, 90))
            .on_hover_text(
                "Égaliseur actif (même réglage que la section Égaliseur de l'inspecteur)",
            )
            .clicked()
        {
            p.eq.on = !p.eq.on;
        }
        y += 20.0;
        let eq_dim = !p.eq.on || empty;
        for row in 0..2 {
            for c in 0..2 {
                let (band, short, long, colour) = EQ_KNOBS[row * 2 + c];
                caption(&painter, Pos2::new(col[c], y + 5.0), short, label_c);
                let kr =
                    Rect::from_center_size(Pos2::new(col[c], y + 12.0 + ks * 0.5), Vec2::splat(ks));
                let g = &mut p.eq.bands[band].gain_db;
                let resp = knob(
                    ui,
                    kr,
                    g,
                    (-EQ_MAX_DB, EQ_MAX_DB),
                    0.0,
                    colour,
                    true,
                    eq_dim,
                    &mut self.mixer_wheel_acc,
                );
                let txt = format!("{long} : {:+.1} dB", p.eq.bands[band].gain_db).replace('-', "−");
                resp.on_hover_text(txt);
            }
            y += 12.0 + ks + 2.0;
        }
        separator(&painter, rect, y);
        y += 4.0;

        // Envois vers les effets.
        let aux = [
            (
                "RÉVERB",
                "Envoi réverbération",
                Color32::from_rgb(200, 200, 205),
            ),
            ("DELAY", "Envoi delay", Color32::from_rgb(200, 200, 205)),
        ];
        for (c, (short, long, colour)) in aux.into_iter().enumerate() {
            caption(&painter, Pos2::new(col[c], y + 5.0), short, label_c);
            let kr =
                Rect::from_center_size(Pos2::new(col[c], y + 12.0 + ks * 0.5), Vec2::splat(ks));
            let v = if c == 0 {
                &mut p.reverb_send
            } else {
                &mut p.delay_send
            };
            let resp = knob(
                ui,
                kr,
                v,
                (0.0, 1.0),
                0.0,
                colour,
                false,
                empty,
                &mut self.mixer_wheel_acc,
            );
            let val = if c == 0 { p.reverb_send } else { p.delay_send };
            resp.on_hover_text(format!("{long} : {:.0} %", val * 100.0));
        }
        y += 12.0 + ks + 2.0;
        separator(&painter, rect, y);
        y += 4.0;

        // Panoramique.
        caption(&painter, Pos2::new(cx, y + 5.0), "PAN", label_c);
        let kr = Rect::from_center_size(Pos2::new(cx, y + 12.0 + ks * 0.5), Vec2::splat(ks));
        let resp = knob(
            ui,
            kr,
            &mut p.pan,
            (-1.0, 1.0),
            0.0,
            Color32::from_rgb(70, 72, 78),
            true,
            empty,
            &mut self.mixer_wheel_acc,
        );
        resp.on_hover_text(format!("Panoramique : {}", pan_label(p.pan)));
        caption(
            &painter,
            Pos2::new(kr.left() - 3.0, kr.bottom() - 2.0),
            "G",
            dim_c,
        );
        caption(
            &painter,
            Pos2::new(kr.right() + 3.0, kr.bottom() - 2.0),
            "D",
            dim_c,
        );
        y += 12.0 + ks + 6.0;

        // Mute / Solo.
        let muted = self.pads[pad].muted;
        let solo = self.pads[pad].solo;
        let mr = Rect::from_center_size(Pos2::new(col[0], y + 10.0), Vec2::new(32.0, 20.0));
        let sr = Rect::from_center_size(Pos2::new(col[1], y + 10.0), Vec2::new(32.0, 20.0));
        let mut mutes_changed = false;
        if lamp_button(ui, mr, "M", muted, Color32::from_rgb(200, 45, 40))
            .on_hover_text("Mute : couper cette piste")
            .clicked()
        {
            self.pads[pad].muted = !muted;
            mutes_changed = true;
        }
        if lamp_button(ui, sr, "S", solo, Color32::from_rgb(245, 200, 40))
            .on_hover_text("Solo : n'entendre que les pistes en solo")
            .clicked()
        {
            self.pads[pad].solo = !solo;
            mutes_changed = true;
        }
        y += 26.0;

        // Valeur du fader en dB, puis le fader et son vu-mètre.
        let name_h = 26.0;
        caption(
            &painter,
            Pos2::new(cx, y + 6.0),
            &track_vol_label(p.volume),
            Color32::from_gray(230),
        );
        y += 14.0;
        let fader_rect = Rect::from_min_max(
            Pos2::new(rect.left() + 4.0, y),
            Pos2::new(rect.right() - 22.0, rect.bottom() - name_h - 8.0),
        );
        let resp = fader(
            ui,
            fader_rect,
            &mut p.volume,
            2.0,
            silenced || empty,
            &mut self.mixer_wheel_acc,
        );
        resp.on_hover_text(format!(
            "Volume de la piste : {} (double-clic : 0 dB)",
            track_vol_label(p.volume)
        ));
        let meter_rect = Rect::from_min_max(
            Pos2::new(rect.right() - 16.0, fader_rect.top() + 6.0),
            Pos2::new(rect.right() - 7.0, fader_rect.bottom() - 6.0),
        );
        draw_meter(
            &painter,
            meter_rect,
            self.meter_state.level[pad],
            self.meter_state.hold[pad].0,
        );

        // Bande de nom (comme le ruban où l'on écrit au feutre sur les consoles).
        let name_rect = Rect::from_min_max(
            Pos2::new(rect.left() + 4.0, rect.bottom() - name_h - 4.0),
            Pos2::new(rect.right() - 4.0, rect.bottom() - 4.0),
        );
        let nresp = ui.allocate_rect(name_rect, Sense::click());
        painter.rect_filled(
            name_rect,
            CornerRadius::same(2),
            Color32::from_rgb(236, 230, 208),
        );
        let name = if empty {
            "(vide)".to_string()
        } else {
            self.pads[pad].name.clone()
        };
        let shown = ellipsize(&name, 11);
        painter.text(
            name_rect.center(),
            Align2::CENTER_CENTER,
            shown,
            FontId::proportional(11.0),
            Color32::from_rgb(25, 25, 60),
        );
        if nresp
            .on_hover_text(format!(
                "Pad {} : {name}. Cliquer pour le choisir.",
                pad + 1
            ))
            .clicked()
        {
            self.selected = pad;
        }

        if mutes_changed {
            self.push_mutes();
        }
        if p != self.pads[pad].params {
            self.pads[pad].params = p;
            self.apply_params(pad);
        }
    }

    fn master_strip(&mut self, ui: &mut egui::Ui, h: f32) {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(MASTER_W, h), Sense::hover());
        let painter = ui.painter_at(rect.expand(1.0));
        painter.rect_filled(rect, CornerRadius::same(4), Color32::from_rgb(44, 46, 50));
        painter.rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.0, Color32::from_rgb(20, 20, 22)),
            egui::StrokeKind::Inside,
        );
        let label_c = Color32::from_gray(200);
        let cx = rect.center().x;
        let mut y = rect.top() + 4.0;
        let head = Rect::from_min_size(
            Pos2::new(rect.left() + 4.0, y),
            Vec2::new(MASTER_W - 8.0, 18.0),
        );
        painter.rect_filled(head, CornerRadius::same(2), Color32::from_rgb(170, 40, 36));
        painter.text(
            head.center(),
            Align2::CENTER_CENTER,
            "MASTER",
            FontId::proportional(12.0),
            Color32::WHITE,
        );
        y += 26.0;

        let mut fx = self.fx;
        caption(&painter, Pos2::new(cx, y + 4.0), "RETOURS EFFETS", label_c);
        y += 12.0;
        let ks = 38.0;
        let col = [cx - 28.0, cx + 28.0];
        for c in 0..2 {
            let (short, long) = if c == 0 {
                ("RÉVERB", "Retour réverbération")
            } else {
                ("DELAY", "Retour delay")
            };
            caption(&painter, Pos2::new(col[c], y + 5.0), short, label_c);
            let kr =
                Rect::from_center_size(Pos2::new(col[c], y + 12.0 + ks * 0.5), Vec2::splat(ks));
            let v = if c == 0 {
                &mut fx.reverb_level
            } else {
                &mut fx.delay_level
            };
            let default = if c == 0 { 0.8 } else { 0.6 };
            let resp = knob(
                ui,
                kr,
                v,
                (0.0, 1.0),
                default,
                Color32::from_rgb(200, 200, 205),
                false,
                false,
                &mut self.mixer_wheel_acc,
            );
            let val = if c == 0 {
                fx.reverb_level
            } else {
                fx.delay_level
            };
            resp.on_hover_text(format!(
                "{long} : {:.0} % (inspecteur › Effets pour la taille, les répétitions…)",
                val * 100.0
            ));
        }
        y += 12.0 + ks + 6.0;
        separator(&painter, rect, y);
        y += 8.0;

        caption(
            &painter,
            Pos2::new(cx, y + 6.0),
            &track_vol_label(fx.master),
            Color32::from_gray(230),
        );
        y += 14.0;
        let name_h = 26.0;
        let bottom = rect.bottom() - name_h - 8.0;
        let fader_rect = Rect::from_min_max(
            Pos2::new(rect.left() + 10.0, y),
            Pos2::new(rect.left() + 70.0, bottom),
        );
        let resp = fader(
            ui,
            fader_rect,
            &mut fx.master,
            2.0,
            false,
            &mut self.mixer_wheel_acc,
        );
        resp.on_hover_text(format!(
            "Volume général : {} (double-clic : 0 dB)",
            track_vol_label(fx.master)
        ));
        for (k, label) in ["G", "D"].into_iter().enumerate() {
            let x0 = rect.left() + 80.0 + k as f32 * 20.0;
            let mr =
                Rect::from_min_max(Pos2::new(x0, y + 6.0), Pos2::new(x0 + 14.0, bottom - 14.0));
            let i = NUM_PADS + k;
            draw_meter(
                &painter,
                mr,
                self.meter_state.level[i],
                self.meter_state.hold[i].0,
            );
            caption(
                &painter,
                Pos2::new(mr.center().x, bottom - 6.0),
                label,
                label_c,
            );
        }
        // Échelle du vu-mètre master.
        for db in [6.0f32, 0.0, -6.0, -12.0, -24.0, -36.0] {
            let f = (db - METER_MIN_DB) / (METER_MAX_DB - METER_MIN_DB);
            let mr_top = y + 8.0;
            let mr_bot = bottom - 16.0;
            let yy = mr_bot - f * (mr_bot - mr_top);
            painter.text(
                Pos2::new(rect.right() - 6.0, yy),
                Align2::RIGHT_CENTER,
                format!("{}", db as i32).replace('-', "−"),
                FontId::proportional(8.5),
                Color32::from_gray(150),
            );
        }
        let clip = self.meter_state.hold[NUM_PADS]
            .0
            .max(self.meter_state.hold[NUM_PADS + 1].0)
            > 1.0;
        let name_rect = Rect::from_min_max(
            Pos2::new(rect.left() + 4.0, rect.bottom() - name_h - 4.0),
            Pos2::new(rect.right() - 4.0, rect.bottom() - 4.0),
        );
        painter.rect_filled(
            name_rect,
            CornerRadius::same(2),
            if clip {
                Color32::from_rgb(220, 50, 40)
            } else {
                Color32::from_rgb(236, 230, 208)
            },
        );
        painter.text(
            name_rect.center(),
            Align2::CENTER_CENTER,
            if clip { "SATURE !" } else { "STÉRÉO" },
            FontId::proportional(11.0),
            if clip {
                Color32::WHITE
            } else {
                Color32::from_rgb(25, 25, 60)
            },
        );
        if fx != self.fx {
            self.fx = fx;
            self.ctrl.send(Command::SetFx(fx));
        }
    }
}

fn separator(painter: &egui::Painter, rect: Rect, y: f32) {
    painter.line_segment(
        [
            Pos2::new(rect.left() + 6.0, y),
            Pos2::new(rect.right() - 6.0, y),
        ],
        Stroke::new(1.0, Color32::from_rgb(34, 34, 36)),
    );
}

pub(super) fn pan_label(v: f32) -> String {
    if v.abs() < 0.01 {
        "centre".into()
    } else if v < 0.0 {
        format!("G {:.0}", -v * 100.0)
    } else {
        format!("D {:.0}", v * 100.0)
    }
}

fn ellipsize(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max - 1).collect();
        t.push('…');
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;

    #[test]
    fn meters_take_engine_peaks_then_fall_back() {
        let engine: [AtomicU32; METERS] = std::array::from_fn(|_| AtomicU32::new(0));
        let mut m = Meters::default();
        engine[2].store(0.5f32.to_bits(), Ordering::Relaxed);
        assert!(m.update(&engine));
        assert!((m.level[2] - 0.5).abs() < 1e-6);
        assert_eq!(m.level[0], 0.0);
        // Lu et remis à zéro côté moteur.
        assert_eq!(engine[2].load(Ordering::Relaxed), 0);
        m.last -= Duration::from_millis(200);
        m.update(&engine);
        assert!(m.level[2] < 0.5 && m.level[2] > 0.2);
        // La crête reste affichée un moment.
        assert!((m.hold[2].0 - 0.5).abs() < 1e-6);
    }

    #[test]
    fn meter_scale() {
        assert_eq!(meter_frac(0.0), 0.0);
        assert!((meter_frac(1.0) - 48.0 / 54.0).abs() < 1e-4);
        assert_eq!(meter_frac(4.0), 1.0);
    }

    #[test]
    fn names_are_shortened() {
        assert_eq!(ellipsize("Caisse claire", 11), "Caisse cla…");
        assert_eq!(ellipsize("Kick", 11), "Kick");
    }
}
