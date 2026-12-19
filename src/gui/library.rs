//! Bibliothèque (panneau de gauche de la disposition « Studio ») : onglets Sons, Kits et
//! Projets. Un son se pré-écoute (▶) et se glisse sur une piste de la grille ; un double-clic
//! le charge sur le pad choisi. Un kit (dossier de sons) se charge sur les pads en un clic, et
//! les pads se rangent dans un nouveau kit.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, CornerRadius, Sense};

use super::{find_resource, App};
use crate::engine::Command;
use crate::formats;
use crate::sample::{self, Sample};
use crate::sequencer::NUM_PADS;
use crate::skin::Settings;

/// Ce qu'on glisse depuis la bibliothèque : le fichier d'un son.
#[derive(Clone, Debug)]
pub(super) struct LibDrag(pub PathBuf);

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum LibTab {
    #[default]
    Sons,
    Kits,
    Projets,
}

/// Son décodé pour la pré-écoute, ou l'erreur de lecture.
type Decoded = Result<Arc<Sample>, String>;

/// Nombre maximal de résultats d'une recherche dans les sous-dossiers.
const MAX_FOUND: usize = 400;
/// Projets récents gardés dans les réglages.
pub(super) const MAX_RECENT: usize = 10;

struct Entry {
    path: PathBuf,
    name: String,
    is_dir: bool,
}

pub(super) struct Kit {
    pub dir: PathBuf,
    pub name: String,
    pub files: Vec<PathBuf>,
    pub origin: &'static str,
}

#[derive(Default)]
pub(super) struct Library {
    pub open: bool,
    pub tab: LibTab,
    /// Dossier racine des sons, choisi par l'utilisateur (gardé dans les réglages).
    pub root: Option<PathBuf>,
    /// Dossier affiché dans l'onglet Sons.
    cwd: Option<PathBuf>,
    filter: String,
    /// Contenu affiché et la clé (dossier, filtre) pour laquelle il a été lu.
    entries: Vec<Entry>,
    listed: Option<(PathBuf, String)>,
    kits: Option<Vec<Kit>>,
    kit_sel: Option<usize>,
    kit_name: String,
    pub recent: Vec<PathBuf>,
    /// Son en pré-écoute : fichier, début et durée.
    previewing: Option<(PathBuf, Instant, f32)>,
    /// Pré-écoute en cours de décodage (thread).
    loading: Option<(PathBuf, Receiver<Decoded>)>,
    /// Son lâché sur une piste pendant cette image : (pad, fichier).
    pub drop: Option<(usize, PathBuf)>,
}

impl Library {
    pub fn new(open: bool, root: Option<PathBuf>, recent: Vec<PathBuf>) -> Self {
        Self {
            open,
            root,
            recent,
            ..Default::default()
        }
    }
}

pub(super) fn is_audio(p: &Path) -> bool {
    p.extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| formats::READ_EXTENSIONS.contains(&x.to_ascii_lowercase().as_str()))
}

fn audio_files(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_file() && is_audio(p))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn hidden(p: &Path) -> bool {
    p.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with('.'))
}

/// Contenu d'un dossier : sous-dossiers puis sons, triés par nom. Avec un filtre, cherche
/// aussi dans les sous-dossiers (4 niveaux), sans accents ni majuscules.
fn list(dir: &Path, filter: &str) -> Vec<Entry> {
    let terms = crate::help::query_terms(filter);
    let mut out = Vec::new();
    if terms.is_empty() {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return out;
        };
        for p in rd.filter_map(|e| e.ok().map(|e| e.path())) {
            if hidden(&p) {
                continue;
            }
            let is_dir = p.is_dir();
            if is_dir || is_audio(&p) {
                out.push(Entry {
                    name: file_name(&p),
                    path: p,
                    is_dir,
                });
            }
        }
    } else {
        let mut stack = vec![(dir.to_path_buf(), 0)];
        while let Some((d, depth)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else {
                continue;
            };
            for p in rd.filter_map(|e| e.ok().map(|e| e.path())) {
                if hidden(&p) {
                    continue;
                }
                if p.is_dir() {
                    if depth < 4 {
                        stack.push((p, depth + 1));
                    }
                } else if is_audio(&p) {
                    let name = file_name(&p);
                    let folded = crate::help::fold(&name);
                    if terms.iter().all(|t| folded.contains(t.as_str())) {
                        out.push(Entry {
                            name,
                            path: p,
                            is_dir: false,
                        });
                        if out.len() >= MAX_FOUND {
                            break;
                        }
                    }
                }
            }
            if out.len() >= MAX_FOUND {
                break;
            }
        }
    }
    out.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

