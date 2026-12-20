//! Onglet « ✂ Stems » : sépare le son d'un pad (bouton « ✂ Stems » de l'onglet Sample) en
//! voix, batterie, basse et autres, fait écouter chaque stem et les pose sur des pads.
//!
//! La séparation (plusieurs secondes, 4 à 5 Go de mémoire) tourne dans un thread à part ;
//! l'interface lit son avancement dans un canal à chaque image.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Sense};

use super::{prepare_parallel, App};
use crate::engine::Command;
use crate::formats;
use crate::sample::{self, Sample};
use crate::sequencer::NUM_PADS;
use crate::stems::{self, Progress, Separation, StemKind};

/// Libellés du bouton d'écoute d'un stem.
const LISTEN_LABEL: &str = "▶ Écouter";
const STOP_LABEL: &str = "■ Arrêter";
/// Onglet vide : on sépare le son d'un pad depuis l'onglet Sample.
const EMPTY_HINT: &str =
    "Dans l'onglet « 〰 Sample », choisis un pad puis clique sur « ✂ Stems » : \
     voix, batterie, basse et autres apparaîtront ici, prêts à poser sur les pads.";

/// Couleur de chaque stem (pastille).
pub(super) fn stem_colour(kind: StemKind) -> Color32 {
    match kind {
        StemKind::Voix => Color32::from_rgb(214, 120, 200),
        StemKind::Batterie => Color32::from_rgb(240, 150, 50),
        StemKind::Basse => Color32::from_rgb(90, 160, 235),
        StemKind::Autres => Color32::from_rgb(120, 200, 120),
    }
}

/// Un stem prêt : son d'origine (pour les pads) et version d'écoute.
struct StemAudio {
    kind: StemKind,
    path: PathBuf,
    mono: Arc<(Vec<f32>, u32)>,
    preview: Arc<Sample>,
}

struct Ready {
    sep: Separation,
    stems: Vec<StemAudio>,
}

/// Un stem prêt à poser : pad, stem, son d'origine, fichier, son préparé.
struct Placed {
    pad: usize,
    kind: StemKind,
    source: Arc<(Vec<f32>, u32)>,
    path: PathBuf,
    full: Arc<Sample>,
}

enum Msg {
    Progress(Progress),
    Done(Result<Ready, String>),
}

#[derive(Default)]
pub(super) struct StemsState {
    /// Fichier séparé : celui du pad, ou la zone du pad écrite en WAV.
    song: Option<PathBuf>,
    job: Option<Receiver<Msg>>,
    progress: Option<Progress>,
    started: Option<Instant>,
    result: Option<Ready>,
    error: Option<String>,
    /// Pad de destination de chaque stem (0 à 15).
    targets: [usize; 4],
    /// Pose sur les pads en cours : la couleur de la machine se calcule à part.
    placing: Option<Receiver<Vec<Placed>>>,
    /// Durée totale vue par l'utilisateur (séparation + chargement), téléchargement exclu.
    total: Duration,
    /// Stem en écoute et quand l'écoute a commencé.
    previewing: Option<(usize, Instant)>,
    /// Pad dont vient le morceau (bouton « ✂ Stems » de l'onglet Sample).
    from_pad: Option<usize>,
}

/// Où ranger les stems : ~/Music/MPC Sampler/Stems (dossier « Musique » du Mac).
fn stems_root() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|h| h.join("Music").join("MPC Sampler").join("Stems"))
        .unwrap_or_else(|| std::env::temp_dir().join("MPC Sampler Stems"))
}

/// Nom de fichier sans caractères gênants pour le Finder.
fn file_safe(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if matches!(c, '/' | ':' | '\\') {
                '-'
            } else {
                c
            }
        })
        .collect();
    let s = s.trim().to_string();
    if s.is_empty() {
        "son".into()
    } else {
        s
    }
}

