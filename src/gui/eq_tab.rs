//! Onglet « 📈 Égaliseur » : égaliseur 4 bandes du pad sélectionné, avec la courbe de réponse
//! dessinée par-dessus le spectre du son. On règle en tirant les points de la courbe ou avec
//! les curseurs en dessous.

use std::f32::consts::PI;

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke};

use super::App;
use crate::engine::PadParams;
use crate::fx::{EqParams, EqShape, EQ_BANDS, EQ_BAND_INFO, EQ_MAX_DB};

/// Bornes de la courbe : fréquences (Hz) et gain (dB) affichés.
const F_MIN: f32 = 20.0;
const F_MAX: f32 = 20_000.0;
const DB_RANGE: f32 = 18.0;
/// Nombre de points du spectre du son.
const SPECTRUM_POINTS: usize = 120;

/// Couleur de chaque bande (point sur la courbe, nom au-dessus de ses curseurs).
pub(super) fn band_colour(i: usize) -> Color32 {
    [
        Color32::from_rgb(230, 90, 80),
        Color32::from_rgb(240, 170, 60),
        Color32::from_rgb(90, 200, 120),
        Color32::from_rgb(90, 160, 240),
    ][i % EQ_BANDS]
}

/// Spectre du son mis en cache : la clé dit à quel son et à quelle zone il correspond.
#[derive(Default)]
pub(super) struct SpectrumCache {
    key: Option<(usize, usize, usize, usize)>,
    /// Niveau en dB (0 = le plus fort) à chaque fréquence de `spectrum_freq`.
    db: Vec<f32>,
}

fn spectrum_freq(i: usize) -> f32 {
    F_MIN * (F_MAX / F_MIN).powf(i as f32 / (SPECTRUM_POINTS - 1) as f32)
}

/// Spectre moyen de `data` (jusqu'à 8 fenêtres de Hann de 4096 échantillons réparties sur
/// le son), mesuré par l'algorithme de Goertzel aux fréquences de `spectrum_freq`.
pub(super) fn spectrum(data: &[f32], sample_rate: u32) -> Vec<f32> {
    const WIN: usize = 4096;
    if data.len() < 64 {
        return vec![-120.0; SPECTRUM_POINTS];
    }
    let win = WIN.min(data.len());
    let count = (data.len() / win).clamp(1, 8);
    let stride = if count > 1 {
        (data.len() - win) / (count - 1)
    } else {
        0
    };
    let hann: Vec<f32> = (0..win)
        .map(|n| 0.5 - 0.5 * (2.0 * PI * n as f32 / (win - 1) as f32).cos())
        .collect();
    let mut power = vec![0.0f64; SPECTRUM_POINTS];
    for w in 0..count {
        let chunk = &data[w * stride..w * stride + win];
        for (i, p) in power.iter_mut().enumerate() {
            let f = spectrum_freq(i);
            if f >= sample_rate as f32 * 0.5 {
                continue;
            }
            let coeff = 2.0 * (2.0 * PI * f / sample_rate as f32).cos();
            let (mut s1, mut s2) = (0.0f32, 0.0f32);
            for (x, h) in chunk.iter().zip(&hann) {
                let s = x * h + coeff * s1 - s2;
                s2 = s1;
                s1 = s;
            }
            *p += (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0) as f64;
        }
    }
    let db: Vec<f32> = power
        .iter()
        .map(|p| 10.0 * (p / count as f64).max(1e-12).log10() as f32)
        .collect();
    let top = db.iter().cloned().fold(f32::MIN, f32::max);
    db.into_iter().map(|d| d - top).collect()
}

/// Préréglages proposés : nom, aide, et (gain dB, fréquence Hz, largeur) de chaque bande.
/// (gain dB, fréquence Hz, largeur) de chaque bande d'un préréglage.
type PresetBands = [(f32, f32, f32); EQ_BANDS];