/// Kits : le kit fourni avec l'app, puis chaque dossier de sons (deux niveaux) sous `root`.
fn scan_kits(root: Option<&Path>) -> Vec<Kit> {
    let mut kits = Vec::new();
    if let Some(dir) = find_resource("kit-acoustique") {
        let files = audio_files(&dir);
        if !files.is_empty() {
            kits.push(Kit {
                name: "Kit acoustique".into(),
                dir,
                files,
                origin: "fourni",
            });
        }
    }
    if let Some(root) = root {
        let mut dirs = vec![(root.to_path_buf(), 0)];
        let mut found = Vec::new();
        while let Some((d, depth)) = dirs.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else {
                continue;
            };
            for p in rd.filter_map(|e| e.ok().map(|e| e.path())) {
                if p.is_dir() && !hidden(&p) {
                    let files = audio_files(&p);
                    if !files.is_empty() {
                        found.push(Kit {
                            name: file_name(&p),
                            dir: p.clone(),
                            files,
                            origin: "mes sons",
                        });
                    }
                    if depth < 1 {
                        dirs.push((p, depth + 1));
                    }
                }
            }
        }
        found.sort_by_key(|k| k.name.to_lowercase());
        kits.extend(found);
    }
    kits
}

/// Dossier des sons par défaut : Musique (ou Music) du compte, sinon le dossier personnel.
pub(super) fn default_root() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    ["Music", "Musique"]
        .iter()
        .map(|d| home.join(d))
        .find(|p| p.is_dir())
        .or(Some(home))
}

/// Nom libre pour un nouveau dossier de kit dans `parent`.
fn free_dir(parent: &Path, name: &str) -> PathBuf {
    // Nom lisible (espaces et accents gardés), sans ce qu'un nom de dossier ne peut contenir.
    let base: String = name
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':') || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    let base = base.trim().trim_start_matches('.').to_string();
    let base = if base.is_empty() {
        "Kit".to_string()
    } else {
        base
    };
    let mut p = parent.join(&base);
    let mut n = 2;
    while p.exists() {
        p = parent.join(format!("{base} {n}"));
        n += 1;
    }
    p
}

impl App {
    fn lib_root(&self) -> Option<PathBuf> {
        self.library.root.clone().or_else(default_root)
    }

    pub(super) fn remember_project(&mut self, path: &Path) {
        let path = path.to_path_buf();
        self.library.recent.retain(|p| p != &path);
        self.library.recent.insert(0, path);
        self.library.recent.truncate(MAX_RECENT);
        self.save_prefs();
    }

    pub(super) fn library_settings(&self, s: &mut Settings) {
        s.library_dir = self.library.root.clone();
        s.recent_projects = self.library.recent.clone();
        s.library_open = self.library.open;
    }

    /// Son lâché sur une piste : chargé sur ce pad, qui devient le pad choisi.
    pub(super) fn apply_library_drop(&mut self) {
        if let Some((pad, path)) = self.library.drop.take() {
            if pad < NUM_PADS {
                self.load_file(pad, &path);
                self.selected = pad;
                self.visible_rows = self.visible_rows.max(pad + 1);
            }
        }
    }

    fn stop_lib_preview(&mut self) {
        self.library.loading = None;
        if self.library.previewing.take().is_some() {
            self.ctrl.send(Command::Preview(None));
        }
    }