/// Les 4 pads où poser les stems : à partir du premier pad libre, en sautant les pads
/// occupés tant qu'il en reste ; s'il n'y a pas 4 pads libres, les 4 derniers.
fn default_targets(used: &[bool]) -> [usize; 4] {
    let free: Vec<usize> = (0..used.len()).filter(|&i| !used[i]).collect();
    if free.len() >= 4 {
        [free[0], free[1], free[2], free[3]]
    } else {
        let n = used.len();
        [n - 4, n - 3, n - 2, n - 1]
    }
}

/// « 5 à 8 » si les pads se suivent, sinon « 5, 7, 9 et 10 » (numéros à partir de 1).
fn pads_label(t: &[usize; 4]) -> String {
    let mut s = *t;
    s.sort_unstable();
    if s.windows(2).all(|w| w[1] == w[0] + 1) {
        format!("pads {} à {}", s[0] + 1, s[3] + 1)
    } else {
        format!(
            "pads {}, {}, {} et {}",
            t[0] + 1,
            t[1] + 1,
            t[2] + 1,
            t[3] + 1
        )
    }
}

fn duration_label(d: Duration) -> String {
    let s = d.as_secs_f64().round() as u64;
    if s >= 60 {
        format!("{} min {:02} s", s / 60, s % 60)
    } else {
        format!("{s} s")
    }
}

/// Lance la séparation dans un thread. Prépare aussi l'écoute, pour
/// ne pas bloquer l'interface à l'arrivée.
fn spawn(song: PathBuf, engine_rate: u32, ctx: egui::Context) -> Receiver<Msg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let tx2 = tx.clone();
        let ctx2 = ctx.clone();
        let res = stems::separate(&song, &stems_root(), &Default::default(), move |p| {
            let _ = tx2.send(Msg::Progress(p));
            ctx2.request_repaint();
        })
        .and_then(|sep| {
            let mut out = Vec::with_capacity(4);
            for (kind, path) in &sep.stems {
                let (mono, sr) = sample::read_audio_mono(path)?;
                let preview = Arc::new(Sample::prepare(kind.label(), &mono, sr, engine_rate, None));
                out.push(StemAudio {
                    kind: *kind,
                    path: path.clone(),
                    mono: Arc::new((mono, sr)),
                    preview,
                });
            }
            Ok(Ready { sep, stems: out })
        })
        .map_err(|e| format!("{e:#}"));
        let _ = tx.send(Msg::Done(res));
        ctx.request_repaint();
    });
    rx
}

impl App {
    pub(super) fn stems_tab(&mut self, ui: &mut egui::Ui) {
        let busy = self.stems.job.is_some() || self.stems.placing.is_some();

        // Son du pad en cours de séparation (ou séparé) et avancement.
        ui.horizontal(|ui| {
            match (&self.stems.song, self.stems.from_pad) {
                (Some(p), Some(pad)) => {
                    let name = p
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let name = format!("Son du pad {} ({name})", pad + 1);
                    let done = self
                        .stems
                        .result
                        .as_ref()
                        .filter(|_| !busy)
                        .map(|r| r.sep.duree_morceau);
                    match done {
                        Some(d) => ui.label(format!("{name} · {}", duration_label(d))),
                        None => ui.label(name),
                    };
                }
                _ => {
                    ui.weak("Aucun son séparé pour l'instant");
                }
            }
            self.progress_ui(ui);
        });
        if let Some(e) = &self.stems.error {
            ui.colored_label(Color32::from_rgb(230, 90, 80), format!("Erreur : {e}"));
        }
        ui.add_space(4.0);

        // Les 4 stems.
        if self.stems.result.is_some() {
            self.stems_rows(ui);
        } else {
            ui.add_space(8.0);
            ui.weak(EMPTY_HINT);
            ui.add_space(8.0);
        }
        if !stems::model_is_cached() {
            ui.weak(
                "Premier usage : le modèle HT-Demucs (~200 Mo) se télécharge une seule fois, \
                 avec sa propre barre de progression. La toute première séparation prend \
                 aussi ~30 s de plus (préparation pour la puce du Mac).",
            );
        }
        if self.stems.previewing.is_some() {
            // Tête de lecture de l'écoute.
            ui.ctx().request_repaint_after(Duration::from_millis(30));
        }
    }

