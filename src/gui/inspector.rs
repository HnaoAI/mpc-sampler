//! Disposition « Studio » : une seule barre en haut (LCD, transport, vélocité, tempo, swing,
//! machine, menu Fichier, Aide) et, à droite, l'inspecteur du pad choisi : ses réglages rangés
//! en sections repliables (Son, Tempo du son, Enveloppe, Égaliseur, Filtre, Effets).

use eframe::egui::{self, Color32, CornerRadius};

use super::{fade_row, App};
use crate::engine::{normalize_gain_db, Command, GAIN_MAX_DB, NORMALIZE_TARGET_DB};
use crate::formats::ExportFormat;
use crate::fx::{DelayDivision, FilterType};
use crate::machine::Machine;
use crate::sequencer::{Pattern, Quantize};
use crate::skin::{self, Skin};

/// Couleur de la pastille d'un pad dans l'en-tête de l'inspecteur.
const PAD_SWATCH: Color32 = Color32::from_rgb(0xf0, 0x8a, 0x24);

fn db_label(gain: f32) -> String {
    if gain <= 1e-4 {
        "silence".into()
    } else {
        format!("{:+.1} dB", 20.0 * gain.log10())
    }
}

fn pan_label(v: f32) -> String {
    if v.abs() < 0.01 {
        "centre".into()
    } else if v < 0.0 {
        format!("G {:.0}", -v * 100.0)
    } else {
        format!("D {:.0}", v * 100.0)
    }
}

fn ms_label(v: f32) -> String {
    if v < 0.5 {
        "aucun".into()
    } else if v < 1000.0 {
        format!("{v:.0} ms")
    } else {
        format!("{:.2} s", v / 1000.0)
    }
}

/// Titre d'une section : son nom, puis un résumé discret de ses réglages (utile replié).
fn section_title(name: &str, summary: &str) -> egui::RichText {
    if summary.is_empty() {
        egui::RichText::new(name).strong()
    } else {
        egui::RichText::new(format!("{name}  ·  {summary}")).strong()
    }
}