    /// ▶ sur un son : décodage dans un thread, puis lecture par la voix de pré-écoute du moteur.
    fn toggle_lib_preview(&mut self, path: &Path, ctx: &egui::Context) {
        let same = self
            .library
            .previewing
            .as_ref()
            .is_some_and(|(p, ..)| p == path)
            || self
                .library
                .loading
                .as_ref()
                .is_some_and(|(p, _)| p == path);
        self.stop_lib_preview();
        if same {
            return;
        }
        #[cfg(feature = "stems")]
        self.stop_preview();
        let (tx, rx) = mpsc::channel();
        let p = path.to_path_buf();
        let rate = self.sample_rate;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let res = sample::read_audio_mono(&p)
                .map(|(mono, sr)| Arc::new(Sample::prepare("écoute", &mono, sr, rate, None)))
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(res);
            ctx.request_repaint();
        });
        self.library.loading = Some((path.to_path_buf(), rx));
    }

    fn poll_lib_preview(&mut self) {
        if let Some((path, rx)) = &self.library.loading {
            match rx.try_recv() {
                Ok(Ok(s)) => {
                    let secs = s.data.len() as f32 / self.sample_rate as f32;
                    let path = path.clone();
                    self.ctrl.send(Command::Preview(Some(s)));
                    self.library.previewing = Some((path, Instant::now(), secs));
                    self.library.loading = None;
                }
                Ok(Err(e)) => {
                    self.status = format!("Erreur : {e}");
                    self.library.loading = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => self.library.loading = None,
            }
        }
        if let Some((_, t, secs)) = &self.library.previewing {
            if t.elapsed().as_secs_f32() > *secs {
                self.library.previewing = None;
            }
        }
    }

    /// Bouton ▶ / ■ de pré-écoute d'un son.
    fn preview_button(&mut self, ui: &mut egui::Ui, path: &Path) {
        let playing = self
            .library
            .previewing
            .as_ref()
            .is_some_and(|(p, ..)| p == path);
        let loading = self
            .library
            .loading
            .as_ref()
            .is_some_and(|(p, _)| p == path);
        let label = if playing || loading { "■" } else { "▶" };
        if ui
            .add_sized([22.0, 20.0], egui::Button::new(label).corner_radius(10.0))
            .on_hover_text(if playing {
                "Arrêter l'écoute"
            } else {
                "Écouter"
            })
            .clicked()
        {
            self.toggle_lib_preview(path, ui.ctx());
        }
    }

    /// Ligne d'un son : ▶, puis son nom, qu'on glisse sur une piste.
    fn sound_row(&mut self, ui: &mut egui::Ui, path: &Path, name: &str, extra: Option<String>) {
        ui.horizontal(|ui| {
            self.preview_button(ui, path);
            let id = ui.make_persistent_id(("lib-son", path));
            // Place gardée à droite pour l'info (dossier, pad) : le nom se tronque avant.
            let room = if extra.is_some() {
                (ui.available_width() - 60.0).max(40.0)
            } else {
                ui.available_width()
            };
            let resp = ui
                .scope(|ui| {
                    ui.set_max_width(room);
                    ui.dnd_drag_source(id, LibDrag(path.to_path_buf()), |ui| {
                        ui.add(egui::Label::new(name).truncate().sense(Sense::click()))
                    })
                    .inner
                })
                .inner;
            if let Some(extra) = extra {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.weak(extra);
                });
            }
            let resp = resp.on_hover_text(format!(
                "{}\nGlisse ce son sur une piste de la grille, ou double-clic : le charger sur le pad {}.",
                path.display(),
                self.selected + 1
            ));
            if resp.double_clicked() {
                let pad = self.selected;
                self.load_file(pad, path);
            }
        });
    }

    /// Panneau de gauche.
    pub(super) fn library_ui(&mut self, ui: &mut egui::Ui) {
        self.poll_lib_preview();
        if self.library.previewing.is_some() || self.library.loading.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for (t, label) in [
                (LibTab::Sons, "Sons"),
                (LibTab::Kits, "Kits"),
                (LibTab::Projets, "Projets"),
            ] {
                if ui.selectable_label(self.library.tab == t, label).clicked() {
                    self.library.tab = t;
                    if t == LibTab::Kits {
                        self.library.kits = None;
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button("◀")
                    .on_hover_text("Masquer la bibliothèque")
                    .clicked()
                {
                    self.library.open = false;
                    self.save_prefs();
                }
            });
        });
        ui.separator();
        match self.library.tab {
            LibTab::Sons => self.sounds_tab(ui),
            LibTab::Kits => self.kits_tab(ui),
            LibTab::Projets => self.projects_tab(ui),
        }
    }

    fn sounds_tab(&mut self, ui: &mut egui::Ui) {
        let Some(root) = self.lib_root() else {
            ui.weak("Aucun dossier.");
            return;
        };
        let cwd = self
            .library
            .cwd
            .clone()
            .filter(|c| c.starts_with(&root) && c.is_dir())
            .unwrap_or_else(|| root.clone());
        ui.horizontal(|ui| {
            let up = cwd != root;
            if ui
                .add_enabled(up, egui::Button::new("⬆").small())
                .on_hover_text("Dossier parent")
                .clicked()
            {
                self.library.cwd = cwd.parent().map(Path::to_path_buf);
            }
            ui.add(
                egui::Label::new(egui::RichText::new(format!("📁 {}", file_name(&cwd))).strong())
                    .truncate(),
            )
            .on_hover_text(cwd.display().to_string());
        });
        ui.horizontal(|ui| {
            if ui
                .small_button("Choisir le dossier…")
                .on_hover_text(format!(
                    "Dossier de tes sons (actuellement {}). Il est gardé d'un lancement à l'autre.",
                    root.display()
                ))
                .clicked()
            {
                if let Some(d) = rfd::FileDialog::new().set_directory(&root).pick_folder() {
                    self.library.root = Some(d.clone());
                    self.library.cwd = Some(d);
                    self.library.kits = None;
                    self.save_prefs();
                }
            }
            if ui
                .small_button("⟳")
                .on_hover_text("Relire le dossier")
                .clicked()
            {
                self.library.listed = None;
            }
        });
        ui.add(
            egui::TextEdit::singleline(&mut self.library.filter)
                .hint_text("🔍 Filtrer (cherche aussi dans les sous-dossiers)")
                .desired_width(f32::INFINITY),
        );
        let key = (cwd.clone(), self.library.filter.clone());
        if self.library.listed.as_ref() != Some(&key) {
            self.library.entries = list(&cwd, &self.library.filter);
            self.library.listed = Some(key);
        }
        ui.add_space(2.0);
        let mut enter = None;
        egui::ScrollArea::vertical()
            .id_salt("lib-sons")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let entries = std::mem::take(&mut self.library.entries);
                for e in &entries {
                    if e.is_dir {
                        if ui
                            .add(
                                egui::Button::new(format!("📁 {}", e.name))
                                    .frame(false)
                                    .truncate(),
                            )
                            .clicked()
                        {
                            enter = Some(e.path.clone());
                        }
                    } else {
                        let extra = (!self.library.filter.is_empty())
                            .then(|| {
                                e.path
                                    .parent()
                                    .and_then(|p| p.strip_prefix(&cwd).ok())
                                    .map(|p| p.display().to_string())
                                    .filter(|s| !s.is_empty())
                            })
                            .flatten();
                        self.sound_row(ui, &e.path, &e.name, extra);
                    }
                }
                if entries.is_empty() {
                    ui.weak(if self.library.filter.is_empty() {
                        "Aucun son dans ce dossier."
                    } else {
                        "Aucun son ne correspond."
                    });
                } else if entries.len() >= MAX_FOUND {
                    ui.weak(format!("{MAX_FOUND} premiers résultats seulement."));
                }
                self.library.entries = entries;
            });
        if let Some(d) = enter {
            self.library.cwd = Some(d);
        }
    }

    fn kits_tab(&mut self, ui: &mut egui::Ui) {
        if self.library.kits.is_none() {
            let root = self.lib_root();
            self.library.kits = Some(scan_kits(root.as_deref()));
        }
        ui.weak("Clic : voir le contenu · « Charger » : sur les pads (Cmd+Z pour revenir)");
        ui.add_space(4.0);
        let kits = self.library.kits.take().unwrap_or_default();
        let mut load = None;
        let mut rescan = false;
        egui::ScrollArea::vertical()
            .id_salt("lib-kits")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, k) in kits.iter().enumerate() {
                    let sel = self.library.kit_sel == Some(i);
                    let frame = egui::Frame::new()
                        .fill(if sel {
                            ui.visuals().selection.bg_fill.gamma_multiply(0.25)
                        } else {
                            ui.visuals().faint_bg_color
                        })
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(egui::Margin::same(6));
                    let resp = frame
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                // Aperçu : une case allumée par son, sur une grille 4 × 4.
                                let (r, _) =
                                    ui.allocate_exact_size(egui::vec2(38.0, 38.0), Sense::hover());
                                for j in 0..NUM_PADS {
                                    let (x, y) = ((j % 4) as f32, (3 - j / 4) as f32);
                                    let cell = egui::Rect::from_min_size(
                                        r.min + egui::vec2(x * 9.5, y * 9.5),
                                        egui::vec2(8.0, 8.0),
                                    );
                                    let c = if j < k.files.len() {
                                        Color32::from_rgb(0xf0, 0x8a, 0x24)
                                    } else {
                                        ui.visuals().widgets.inactive.bg_fill
                                    };
                                    ui.painter().rect_filled(cell, 2.0, c);
                                }
                                ui.vertical(|ui| {
                                    ui.add(egui::Label::new(egui::RichText::new(&k.name).strong()).truncate());
                                    ui.weak(format!("{} sons · {}", k.files.len(), k.origin));
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .button("Charger")
                                            .on_hover_text(format!(
                                                "Charge les {} premiers sons de {} sur les pads 1, 2, 3…",
                                                k.files.len().min(NUM_PADS),
                                                k.dir.display()
                                            ))
                                            .clicked()
                                        {
                                            load = Some(k.dir.clone());
                                        }
                                    },
                                );
                            });
                        })
                        .response
                        .interact(Sense::click());
                    if resp.clicked() {
                        self.library.kit_sel = if sel { None } else { Some(i) };
                    }
                    if sel {
                        ui.indent("kit-files", |ui| {
                            for (j, f) in k.files.iter().take(NUM_PADS).enumerate() {
                                let name = file_name(f);
                                self.sound_row(ui, f, &name, Some(format!("pad {}", j + 1)));
                            }
                        });
                    }
                    ui.add_space(4.0);
                }
                ui.separator();
                ui.strong("Enregistrer les pads comme kit");
                let root = self.lib_root();
                ui.weak(match &root {
                    Some(r) => format!("Les sons des pads sont copiés dans un nouveau dossier de {}.", r.display()),
                    None => "Choisis d'abord un dossier dans l'onglet Sons.".into(),
                });
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.library.kit_name)
                            .hint_text("Nom du kit")
                            .desired_width(130.0),
                    );
                    let any = self.pads.iter().any(|p| p.source.is_some());
                    if ui
                        .add_enabled(any && root.is_some(), egui::Button::new("＋ Enregistrer"))
                        .clicked()
                    {
                        if let Some(r) = &root {
                            let name = if self.library.kit_name.trim().is_empty() {
                                "Mon kit".to_string()
                            } else {
                                self.library.kit_name.trim().to_string()
                            };
                            match self.save_pads_as_kit(r, &name) {
                                Ok((dir, n)) => {
                                    self.status = format!("Kit enregistré : {} ({n} sons)", dir.display());
                                    self.library.kit_name.clear();
                                    rescan = true;
                                }
                                Err(e) => self.status = format!("Erreur : {e:#}"),
                            }
                        }
                    }
                });
            });
        // Liste gardée, sauf si un kit vient d'être enregistré : elle sera relue.
        self.library.kits = (!rescan).then_some(kits);
        if let Some(dir) = load {
            self.load_kit(&dir);
        }
    }

    /// Copie le son de chaque pad (zone entière du son d'origine) dans un nouveau dossier
    /// `root/<nom>` : « 01-nom.ext » pour un fichier, WAV pour un son enregistré ou modifié.
    pub(super) fn save_pads_as_kit(
        &self,
        root: &Path,
        name: &str,
    ) -> anyhow::Result<(PathBuf, usize)> {
        let dir = free_dir(root, name);
        std::fs::create_dir_all(&dir)?;
        let mut n = 0;
        for (i, p) in self.pads.iter().enumerate() {
            let Some(src) = &p.source else { continue };
            // « 01_grosse-caisse » → « 01-grosse-caisse » : le numéro du pad, sans doublon.
            let stem = super::safe_name(&p.name);
            let stem = stem
                .trim_start_matches(|c: char| c.is_ascii_digit())
                .trim_start_matches(['_', '-'])
                .to_string();
            let stem = if stem.is_empty() {
                "son".to_string()
            } else {
                stem
            };
            match p.path.as_ref().filter(|f| f.is_file()) {
                Some(f) => {
                    let ext = f.extension().and_then(|x| x.to_str()).unwrap_or("wav");
                    std::fs::copy(f, dir.join(format!("{:02}-{stem}.{ext}", i + 1)))?;
                }
                None => {
                    sample::write_wav_mono(
                        &dir.join(format!("{:02}-{stem}.wav", i + 1)),
                        &src.0,
                        src.1,
                    )?;
                }
            }
            n += 1;
        }
        Ok((dir, n))
    }

    fn projects_tab(&mut self, ui: &mut egui::Ui) {
        if ui.button("📁 Ouvrir un projet…").clicked() {
            self.open_project_dialog();
        }
        ui.add_space(4.0);
        ui.strong("Récents");
        let recent = self.library.recent.clone();
        if recent.is_empty() {
            ui.weak("Les projets que tu ouvres ou enregistres apparaîtront ici.");
        }
        let mut open = None;
        for p in &recent {
            let name = p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let exists = p.is_file();
            let current = self.project_path.as_ref() == Some(p);
            let resp = ui
                .add_enabled(
                    exists,
                    egui::Button::new(if current { format!("● {name}") } else { name })
                        .frame(false)
                        .truncate(),
                )
                .on_hover_text(p.display().to_string())
                .on_disabled_hover_text(format!("Introuvable : {}", p.display()));
            if resp.clicked() {
                open = Some(p.clone());
            }
            if let Some(d) = p.parent() {
                ui.add(
                    egui::Label::new(egui::RichText::new(d.display().to_string()).weak().small())
                        .truncate(),
                );
            }
            ui.add_space(2.0);
        }
        if let Some(p) = open {
            self.open_project(&p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mpc-lib-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn lists_folders_first_then_sounds_and_filters_in_subfolders() {
        let d = tmp("list");
        std::fs::create_dir_all(d.join("Batterie/Caisses")).unwrap();
        sample::write_wav_mono(&d.join("basse.wav"), &[0.0; 100], 44_100).unwrap();
        sample::write_wav_mono(
            &d.join("Batterie/Caisses/Caisse claire.wav"),
            &[0.0; 100],
            44_100,
        )
        .unwrap();
        std::fs::write(d.join("notes.txt"), "x").unwrap();
        let e = list(&d, "");
        let names: Vec<_> = e.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Batterie", "basse.wav"]);
        let e = list(&d, "CAISSE claire");
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].name, "Caisse claire.wav");
        assert!(list(&d, "zzz").is_empty());
        let kits = scan_kits(Some(&d));
        assert!(kits
            .iter()
            .any(|k| k.name == "Caisses" && k.files.len() == 1));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn new_kit_folder_never_overwrites() {
        let d = tmp("free");
        let a = free_dir(&d, "Mon kit");
        std::fs::create_dir_all(&a).unwrap();
        let b = free_dir(&d, "Mon kit");
        assert_ne!(a, b);
        assert!(b.ends_with("Mon kit 2"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