    fn start_separation(&mut self, ctx: egui::Context) {
        let Some(song) = self.stems.song.clone() else {
            return;
        };
        self.stop_preview();
        self.stems.result = None;
        self.stems.error = None;
        self.stems.progress = Some(Progress::Preparation);
        self.stems.started = Some(Instant::now());
        self.stems.job = Some(spawn(song, self.sample_rate, ctx));
        self.status = "Séparation en cours…".into();
    }

    /// Une séparation ou une pose sur les pads est en cours.
    pub(super) fn stems_busy(&self) -> bool {
        self.stems.job.is_some() || self.stems.placing.is_some()
    }

    /// « ✂ Stems » de l'onglet Sample : sépare le son du pad (sa zone jouée) sans passer par
    /// un fichier. Son entier avec un fichier d'origine : on sépare ce fichier (stéréo) ;
    /// sinon (zone, enregistrement, son étiré) on écrit la zone dans un WAV à côté des stems.
    pub(super) fn stems_from_pad(&mut self, pad: usize, ctx: egui::Context) {
        if self.stems_busy() {
            return;
        }
        let p = &self.pads[pad];
        let (Some(full), Some(source)) = (p.full.clone(), p.source.clone()) else {
            return;
        };
        let whole = p.start == 0 && p.end >= full.data.len();
        let song = match (&p.path, whole) {
            (Some(path), true) if path.exists() => path.clone(),
            _ => {
                let (a, b) = super::zone_in_source(p.start, p.end, full.data.len(), source.0.len());
                let name = if p.name.is_empty() {
                    format!("Pad {}", pad + 1)
                } else {
                    format!("Pad {} - {}", pad + 1, file_safe(&p.name))
                };
                let dir = stems_root().join("Sons des pads");
                let path = dir.join(format!("{name}.wav"));
                let res = std::fs::create_dir_all(&dir)
                    .map_err(anyhow::Error::from)
                    .and_then(|_| sample::write_wav_mono(&path, &source.0[a..b], source.1));
                if let Err(e) = res {
                    self.status = format!("Erreur : {e:#}");
                    return;
                }
                path
            }
        };
        self.stems.song = Some(song);
        self.stems.from_pad = Some(pad);
        self.tab = super::Tab::Stems;
        self.start_separation(ctx);
    }

    /// Lit les messages du thread de séparation.
    pub(super) fn poll_stems(&mut self) {
        let Some(rx) = &self.stems.job else {
            return;
        };
        let mut done = None;
        while let Ok(m) = rx.try_recv() {
            match m {
                Msg::Progress(p) => {
                    if !matches!(p, Progress::Telechargement { .. })
                        && matches!(self.stems.progress, Some(Progress::Telechargement { .. }))
                    {
                        // Téléchargement fini : la séparation commence, on chronomètre d'ici.
                        self.stems.started = Some(Instant::now());
                    }
                    self.stems.progress = Some(p);
                }
                Msg::Done(r) => done = Some(r),
            }
        }
        if let Some(r) = done {
            self.stems.total = self.stems.started.map_or(Duration::ZERO, |t| t.elapsed());
            self.stems.job = None;
            self.stems.progress = None;
            match r {
                Ok(ready) => {
                    let used: Vec<bool> = self.pads.iter().map(|p| p.full.is_some()).collect();
                    self.stems.targets = default_targets(&used);
                    self.status = format!(
                        "Stems prêts : {} séparés en {:.0} s · {}",
                        duration_label(ready.sep.duree_morceau),
                        self.stems.total.as_secs_f64(),
                        ready.sep.dossier.display()
                    );
                    self.stems.result = Some(ready);
                }
                Err(e) => {
                    self.status = format!("Séparation impossible : {e}");
                    self.stems.error = Some(e);
                }
            }
        }
    }