const PRESETS: [(&str, &str, PresetBands); 5] = [
    (
        "À plat",
        "Aucune correction",
        [
            (0.0, 100.0, 1.0),
            (0.0, 400.0, 1.0),
            (0.0, 2_500.0, 1.0),
            (0.0, 8_000.0, 1.0),
        ],
    ),
    (
        "Plus de punch",
        "Graves renforcés, bas-médiums un peu creusés : kick et caisse claire qui tapent",
        [
            (5.0, 80.0, 1.0),
            (-3.0, 350.0, 1.2),
            (2.0, 3_000.0, 1.0),
            (0.0, 8_000.0, 1.0),
        ],
    ),
    (
        "Moins boueux",
        "Retire l'excès de bas-médiums qui rend le son brouillon",
        [
            (0.0, 100.0, 1.0),
            (-6.0, 300.0, 1.4),
            (0.0, 2_500.0, 1.0),
            (1.5, 9_000.0, 1.0),
        ],
    ),
    (
        "Plus brillant",
        "Fait ressortir les aigus (charleston, souffle, air)",
        [
            (0.0, 100.0, 1.0),
            (0.0, 400.0, 1.0),
            (2.0, 4_000.0, 0.8),
            (6.0, 8_000.0, 1.0),
        ],
    ),
    (
        "Radio / téléphone",
        "Coupe graves et aigus, pousse les médiums : son étroit de vieux poste",
        [
            (-15.0, 300.0, 1.0),
            (3.0, 800.0, 0.8),
            (6.0, 1_800.0, 1.0),
            (-15.0, 3_500.0, 1.0),
        ],
    ),
];

fn x_of(f: f32, r: Rect) -> f32 {
    r.left() + r.width() * (f / F_MIN).ln() / (F_MAX / F_MIN).ln()
}

fn f_of(x: f32, r: Rect) -> f32 {
    F_MIN * (F_MAX / F_MIN).powf(((x - r.left()) / r.width()).clamp(0.0, 1.0))
}

fn y_of(db: f32, r: Rect) -> f32 {
    r.center().y - db.clamp(-DB_RANGE, DB_RANGE) / DB_RANGE * r.height() * 0.5
}

fn db_of(y: f32, r: Rect) -> f32 {
    (r.center().y - y) / (r.height() * 0.5) * DB_RANGE
}

fn hz_label(f: f32) -> String {
    if f >= 1000.0 {
        let k = f / 1000.0;
        if k >= 10.0 || (k - k.round()).abs() < 0.05 {
            format!("{k:.0} kHz")
        } else {
            format!("{k:.1} kHz")
        }
    } else {
        format!("{f:.0} Hz")
    }
}