impl App {
    /// Barre du haut : LCD, touches de transport, molette de vélocité, tempo / swing / machine,
    /// et à droite la version, le menu Fichier et l'Aide.
    pub(super) fn top_bar_ui(&mut self, ui: &mut egui::Ui) {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.add_space(12.0);
                        skin::lcd(ui, self.skin, &self.lcd_lines());
                    });
                    ui.add_space(6.0);
                    self.transport_keys(ui);
                    ui.add_space(4.0);
                    self.velocity_knob_ui(ui);
                    ui.add_space(4.0);
                    self.mixer_key_ui(ui);
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.add_space(6.0);
                        self.tempo_swing_ui(ui);
                        ui.add_space(4.0);
                        self.machine_ui(ui);
                    });
                    ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(ui.available_width(), 22.0),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| self.version_ui(ui),
                        );
                        ui.add_space(4.0);
                        ui.allocate_ui_with_layout(
                            egui::vec2(ui.available_width(), 26.0),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if ui
                                    .button("❓ Aide")
                                    .on_hover_text("Le mode d'emploi du sampler")
                                    .clicked()
                                {
                                    self.help_open = !self.help_open;
                                }
                                let twin = self.skin.light_dark_twin();
                                let label = if twin.is_light() {
                                    "Thème clair"
                                } else {
                                    "Thème sombre"
                                };
                                if ui
                                    .button(label)
                                    .on_hover_text(format!(
                                        "Passer au skin « {} » (Fichier ▸ Skin pour les autres)",
                                        twin.label()
                                    ))
                                    .clicked()
                                {
                                    self.skin = twin;
                                    twin.apply(ui.ctx());
                                    self.save_prefs();
                                }
                                ui.menu_button("☰ Fichier", |ui| self.file_menu(ui))
                                    .response
                                    .on_hover_text(
                                        "Nouveau, Ouvrir, Enregistrer, Charger un kit, Exporter l'audio, Skin…",
                                    );
                            },
                        );
                    });
                });
            });
    }

    fn tempo_swing_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Tempo");
            if ui
                .add(
                    egui::DragValue::new(&mut self.bpm)
                        .range(30.0..=300.0)
                        .speed(0.5)
                        .suffix(" BPM"),
                )
                .changed()
            {
                self.ctrl.send(Command::SetTempo(self.bpm));
            }
        });
        ui.horizontal(|ui| {
            ui.label("Swing");
            let clock = self.machine.clock();
            let (lo, hi) = clock.swing_range();
            ui.spacing_mut().slider_width = 110.0;
            if ui
                .add(
                    egui::Slider::new(&mut self.swing, lo..=hi)
                        .step_by(1.0)
                        .suffix(" %"),
                )
                .on_hover_text(match clock.swing_steps {
                    Some(_) => "SP-1200 : 50, 54, 58, 63, 67 ou 71 %",
                    None => "De 50 % (droit) à 75 %",
                })
                .changed()
            {
                self.swing = clock.snap_swing(self.swing);
                self.ctrl.send(Command::SetSwing(self.swing));
            }
        });
    }

    fn machine_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Machine");
            let before = self.machine;
            egui::ComboBox::from_id_salt("machine")
                .selected_text(self.machine.label())
                .show_ui(ui, |ui| {
                    for m in Machine::ALL {
                        ui.selectable_value(&mut self.machine, m, m.label())
                            .on_hover_text(m.summary());
                    }
                })
                .response
                .on_hover_text(self.machine.summary());
            if self.machine != before {
                self.swing = self.machine.clock().snap_swing(self.swing);
                self.ctrl.send(Command::SetMachine(self.machine));
                self.ctrl.send(Command::SetSwing(self.swing));
                if self.colour_on {
                    self.reprepare_all();
                }
                self.save_prefs();
                self.status = format!(
                    "Machine : {} ({})",
                    self.machine.label(),
                    self.machine.summary()
                );
            }
            if ui
                .checkbox(&mut self.colour_on, "Couleur")
                .on_hover_text("Son de la machine choisie ; décoché = son d'origine")
                .changed()
            {
                self.reprepare_all();
                self.save_prefs();
            }
        });
    }

    /// Touche « TABLE DE MIXAGE », à droite de la molette de vélocité.
    fn mixer_key_ui(&mut self, ui: &mut egui::Ui) {
        let pal = self.skin.palette();
        let skin = self.skin;
        let clicked = egui::Frame::new()
            .fill(pal.well)
            .corner_radius(CornerRadius::same(pal.radius))
            .inner_margin(egui::Margin::symmetric(6, 0))
            .show(ui, |ui| super::mixer::mixer_key(ui, skin))
            .inner
            .on_hover_text("Table de mixage : volume, égaliseur, panoramique, effets, mute et solo de chaque piste, avec vu-mètres")
            .clicked();
        if clicked {
            self.mixer_open = true;
            self.editor_full = false;
        }
    }

    pub(super) fn open_project_dialog(&mut self) {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter("Projet MPC Sampler", &["mpcproj"])
            .pick_file()
        {
            self.open_project(&p);
        }
    }

    /// Menu « ☰ Fichier » : tout ce qui touche aux fichiers, plus le choix du skin.
    fn file_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(230.0);
        if ui
            .button("🗋 Nouveau projet          Cmd+N")
            .on_hover_text("Tout vider : séquences, song, pads et sons de démo (Cmd+Z pour revenir en arrière)")
            .clicked()
        {
            ui.close();
            self.new_project();
        }
        if ui.button("📁 Ouvrir un projet…       Cmd+O").clicked() {
            ui.close();
            self.open_project_dialog();
        }
        if ui
            .button("💾 Enregistrer le projet   Cmd+S")
            .on_hover_text("Séquences, song, sons et réglages")
            .clicked()
        {
            ui.close();
            self.save_project_dialog(false);
        }
        if ui.button("Enregistrer sous…          Cmd+Maj+S").clicked() {
            ui.close();
            self.save_project_dialog(true);
        }
        ui.separator();
        if ui.button("🗁 Charger un kit (dossier)…").clicked() {
            ui.close();
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                self.load_kit(&dir);
            }
        }
        ui.menu_button("⬇ Exporter l'audio", |ui| {
            for fmt in ExportFormat::ALL {
                if ui.button(fmt.label()).clicked() {
                    ui.close();
                    let ext = fmt.extension();
                    if let Some(mut p) = rfd::FileDialog::new()
                        .add_filter(fmt.label(), &[ext])
                        .set_file_name(format!("boucle.{ext}"))
                        .save_file()
                    {
                        if ExportFormat::from_path(&p) != Some(fmt) {
                            p.set_extension(ext);
                        }
                        self.export(&p);
                    }
                }
            }
        });
        ui.menu_button("📄 Grille texte", |ui| {
            if ui.button("Ouvrir dans la séquence courante…").clicked() {
                ui.close();
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Grille", &["txt"])
                    .pick_file()
                {
                    match std::fs::read_to_string(&p)
                        .map_err(anyhow::Error::from)
                        .and_then(|t| Pattern::parse(&t))
                    {
                        Ok(mut pat) => {
                            pat.name = self.seq().name.clone();
                            *self.seq_mut() = pat;
                            self.push_arrangement();
                            self.status = format!("Grille ouverte : {}", p.display());
                        }
                        Err(e) => self.status = format!("Erreur : {e:#}"),
                    }
                }
            }
            if ui.button("Enregistrer la séquence courante…").clicked() {
                ui.close();
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Grille", &["txt"])
                    .set_file_name("boucle.txt")
                    .save_file()
                {
                    self.status = match std::fs::write(&p, self.seq().to_text()) {
                        Ok(()) => format!("Grille enregistrée : {}", p.display()),
                        Err(e) => format!("Erreur : {e}"),
                    };
                }
            }
        });
        ui.separator();
        ui.menu_button("🎨 Skin", |ui| {
            for sk in Skin::ALL {
                if ui.selectable_label(self.skin == sk, sk.label()).clicked() {
                    ui.close();
                    if self.skin != sk {
                        self.skin = sk;
                        sk.apply(ui.ctx());
                        self.save_prefs();
                    }
                }
            }
        });
    }

    /// « 🔁 Note Repeat » et sa valeur, dans la barre de la séquence.
    pub(super) fn note_repeat_ui(&mut self, ui: &mut egui::Ui) {
        let nr_fill = if self.note_repeat {
            Color32::from_rgb(40, 120, 190)
        } else {
            ui.visuals().widgets.inactive.weak_bg_fill
        };
        if ui
            .add(egui::Button::new("🔁 Note Repeat").fill(nr_fill))
            .on_hover_text(
                "Tant qu'un pad est tenu (touche, souris ou MIDI), il se répète au rythme choisi",
            )
            .clicked()
        {
            self.set_note_repeat(!self.note_repeat);
        }
        let mut rate = self.repeat_rate;
        egui::ComboBox::from_id_salt("repeat-rate")
            .width(56.0)
            .selected_text(rate.label())
            .show_ui(ui, |ui| {
                for q in Quantize::ALL.into_iter().filter(|q| *q != Quantize::Off) {
                    ui.selectable_value(&mut rate, q, q.label());
                }
            });
        if rate != self.repeat_rate {
            self.repeat_rate = rate;
            self.ctrl.send(Command::SetRepeatRate(rate.ticks()));
        }
    }

    /// Inspecteur : réglages du pad choisi (clic sur le nom d'une piste ou frappe d'un pad).
    pub(super) fn inspector_ui(&mut self, ui: &mut egui::Ui) {
        let pad = self.selected;
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
            let colour = self.pads[pad].tag.unwrap_or(PAD_SWATCH);
            let colour = if self.pads[pad].full.is_some() {
                colour
            } else {
                colour.gamma_multiply(0.3)
            };
            ui.painter()
                .rect_filled(rect, CornerRadius::same(7), colour);
            ui.vertical(|ui| {
                let name = if self.pads[pad].name.is_empty() {
                    "(vide)"
                } else {
                    &self.pads[pad].name
                };
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!("Pad {} · {name}", pad + 1))
                            .strong()
                            .size(15.0),
                    )
                    .truncate(),
                );
                let info = match &self.pads[pad].full {
                    Some(s) => format!(
                        "{:.2} s · zone {:.2} s",
                        s.data.len() as f32 / self.sample_rate as f32,
                        self.pads[pad].end.saturating_sub(self.pads[pad].start) as f32
                            / self.sample_rate as f32
                    ),
                    None => "Pas de son : « 📂 Charger un son » en bas".into(),
                };
                ui.weak(info);
            });
        });
        ui.add_space(4.0);
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("inspector-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // Largeur fixe : calculée sur la place libre, elle ferait grandir le panneau à chaque image.
                ui.spacing_mut().slider_width = 130.0;
                let p = self.pads[pad].params;
                let looping = self.pads[pad].looping;
                let summary = format!(
                    "{}{} · {:+.1} dt{}",
                    if p.gain_db >= 0.05 {
                        format!("gain {:+.1} dB · ", p.gain_db)
                    } else {
                        String::new()
                    },
                    db_label(p.volume),
                    p.tune,
                    if looping { " · boucle" } else { "" }
                );
                egui::CollapsingHeader::new(section_title("Son", &summary))
                    .id_salt("insp-son")
                    .default_open(true)
                    .show(ui, |ui| self.inspector_sound(ui));

                if let Some(full) = self.pads[pad].full.clone() {
                    self.refresh_tempo(ui, &full);
                    let summary = match &self.tempo {
                        Some((k, Some(est), f)) if k.0 == pad => {
                            format!("{:.1} BPM", est.bpm * f)
                        }
                        _ => String::new(),
                    };
                    egui::CollapsingHeader::new(section_title("Tempo du son", &summary))
                        .id_salt("insp-tempo")
                        .default_open(true)
                        .show(ui, |ui| self.tempo_ui(ui, &full));
                }

                let p = self.pads[pad].params;
                let summary = format!("{} / {}", ms_label(p.fade_in_ms), ms_label(p.fade_out_ms));
                egui::CollapsingHeader::new(section_title("Enveloppe", &summary))
                    .id_salt("insp-env")
                    .default_open(true)
                    .show(ui, |ui| self.inspector_envelope(ui));

                let summary = if p.eq.on { "actif" } else { "coupé" };
                egui::CollapsingHeader::new(section_title("Égaliseur", summary))
                    .id_salt("insp-eq")
                    .default_open(false)
                    .show(ui, |ui| self.eq_tab(ui));

                let summary = if p.filter == FilterType::Off {
                    "aucun".to_string()
                } else {
                    format!("{} · {}", p.filter.label(), hz(p.cutoff_hz))
                };
                egui::CollapsingHeader::new(section_title("Filtre", &summary))
                    .id_salt("insp-filtre")
                    .default_open(false)
                    .show(ui, |ui| self.inspector_filter(ui));

                let summary = format!(
                    "reverb {:.0} % · delay {:.0} %",
                    p.reverb_send * 100.0,
                    p.delay_send * 100.0
                );
                egui::CollapsingHeader::new(section_title("Effets", &summary))
                    .id_salt("insp-fx")
                    .default_open(false)
                    .show(ui, |ui| self.inspector_effects(ui));
                ui.add_space(12.0);
            });
    }

    fn inspector_sound(&mut self, ui: &mut egui::Ui) {
        let pad = self.selected;
        let mut p = self.pads[pad].params;
        egui::Grid::new("insp-sound")
            .num_columns(2)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                ui.label("Gain");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::Slider::new(&mut p.gain_db, 0.0..=GAIN_MAX_DB)
                            .step_by(0.1)
                            .custom_formatter(|v, _| {
                                if v < 0.05 {
                                    "0 dB".into()
                                } else {
                                    format!("{v:+.1} dB")
                                }
                            }),
                    )
                    .on_hover_text(
                        "Remonte un sample enregistré trop faiblement (source de mauvaise qualité). \
                         Agit sur le son lui-même, avant l'égaliseur et le filtre : la forme d'onde \
                         grandit avec lui.",
                    );
                    let zone = self.pads[pad].full.as_ref().map(|s| {
                        let end = self.pads[pad].end.min(s.data.len());
                        let start = self.pads[pad].start.min(end);
                        normalize_gain_db(&s.data[start..end])
                    });
                    if ui
                        .add_enabled(zone.is_some(), egui::Button::new("Auto").small())
                        .on_hover_text(format!(
                            "Normaliser : monte le gain pour que le passage le plus fort de la zone \
                             DÉBUT–FIN arrive juste sous le maximum ({NORMALIZE_TARGET_DB:.0} dB)"
                        ))
                        .clicked()
                    {
                        if let Some(g) = zone {
                            p.gain_db = g;
                            self.status = if g < 0.05 {
                                format!("Pad {} : le son est déjà assez fort, gain à 0 dB", pad + 1)
                            } else if g >= GAIN_MAX_DB {
                                format!(
                                    "Pad {} : gain au maximum (+{GAIN_MAX_DB:.0} dB), le son reste faible",
                                    pad + 1
                                )
                            } else {
                                format!("Pad {} normalisé : gain {g:+.1} dB", pad + 1)
                            };
                        }
                    }
                    if ui
                        .small_button("0")
                        .on_hover_text("Niveau d'origine")
                        .clicked()
                    {
                        p.gain_db = 0.0;
                    }
                });
                ui.end_row();
                ui.label("Volume");
                ui.add(
                    egui::Slider::new(&mut p.volume, 0.0..=2.0)
                        .custom_formatter(|v, _| db_label(v as f32)),
                )
                .on_hover_text("Même réglage que le petit bouton rond de la piste et le fader de la table de mixage");
                ui.end_row();
                ui.label("Pan");
                ui.add(
                    egui::Slider::new(&mut p.pan, -1.0..=1.0)
                        .custom_formatter(|v, _| pan_label(v as f32)),
                );
                ui.end_row();
                ui.label("Accord");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::Slider::new(&mut p.tune, -24.0..=24.0)
                            .step_by(0.1)
                            .custom_formatter(|v, _| {
                                if v.abs() < 0.05 {
                                    "0 dt".into()
                                } else {
                                    format!("{v:+.1} dt")
                                }
                            }),
                    )
                    .on_hover_text(
                        "En demi-tons (dt). Relit le son plus vite (plus aigu, plus court) ou plus \
                         lentement. En SP-1200, sans interpolation : grain et repliement d'origine.",
                    );
                    if ui
                        .small_button("0")
                        .on_hover_text("Hauteur d'origine")
                        .clicked()
                    {
                        p.tune = 0.0;
                    }
                });
                ui.end_row();
            });
        let mut looping = self.pads[pad].looping;
        if ui
            .checkbox(&mut looping, "⟲ Boucle")
            .on_hover_text("Rejoue la zone en boucle jusqu'au coup suivant sur ce pad ou à l'arrêt")
            .changed()
        {
            self.pads[pad].looping = looping;
            self.apply_region(pad);
        }
        if p != self.pads[pad].params {
            self.pads[pad].params = p;
            self.apply_params(pad);
        }
    }

    fn inspector_envelope(&mut self, ui: &mut egui::Ui) {
        let pad = self.selected;
        let mut p = self.pads[pad].params;
        egui::Grid::new("insp-env")
            .num_columns(2)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                fade_row(
                    ui,
                    "Fondu d'entrée",
                    &mut p.fade_in_ms,
                    "Le son monte en douceur depuis le silence au lieu de démarrer d'un coup.",
                );
                ui.end_row();
                fade_row(
                    ui,
                    "Fondu de sortie",
                    &mut p.fade_out_ms,
                    "Le son s'éteint en douceur avant la fin de sa zone (DÉBUT–FIN). \
                     Pour un son en boucle, il s'éteint ainsi quand vous appuyez sur STOP.",
                );
                ui.end_row();
            });
        if p != self.pads[pad].params {
            self.pads[pad].params = p;
            self.apply_params(pad);
        }
    }

    fn inspector_filter(&mut self, ui: &mut egui::Ui) {
        let pad = self.selected;
        let mut p = self.pads[pad].params;
        ui.horizontal_wrapped(|ui| {
            for f in FilterType::ALL {
                ui.selectable_value(&mut p.filter, f, f.label());
            }
        });
        egui::Grid::new("insp-filter")
            .num_columns(2)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                ui.label("Fréquence");
                ui.add_enabled(
                    p.filter != FilterType::Off,
                    egui::Slider::new(&mut p.cutoff_hz, 20.0..=20_000.0)
                        .logarithmic(true)
                        .suffix(" Hz"),
                );
                ui.end_row();
                ui.label("Résonance");
                ui.add_enabled(
                    p.filter != FilterType::Off,
                    egui::Slider::new(&mut p.resonance, 0.0..=1.0),
                );
                ui.end_row();
            });
        if p != self.pads[pad].params {
            self.pads[pad].params = p;
            self.apply_params(pad);
        }
    }

    fn inspector_effects(&mut self, ui: &mut egui::Ui) {
        let pad = self.selected;
        let mut p = self.pads[pad].params;
        egui::Grid::new("insp-sends")
            .num_columns(2)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                ui.label("Reverb");
                ui.add(egui::Slider::new(&mut p.reverb_send, 0.0..=1.0))
                    .on_hover_text("Part du son de ce pad envoyée vers la réverbération");
                ui.end_row();
                ui.label("Delay");
                ui.add(egui::Slider::new(&mut p.delay_send, 0.0..=1.0))
                    .on_hover_text("Part du son de ce pad envoyée vers le delay");
                ui.end_row();
            });
        if p != self.pads[pad].params {
            self.pads[pad].params = p;
            self.apply_params(pad);
        }
        ui.add_space(4.0);
        egui::CollapsingHeader::new("Réverbération et delay (communs à tous les pads)")
            .id_salt("insp-fx-common")
            .default_open(false)
            .show(ui, |ui| self.fx_common_ui(ui));
    }

    fn fx_common_ui(&mut self, ui: &mut egui::Ui) {
        let mut fx = self.fx;
        ui.strong("Réverbération");
        egui::Grid::new("rev").num_columns(2).show(ui, |ui| {
            ui.label("Taille");
            ui.add(egui::Slider::new(&mut fx.reverb_size, 0.0..=1.0));
            ui.end_row();
            ui.label("Amortissement");
            ui.add(egui::Slider::new(&mut fx.reverb_damp, 0.0..=1.0));
            ui.end_row();
            ui.label("Niveau");
            ui.add(egui::Slider::new(&mut fx.reverb_level, 0.0..=1.0));
            ui.end_row();
        });
        ui.add_space(4.0);
        ui.strong("Delay (calé sur le tempo)");
        ui.horizontal_wrapped(|ui| {
            for d in DelayDivision::ALL {
                ui.selectable_value(&mut fx.delay_division, d, d.label());
            }
        });
        egui::Grid::new("del").num_columns(2).show(ui, |ui| {
            ui.label("Répétitions");
            ui.add(egui::Slider::new(&mut fx.delay_feedback, 0.0..=0.9));
            ui.end_row();
            ui.label("Niveau");
            ui.add(egui::Slider::new(&mut fx.delay_level, 0.0..=1.0));
            ui.end_row();
        });
        if fx != self.fx {
            self.fx = fx;
            self.ctrl.send(Command::SetFx(fx));
        }
    }
}

fn hz(f: f32) -> String {
    if f >= 1000.0 {
        format!("{:.1} kHz", f / 1000.0)
    } else {
        format!("{f:.0} Hz")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_readable() {
        assert_eq!(db_label(1.0), "+0.0 dB");
        assert_eq!(db_label(0.0), "silence");
        assert_eq!(pan_label(0.0), "centre");
        assert_eq!(pan_label(-0.5), "G 50");
        assert_eq!(ms_label(0.0), "aucun");
        assert_eq!(ms_label(1500.0), "1.50 s");
        assert_eq!(hz(4200.0), "4.2 kHz");
    }
}