    fn progress_ui(&mut self, ui: &mut egui::Ui) {
        let width = 300.0;
        let (frac, text, colour) = match (self.stems.progress, &self.stems.result) {
            (Some(Progress::Telechargement { recu, total }), _) => {
                let mo = recu as f64 / 1e6;
                if total > 0 {
                    let f = recu as f32 / total as f32;
                    (
                        f,
                        format!(
                            "Téléchargement du modèle {mo:.0} / {:.0} Mo",
                            total as f64 / 1e6
                        ),
                        Color32::from_rgb(70, 110, 160),
                    )
                } else {
                    (
                        0.0,
                        format!("Téléchargement du modèle {mo:.0} Mo"),
                        Color32::from_rgb(70, 110, 160),
                    )
                }
            }
            (Some(p), _) => {
                let f = match p {
                    Progress::Preparation => 0.0,
                    Progress::Analyse(x) => 0.95 * x,
                    Progress::Ecriture(x) => 0.95 + 0.05 * x,
                    _ => 1.0,
                };
                let secs = self.stems.started.map_or(0, |t| t.elapsed().as_secs());
                let what = match p {
                    Progress::Preparation => "Préparation".to_string(),
                    Progress::Termine => "Chargement des stems".to_string(),
                    _ => format!("Séparation {:.0} %", f * 100.0),
                };
                (
                    f,
                    format!("{what} · {secs} s"),
                    Color32::from_rgb(208, 106, 30),
                )
            }
            (None, Some(_)) => (
                1.0,
                format!("Terminé en {:.0} s · 100 %", self.stems.total.as_secs_f64()),
                Color32::from_rgb(70, 120, 60),
            ),
            (None, None) => return,
        };
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 16.0), Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, Color32::from_gray(30));
        let mut fill = rect;
        fill.set_width(width * frac.clamp(0.0, 1.0));
        painter.rect_filled(fill, 4.0, colour);
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            text,
            egui::FontId::proportional(12.0),
            Color32::WHITE,
        );
        if self.stems.job.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
    }

    fn stems_rows(&mut self, ui: &mut egui::Ui) {
        // Fin d'écoute : le bouton redevient « Écouter ».
        if let Some((i, t)) = self.stems.previewing {
            let len = self
                .stems
                .result
                .as_ref()
                .map_or(0, |r| r.stems[i].preview.data.len());
            if t.elapsed().as_secs_f64() * self.sample_rate as f64 > len as f64 {
                self.stems.previewing = None;
            }
        }
        let mut place = false;
        let mut preview: Option<Option<usize>> = None;
        let mut export: Option<usize> = None;
        let n = self.stems.result.as_ref().map_or(0, |r| r.stems.len());
        for i in 0..n {
            let r = self.stems.result.as_ref().expect("résultat présent");
            let st = &r.stems[i];
            let colour = stem_colour(st.kind);
            ui.horizontal(|ui| {
                // Étiquette avec pastille.
                let (rect, _) = ui.allocate_exact_size(egui::vec2(82.0, 20.0), Sense::hover());
                let p = ui.painter_at(rect);
                p.rect_filled(rect, 4.0, Color32::from_gray(60));
                p.circle_filled(egui::pos2(rect.left() + 10.0, rect.center().y), 4.0, colour);
                p.text(
                    egui::pos2(rect.left() + 20.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    st.kind.label(),
                    egui::FontId::proportional(13.0),
                    ui.visuals().text_color(),
                );
                let playing = self.stems.previewing.is_some_and(|(j, _)| j == i);
                let label = if playing { STOP_LABEL } else { LISTEN_LABEL };
                if ui
                    .add_sized([84.0, 20.0], egui::Button::new(label))
                    .clicked()
                {
                    preview = Some(if playing { None } else { Some(i) });
                }
                let mut t = self.stems.targets[i];
                egui::ComboBox::from_id_salt(("stem-pad", i))
                    .width(62.0)
                    .selected_text(format!("Pad {}", t + 1))
                    .show_ui(ui, |ui| {
                        for pad in 0..NUM_PADS {
                            let name = &self.pads[pad].name;
                            let label = if name.is_empty() {
                                format!("Pad {}", pad + 1)
                            } else {
                                format!("Pad {} ({name})", pad + 1)
                            };
                            ui.selectable_value(&mut t, pad, label);
                        }
                    });
                self.stems.targets[i] = t;
                if ui
                    .button("⬇ Exporter…")
                    .on_hover_text("Enregistrer ce stem en WAV, AIFF, FLAC ou MP3")
                    .clicked()
                {
                    export = Some(i);
                }
            });
        }
        let dup = {
            let t = self.stems.targets;
            (0..4).any(|i| (i + 1..4).any(|j| t[i] == t[j]))
        };
        ui.horizontal(|ui| {
            let label = format!(
                "⬇ Poser les 4 stems sur les {}",
                pads_label(&self.stems.targets)
            );
            let placing = self.stems.placing.is_some();
            let b = ui
                .add_enabled(
                    !dup && !placing,
                    egui::Button::new(egui::RichText::new(label).color(Color32::WHITE))
                        .fill(Color32::from_rgb(208, 106, 30)),
                )
                .on_disabled_hover_text("Deux stems visent le même pad");
            if b.clicked() {
                place = true;
            }
            if placing {
                ui.spinner();
                ui.label("Couleur de la machine en cours de calcul…");
            }
            if let Some(r) = &self.stems.result {
                let link = ui
                    .add(
                        egui::Label::new(
                            egui::RichText::new(format!("Fichiers : {}", r.sep.dossier.display()))
                                .weak(),
                        )
                        .sense(Sense::click()),
                    )
                    .on_hover_text("Clic : ouvrir le dossier dans le Finder");
                if link.clicked() {
                    open_folder(&r.sep.dossier);
                }
            }
        });

        if let Some(p) = preview {
            match p {
                Some(i) => self.start_preview(i),
                None => self.stop_preview(),
            }
        }
        if let Some(i) = export {
            self.export_stem(i);
        }
        if place {
            self.place_stems(ui.ctx().clone());
        }
    }

    fn start_preview(&mut self, i: usize) {
        if let Some(r) = &self.stems.result {
            self.ctrl
                .send(Command::Preview(Some(r.stems[i].preview.clone())));
            self.stems.previewing = Some((i, Instant::now()));
        }
    }

    pub(super) fn stop_preview(&mut self) {
        if self.stems.previewing.take().is_some() {
            self.ctrl.send(Command::Preview(None));
        }
    }

    /// Pose les 4 stems sur les pads choisis. La couleur de la machine (plusieurs secondes
    /// sur des morceaux entiers) est calculée dans un thread ; [`Self::poll_placing`] installe
    /// le résultat.
    fn place_stems(&mut self, ctx: egui::Context) {
        self.stop_preview();
        let Some(r) = &self.stems.result else {
            return;
        };
        let items: Vec<_> = r
            .stems
            .iter()
            .zip(self.stems.targets)
            .map(|(s, pad)| (pad, s.kind, s.mono.clone(), s.path.clone()))
            .collect();
        let colour = self.colour_params();
        let rate = self.sample_rate;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let fulls = prepare_parallel(
                items
                    .iter()
                    .map(|(_, kind, src, _)| (kind.label().to_string(), src.clone()))
                    .collect(),
                rate,
                colour,
            );
            let placed = items
                .into_iter()
                .zip(fulls)
                .map(|((pad, kind, source, path), full)| Placed {
                    pad,
                    kind,
                    source,
                    path,
                    full,
                })
                .collect();
            let _ = tx.send(placed);
            ctx.request_repaint();
        });
        self.stems.placing = Some(rx);
        self.status = "Pose des stems sur les pads…".into();
    }

    pub(super) fn poll_placing(&mut self) {
        let Some(rx) = &self.stems.placing else {
            return;
        };
        let placed = match rx.try_recv() {
            Ok(p) => p,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.stems.placing = None;
                self.status = "Erreur : la pose des stems a échoué".into();
                return;
            }
        };
        self.stems.placing = None;
        for p in placed {
            self.set_prepared(p.pad, p.kind.label().to_string(), p.source, p.full);
            self.pads[p.pad].path = Some(p.path);
            self.pads[p.pad].tag = Some(stem_colour(p.kind));
        }
        let song = self
            .stems
            .song
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.status = format!(
            "Stems de « {song} » posés sur les {}",
            pads_label(&self.stems.targets)
        );
    }

    fn export_stem(&mut self, i: usize) {
        let Some(r) = &self.stems.result else {
            return;
        };
        let st = &r.stems[i];
        let default = st
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "stem.wav".into());
        let Some(dest) = rfd::FileDialog::new()
            .set_file_name(default)
            .add_filter("WAV", &["wav"])
            .add_filter("AIFF", &["aiff", "aif"])
            .add_filter("FLAC", &["flac"])
            .add_filter("MP3", &["mp3"])
            .save_file()
        else {
            return;
        };
        let res = formats::decode_file(&st.path)
            .and_then(|d| formats::write_file(&dest, &d.samples, d.channels, d.sample_rate));
        self.status = match res {
            Ok(()) => format!("Exporté : {}", dest.display()),
            Err(e) => format!("Erreur : {e:#}"),
        };
    }
}