impl App {
    pub(super) fn eq_tab(&mut self, ui: &mut egui::Ui) {
        let pad = self.selected;
        let mut p: PadParams = self.pads[pad].params;

        // Dans l'inspecteur (étroit) : courbe sur toute la largeur, puis un curseur de gain par
        // bande. La fréquence se règle en tirant les points, la largeur à la molette.
        let compact = ui.available_width() < 640.0;
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut p.eq.on, "Égaliseur actif")
                .on_hover_text("Décochez pour écouter le son sans égaliseur (avant / après)");
            if ui
                .button("⟲ Remettre à plat")
                .on_hover_text("Toutes les bandes à 0 dB")
                .clicked()
            {
                p.eq.reset();
            }
            let mut apply = |bands: &[(f32, f32, f32)]| {
                for (b, (g, f, q)) in p.eq.bands.iter_mut().zip(bands) {
                    b.gain_db = *g;
                    b.freq_hz = *f;
                    b.q = *q;
                }
                p.eq.on = true;
            };
            if compact {
                ui.menu_button("Préréglage ▾", |ui| {
                    for (name, tip, bands) in PRESETS {
                        if ui.button(name).on_hover_text(tip).clicked() {
                            ui.close();
                            apply(&bands);
                        }
                    }
                });
            } else {
                ui.separator();
                ui.label("Préréglage :");
                for (name, tip, bands) in PRESETS {
                    if ui.button(name).on_hover_text(tip).clicked() {
                        apply(&bands);
                    }
                }
            }
        });
        ui.add_space(4.0);

        // Spectre du son du pad (zone DÉBUT–FIN), recalculé seulement si le son change.
        let key = self.pads[pad].full.as_ref().map(|s| {
            (
                pad,
                s.data.as_ptr() as usize,
                self.pads[pad].start,
                self.pads[pad].end,
            )
        });
        if self.eq_spectrum.key != key {
            self.eq_spectrum.db = match &self.pads[pad].full {
                Some(s) => {
                    let end = self.pads[pad].end.min(s.data.len());
                    let start = self.pads[pad].start.min(end);
                    spectrum(&s.data[start..end], self.sample_rate)
                }
                None => Vec::new(),
            };
            self.eq_spectrum.key = key;
        }

        let (graph_w, graph_h) = if compact {
            (ui.available_width(), 150.0)
        } else {
            (
                (ui.available_width() * 0.5).max(320.0),
                (ui.available_height() - 6.0).clamp(110.0, 560.0),
            )
        };
        let layout = if compact {
            egui::Layout::top_down(egui::Align::Min)
        } else {
            egui::Layout::left_to_right(egui::Align::Min)
        };
        ui.with_layout(layout, |ui| {
            let (resp, painter) =
                ui.allocate_painter(egui::vec2(graph_w, graph_h), Sense::click_and_drag());
            let r = resp.rect.shrink2(egui::vec2(4.0, 10.0));
            let visuals = ui.visuals().clone();
            painter.rect_filled(resp.rect, 4.0, visuals.extreme_bg_color);
            let grid = visuals.widgets.noninteractive.bg_stroke.color;
            let weak = visuals.weak_text_color();
            let font = egui::FontId::proportional(10.0);

            // Spectre du son, en gris, derrière la courbe (60 dB de dynamique sur toute la hauteur).
            if !self.eq_spectrum.db.is_empty() {
                let shade = Color32::from_gray(128).gamma_multiply(0.18);
                for (i, &d) in self.eq_spectrum.db.iter().enumerate() {
                    let f = spectrum_freq(i);
                    let level = d + p.eq.response_db(f, self.sample_rate);
                    let h = ((level + 60.0) / 60.0).clamp(0.0, 1.0) * r.height();
                    let x0 = x_of(f, r);
                    let x1 = x_of(spectrum_freq(i + 1), r);
                    painter.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(x0, r.bottom() - h),
                            Pos2::new(x1, r.bottom()),
                        ),
                        0.0,
                        shade,
                    );
                }
            }

            for f in [50.0, 100.0, 200.0, 500.0, 1e3, 2e3, 5e3, 1e4] {
                let x = x_of(f, r);
                painter.line_segment(
                    [Pos2::new(x, r.top()), Pos2::new(x, r.bottom())],
                    (1.0, grid),
                );
                painter.text(
                    Pos2::new(x + 2.0, r.bottom()),
                    egui::Align2::LEFT_BOTTOM,
                    hz_label(f),
                    font.clone(),
                    weak,
                );
            }
            for db in [-12.0, -6.0, 0.0, 6.0, 12.0] {
                let y = y_of(db, r);
                let stroke = if db == 0.0 { (1.5, weak) } else { (1.0, grid) };
                painter.line_segment([Pos2::new(r.left(), y), Pos2::new(r.right(), y)], stroke);
                painter.text(
                    Pos2::new(r.left() + 2.0, y - 1.0),
                    egui::Align2::LEFT_BOTTOM,
                    if db == 0.0 {
                        "0 dB".to_string()
                    } else {
                        format!("{db:+.0} dB")
                    },
                    font.clone(),
                    weak,
                );
            }

            // Courbe de réponse.
            let accent = if p.eq.on {
                visuals.selection.bg_fill
            } else {
                weak
            };
            let pts: Vec<Pos2> = (0..=240)
                .map(|i| {
                    let x = r.left() + r.width() * i as f32 / 240.0;
                    Pos2::new(x, y_of(p.eq.response_db(f_of(x, r), self.sample_rate), r))
                })
                .collect();
            painter.add(egui::Shape::line(pts, Stroke::new(2.5, accent)));

            // Points des bandes : tirer = fréquence + gain, molette = largeur, double clic = 0 dB.
            let id = resp.id;
            let dragging: Option<usize> = ui.data(|d| d.get_temp(id));
            let point = |i: usize, eq: &EqParams| {
                let b = &eq.bands[i];
                Pos2::new(x_of(b.freq_hz, r), y_of(b.gain_db, r))
            };
            let nearest = |pos: Pos2, eq: &EqParams| {
                (0..EQ_BANDS)
                    .map(|i| (i, point(i, eq).distance(pos)))
                    .filter(|(_, d)| *d < 16.0)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(i, _)| i)
            };
            let hover = resp.hover_pos().and_then(|pos| nearest(pos, &p.eq));
            if resp.drag_started() {
                if let Some(i) = resp
                    .interact_pointer_pos()
                    .and_then(|pos| nearest(pos, &p.eq))
                {
                    ui.data_mut(|d| d.insert_temp(id, i));
                }
            }
            if let (Some(i), Some(pos)) = (dragging, resp.interact_pointer_pos()) {
                if resp.dragged() {
                    let info = &EQ_BAND_INFO[i];
                    let b = &mut p.eq.bands[i];
                    b.freq_hz = f_of(pos.x, r).clamp(info.min_hz, info.max_hz);
                    b.gain_db = (db_of(pos.y, r) * 2.0).round() / 2.0;
                    b.gain_db = b.gain_db.clamp(-EQ_MAX_DB, EQ_MAX_DB);
                    p.eq.on = true;
                }
            }
            if resp.drag_stopped() {
                ui.data_mut(|d| d.remove::<usize>(id));
            }
            if resp.double_clicked() {
                if let Some(i) = hover {
                    p.eq.bands[i].gain_db = 0.0;
                }
            }
            if let Some(i) = hover {
                if EQ_BAND_INFO[i].shape == EqShape::Peak {
                    let scroll = ui.input(|inp| inp.smooth_scroll_delta.y);
                    if scroll != 0.0 {
                        let b = &mut p.eq.bands[i];
                        b.q = (b.q * (1.0 + scroll * 0.01)).clamp(0.3, 8.0);
                    }
                }
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            for (i, info) in EQ_BAND_INFO.iter().enumerate() {
                let c = band_colour(i);
                let c = if p.eq.on { c } else { c.gamma_multiply(0.4) };
                let pos = point(i, &p.eq);
                let active = hover == Some(i) || dragging == Some(i);
                painter.circle(
                    pos,
                    if active { 10.0 } else { 8.0 },
                    c,
                    Stroke::new(1.5, Color32::WHITE),
                );
                painter.text(
                    pos,
                    egui::Align2::CENTER_CENTER,
                    (i + 1).to_string(),
                    egui::FontId::proportional(11.0),
                    Color32::BLACK,
                );
                if active {
                    let b = &p.eq.bands[i];
                    painter.text(
                        pos + egui::vec2(0.0, -16.0),
                        egui::Align2::CENTER_BOTTOM,
                        format!(
                            "{} · {} · {:+.1} dB",
                            info.name,
                            hz_label(b.freq_hz),
                            b.gain_db
                        ),
                        egui::FontId::proportional(12.0),
                        visuals.strong_text_color(),
                    );
                }
            }
            resp.on_hover_text(
                "Tirez un point : gauche-droite = fréquence, haut-bas = gain. \
             Molette sur une cloche = largeur. Double clic = 0 dB.",
            );

            ui.add_space(8.0);
            if compact {
                egui::Grid::new("eq_bands_compact")
                    .num_columns(2)
                    .spacing([8.0, 5.0])
                    .show(ui, |ui| {
                        for (i, (info, b)) in EQ_BAND_INFO.iter().zip(&mut p.eq.bands).enumerate() {
                            ui.colored_label(band_colour(i), format!("● {}", info.name));
                            ui.add(
                                egui::Slider::new(&mut b.gain_db, -EQ_MAX_DB..=EQ_MAX_DB)
                                    .step_by(0.5)
                                    .custom_formatter(|v, _| format!("{v:+.1} dB")),
                            )
                            .on_hover_text(format!(
                                "Autour de {} : tirez le point {} sur la courbe pour changer la fréquence",
                                hz_label(b.freq_hz),
                                i + 1
                            ));
                            ui.end_row();
                        }
                    });
                return;
            }
            egui::Grid::new("eq_bands")
                .num_columns(5)
                .spacing([10.0, 5.0])
                .show(ui, |ui| {
                    ui.label("");
                    ui.weak("Gain");
                    ui.weak("Fréquence");
                    ui.weak("Largeur");
                    ui.label("");
                    ui.end_row();
                    for (i, (info, b)) in EQ_BAND_INFO.iter().zip(&mut p.eq.bands).enumerate() {
                        ui.horizontal(|ui| {
                            ui.colored_label(band_colour(i), format!("● {}", i + 1));
                            ui.strong(info.name);
                        });
                        ui.add(
                            egui::Slider::new(&mut b.gain_db, -EQ_MAX_DB..=EQ_MAX_DB)
                                .step_by(0.5)
                                .custom_formatter(|v, _| format!("{v:+.1} dB")),
                        );
                        ui.add(
                            egui::Slider::new(&mut b.freq_hz, info.min_hz..=info.max_hz)
                                .logarithmic(true)
                                .custom_formatter(|v, _| hz_label(v as f32)),
                        );
                        if info.shape == EqShape::Peak {
                            ui.add(
                                egui::Slider::new(&mut b.q, 0.3..=8.0)
                                    .logarithmic(true)
                                    .custom_formatter(|v, _| {
                                        if v < 0.7 {
                                            "large".into()
                                        } else if v > 3.0 {
                                            "étroite".into()
                                        } else {
                                            "moyenne".into()
                                        }
                                    }),
                            )
                            .on_hover_text(
                                "Zone touchée autour de la fréquence : large ou étroite",
                            );
                        } else {
                            ui.weak(if info.shape == EqShape::LowShelf {
                                "tout le bas"
                            } else {
                                "tout le haut"
                            });
                        }
                        if ui
                            .small_button("0")
                            .on_hover_text("Cette bande à 0 dB")
                            .clicked()
                        {
                            b.gain_db = 0.0;
                        }
                        ui.end_row();
                    }
                });
        });

        if p != self.pads[pad].params {
            self.pads[pad].params = p;
            self.apply_params(pad);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spectrum_peaks_at_the_sine_frequency() {
        let sr = 44_100;
        let data: Vec<f32> = (0..sr)
            .map(|n| (2.0 * PI * 1_000.0 * n as f32 / sr as f32).sin())
            .collect();
        let db = spectrum(&data, sr as u32);
        let best = (0..SPECTRUM_POINTS)
            .max_by(|a, b| db[*a].total_cmp(&db[*b]))
            .unwrap();
        let f = spectrum_freq(best);
        assert!((900.0..1_100.0).contains(&f), "{f}");
        assert!(db[0] < -40.0);
    }

    #[test]
    fn graph_mapping_round_trips() {
        let r = Rect::from_min_max(Pos2::new(10.0, 20.0), Pos2::new(810.0, 220.0));
        assert!((f_of(x_of(440.0, r), r) - 440.0).abs() < 0.5);
        assert!((db_of(y_of(-7.5, r), r) + 7.5).abs() < 1e-3);
    }
}