fn open_folder(dir: &Path) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(dir).spawn();
    #[cfg(not(target_os = "macos"))]
    let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pads_libres_par_defaut() {
        let mut used = vec![false; 16];
        used[..4].iter_mut().for_each(|u| *u = true);
        assert_eq!(default_targets(&used), [4, 5, 6, 7]);
        used[5] = true;
        assert_eq!(default_targets(&used), [4, 6, 7, 8]);
        let full = vec![true; 16];
        assert_eq!(default_targets(&full), [12, 13, 14, 15]);
    }

    #[test]
    fn libelle_des_pads() {
        assert_eq!(pads_label(&[4, 5, 6, 7]), "pads 5 à 8");
        assert_eq!(pads_label(&[7, 6, 5, 4]), "pads 5 à 8");
        assert_eq!(pads_label(&[4, 6, 7, 8]), "pads 5, 7, 8 et 9");
    }

    #[test]
    fn nom_de_fichier_sans_barres() {
        assert_eq!(file_safe("Break 1/2: intro"), "Break 1-2- intro");
        assert_eq!(file_safe("  "), "son");
    }

    #[test]
    fn duree_lisible() {
        assert_eq!(duration_label(Duration::from_secs(222)), "3 min 42 s");
        assert_eq!(duration_label(Duration::from_secs_f64(44.4)), "44 s");
    }

    /// Toutes les formes peintes, groupes dépliés.
    fn flat_shapes(out: &egui::FullOutput) -> Vec<egui::Shape> {
        fn walk(s: &egui::Shape, acc: &mut Vec<egui::Shape>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, acc)),
                s => acc.push(s.clone()),
            }
        }
        let mut acc = Vec::new();
        out.shapes.iter().for_each(|c| walk(&c.shape, &mut acc));
        acc
    }

    /// Résultat des 4 pistes : seulement l'étiquette et les boutons, plus de forme d'onde.
    /// Demande une sortie audio (App::new) : `cargo test --features stems -- --ignored`.
    #[test]
    #[ignore]
    fn resultat_des_stems_sans_forme_d_onde() {
        let _audio = super::super::tests::audio_lock();
        let ctx = egui::Context::default();
        let mut app = App::new(None, ctx.clone()).unwrap();
        // Un son bien fort : une forme d'onde, s'il y en avait une, serait visible.
        let sr = 44_100;
        let mono: Vec<f32> = (0..sr).map(|i| (i as f32 * 0.05).sin() * 0.9).collect();
        let stems = StemKind::ALL
            .iter()
            .map(|&kind| StemAudio {
                kind,
                path: PathBuf::from(format!("{}.wav", kind.label())),
                mono: Arc::new((mono.clone(), sr)),
                preview: Arc::new(Sample::prepare(
                    kind.label(),
                    &mono,
                    sr,
                    app.sample_rate,
                    None,
                )),
            })
            .collect();
        app.stems.result = Some(Ready {
            sep: Separation {
                dossier: PathBuf::from("stems"),
                stems: Vec::new(),
                duree_morceau: Duration::from_secs(1),
                elapsed: Duration::from_secs(1),
            },
            stems,
        });
        app.stems.targets = [4, 5, 6, 7];
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 400.0),
            )),
            ..Default::default()
        };
        let mut frame = || {
            let mut out = ctx.run_ui(input(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| app.stems_rows(ui));
            });
            out.textures_delta.clear();
            out
        };
        // Deuxième image : egui a fini de mesurer les widgets.
        frame();
        let out = frame();
        let shapes = flat_shapes(&out);
        let colours: Vec<Color32> = StemKind::ALL.iter().map(|&k| stem_colour(k)).collect();
        // Aucun trait ni chemin dans la couleur d'un stem : la forme d'onde a disparu.
        let wave_strokes = shapes
            .iter()
            .filter(|s| match s {
                egui::Shape::LineSegment { stroke, .. } => colours.contains(&stroke.color),
                egui::Shape::Path(p) => {
                    matches!(p.stroke.color, egui::epaint::ColorMode::Solid(c) if colours.contains(&c))
                }
                _ => false,
            })
            .count();
        assert_eq!(wave_strokes, 0, "une forme d'onde est encore dessinée");
        // Il reste une pastille de couleur par stem.
        let dots = shapes
            .iter()
            .filter(|s| matches!(s, egui::Shape::Circle(c) if colours.contains(&c.fill)))
            .count();
        assert_eq!(dots, 4);
        // Et les boutons de chaque ligne.
        let texts: Vec<String> = shapes
            .iter()
            .filter_map(|s| match s {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        let count = |label: &str| texts.iter().filter(|t| t.as_str() == label).count();
        assert_eq!(count(LISTEN_LABEL), 4);
        assert_eq!(count("⬇ Exporter…"), 4);
        for pad in 5..=8 {
            assert_eq!(count(&format!("Pad {pad}")), 1);
        }
        assert!(texts.iter().any(|t| t.starts_with("⬇ Poser les 4 stems")));
    }

    /// L'onglet ne propose plus de choisir un morceau : on sépare le son d'un pad depuis
    /// l'onglet Sample. Demande une sortie audio (App::new) :
    /// `cargo test --features stems -- --ignored`.
    #[test]
    #[ignore]
    fn plus_de_choix_de_morceau() {
        let _audio = super::super::tests::audio_lock();
        let ctx = egui::Context::default();
        let mut app = App::new(None, ctx.clone()).unwrap();
        let texts = |app: &mut App| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 400.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| app.stems_tab(ui));
            });
            out.textures_delta.clear();
            flat_shapes(&out)
                .into_iter()
                .filter_map(|s| match s {
                    egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        let vide = texts(&mut app);
        assert!(!vide.contains("Choisir un morceau"), "{vide}");
        assert!(!vide.contains("Séparer en 4 stems"), "{vide}");
        assert!(vide.contains("Aucun son séparé"), "{vide}");
        assert!(vide.contains("clique sur « ✂ Stems »"), "{vide}");

        // Son venu d'un pad : son nom s'affiche, toujours sans choix de morceau.
        app.stems.song = Some(PathBuf::from("Pad 3 - Break.wav"));
        app.stems.from_pad = Some(2);
        let pad = texts(&mut app);
        assert!(pad.contains("Son du pad 3 (Pad 3 - Break.wav)"), "{pad}");
        assert!(!pad.contains("Choisir un morceau"), "{pad}");
    }
}
