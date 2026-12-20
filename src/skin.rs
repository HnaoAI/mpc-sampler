//! Habillage de la fenêtre (« skins ») et gros boutons de transport façon MPC.
//!
//! Skins : « Papier » (gris anthracite et sa version claire : traits nets, angles droits,
//! police à chasse fixe, accent orange), gris anthracite, noir et clair. Le choix est gardé dans un petit fichier de
//! réglages (`~/Library/Application Support/MPC Sampler/reglages.json` sur Mac,
//! `~/.config/mpc-sampler/reglages.json` ailleurs).

use std::path::PathBuf;

use eframe::egui::{self, Color32, CornerRadius, Sense, Stroke, Vec2};
use serde::{Deserialize, Serialize};

use crate::machine::Machine;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Skin {
    /// Design « Papier » en gris anthracite : traits clairs, angles droits, accent orange.
    #[default]
    Papier,
    /// Design « Papier » clair : fond blanc cassé, traits noirs.
    PapierClair,
    Anthracite,
    Noir,
    /// Clair, façon boîtier beige des machines de la fin des années 80.
    Clair,
}

/// Couleurs d'un skin.
pub struct Palette {
    /// Fond derrière la grille.
    pub bg: Color32,
    /// Bandeau du haut (transport).
    pub deck: Color32,
    /// Cadre des touches de transport.
    pub well: Color32,
    /// Cases de la grille (temps pairs / impairs).
    pub cell: Color32,
    pub cell_alt: Color32,
    /// Boutons et champs.
    pub widget: Color32,
    pub widget_hover: Color32,
    /// Touches de transport (haut / bas du dégradé) et pictogramme.
    pub key_top: Color32,
    pub key_bottom: Color32,
    pub key_icon: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    /// Couleur d'accent (arcs des boutons, sélection, coups accentués).
    pub accent: Color32,
    /// Encre des traits (design Papier) : contours, notes posées.
    pub ink: Color32,
    /// Arrondi des cadres, en pixels (0 = angles droits).
    pub radius: u8,
    /// Écran LCD : fond et texte.
    pub lcd_bg: Color32,
    pub lcd_text: Color32,
}

const ORANGE: Color32 = Color32::from_rgb(235, 120, 30);
const PAPER_ORANGE: Color32 = Color32::from_rgb(0xff, 0x5a, 0x1f);
const LCD_GREEN: Color32 = Color32::from_rgb(0x9f, 0xb3, 0x6a);
const LCD_GREEN_TEXT: Color32 = Color32::from_rgb(0x1d, 0x26, 0x10);

impl Skin {
    pub const ALL: [Skin; 5] = [
        Skin::Papier,
        Skin::PapierClair,
        Skin::Anthracite,
        Skin::Noir,
        Skin::Clair,
    ];

    pub fn is_light(self) -> bool {
        matches!(self, Skin::Clair | Skin::PapierClair)
    }

    /// Design « Papier » : traits nets, angles droits, police à chasse fixe.
    pub fn is_paper(self) -> bool {
        matches!(self, Skin::Papier | Skin::PapierClair)
    }

    /// Le même design en clair (ou en sombre) : pour le bouton « Thème clair / sombre ».
    pub fn light_dark_twin(self) -> Skin {
        match self {
            Skin::Papier => Skin::PapierClair,
            Skin::PapierClair => Skin::Papier,
            Skin::Anthracite | Skin::Noir => Skin::Clair,
            Skin::Clair => Skin::Anthracite,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Skin::Papier => "Papier anthracite",
            Skin::PapierClair => "Papier clair",
            Skin::Anthracite => "Gris anthracite",
            Skin::Noir => "Noir",
            Skin::Clair => "Clair",
        }
    }

    pub fn palette(self) -> Palette {
        match self {
            Skin::Papier => Palette {
                bg: Color32::from_rgb(0x2b, 0x2d, 0x31),
                deck: Color32::from_rgb(0x2b, 0x2d, 0x31),
                well: Color32::from_rgb(0x23, 0x24, 0x27),
                cell: Color32::from_rgb(0x36, 0x39, 0x3e),
                cell_alt: Color32::from_rgb(0x41, 0x44, 0x4a),
                widget: Color32::from_rgb(0x36, 0x39, 0x3e),
                widget_hover: Color32::from_rgb(0x45, 0x48, 0x4e),
                key_top: Color32::from_rgb(0x36, 0x39, 0x3e),
                key_bottom: Color32::from_rgb(0x36, 0x39, 0x3e),
                key_icon: Color32::from_rgb(0xec, 0xeb, 0xe6),
                text: Color32::from_rgb(0xec, 0xeb, 0xe6),
                text_dim: Color32::from_rgb(0x8b, 0x8d, 0x93),
                accent: PAPER_ORANGE,
                ink: Color32::from_rgb(0xec, 0xeb, 0xe6),
                radius: 0,
                lcd_bg: Color32::from_rgb(0x1c, 0x1d, 0x20),
                lcd_text: PAPER_ORANGE,
            },
            Skin::PapierClair => Palette {
                bg: Color32::from_rgb(0xef, 0xed, 0xe7),
                deck: Color32::from_rgb(0xef, 0xed, 0xe7),
                well: Color32::from_rgb(0xf7, 0xf6, 0xf2),
                cell: Color32::WHITE,
                cell_alt: Color32::from_rgb(0xe8, 0xe5, 0xdc),
                widget: Color32::WHITE,
                widget_hover: Color32::from_rgb(0xf2, 0xef, 0xe8),
                key_top: Color32::WHITE,
                key_bottom: Color32::WHITE,
                key_icon: Color32::from_gray(0x11),
                text: Color32::from_gray(0x11),
                text_dim: Color32::from_rgb(0x8a, 0x87, 0x7e),
                accent: PAPER_ORANGE,
                ink: Color32::from_gray(0x11),
                radius: 0,
                lcd_bg: Color32::from_gray(0x11),
                lcd_text: PAPER_ORANGE,
            },
            Skin::Anthracite => Palette {
                bg: Color32::from_rgb(0x2f, 0x32, 0x35),
                deck: Color32::from_rgb(0x45, 0x49, 0x4e),
                well: Color32::from_rgb(0x3b, 0x3f, 0x43),
                cell: Color32::from_rgb(0x58, 0x5d, 0x63),
                cell_alt: Color32::from_rgb(0x4b, 0x50, 0x55),
                widget: Color32::from_rgb(0x55, 0x59, 0x5e),
                widget_hover: Color32::from_rgb(0x64, 0x69, 0x6f),
                key_top: Color32::from_rgb(0xdd, 0xda, 0xd3),
                key_bottom: Color32::from_rgb(0xb5, 0xb1, 0xa8),
                key_icon: Color32::from_rgb(0x33, 0x33, 0x33),
                text: Color32::from_gray(0xe6),
                text_dim: Color32::from_rgb(0xa8, 0xad, 0xb2),
                accent: ORANGE,
                ink: Color32::from_gray(0xe6),
                radius: 6,
                lcd_bg: LCD_GREEN,
                lcd_text: LCD_GREEN_TEXT,
            },
            Skin::Noir => Palette {
                bg: Color32::from_rgb(0x0b, 0x0b, 0x0c),
                deck: Color32::from_rgb(0x1b, 0x1b, 0x1d),
                well: Color32::from_rgb(0x12, 0x12, 0x13),
                cell: Color32::from_rgb(0x2e, 0x2e, 0x31),
                cell_alt: Color32::from_rgb(0x24, 0x24, 0x26),
                widget: Color32::from_rgb(0x2a, 0x2a, 0x2d),
                widget_hover: Color32::from_rgb(0x38, 0x38, 0x3c),
                key_top: Color32::from_rgb(0x30, 0x30, 0x33),
                key_bottom: Color32::from_rgb(0x1c, 0x1c, 0x1e),
                key_icon: Color32::from_gray(0xdd),
                text: Color32::from_gray(0xe8),
                text_dim: Color32::from_rgb(0x8a, 0x8a, 0x8e),
                accent: ORANGE,
                ink: Color32::from_gray(0xe8),
                radius: 6,
                lcd_bg: LCD_GREEN,
                lcd_text: LCD_GREEN_TEXT,
            },
            Skin::Clair => Palette {
                bg: Color32::from_rgb(0xe9, 0xe6, 0xdf),
                deck: Color32::from_rgb(0xd6, 0xd2, 0xc8),
                well: Color32::from_rgb(0xc4, 0xbf, 0xb4),
                cell: Color32::from_rgb(0xcf, 0xcb, 0xc2),
                cell_alt: Color32::from_rgb(0xdd, 0xd9, 0xd1),
                widget: Color32::from_rgb(0xd9, 0xd5, 0xcc),
                widget_hover: Color32::from_rgb(0xc9, 0xc4, 0xb9),
                key_top: Color32::from_rgb(0xf4, 0xf2, 0xed),
                key_bottom: Color32::from_rgb(0xcc, 0xc8, 0xbe),
                key_icon: Color32::from_rgb(0x33, 0x33, 0x33),
                text: Color32::from_gray(0x22),
                text_dim: Color32::from_rgb(0x6a, 0x66, 0x5e),
                accent: ORANGE,
                ink: Color32::from_gray(0x22),
                radius: 6,
                lcd_bg: LCD_GREEN,
                lcd_text: LCD_GREEN_TEXT,
            },
        }
    }

    /// Applique le skin à toute l'interface egui.
    pub fn apply(self, ctx: &egui::Context) {
        let p = self.palette();
        let mut v = if self.is_light() {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        v.panel_fill = p.bg;
        v.window_fill = p.deck;
        v.extreme_bg_color = p.well;
        v.faint_bg_color = p.cell_alt;
        v.override_text_color = None;
        v.widgets.noninteractive.bg_fill = p.bg;
        v.widgets.noninteractive.weak_bg_fill = p.bg;
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
        v.widgets.inactive.bg_fill = p.widget;
        v.widgets.inactive.weak_bg_fill = p.widget;
        v.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text);
        v.widgets.hovered.bg_fill = p.widget_hover;
        v.widgets.hovered.weak_bg_fill = p.widget_hover;
        v.widgets.active.bg_fill = p.widget_hover;
        v.widgets.active.weak_bg_fill = p.widget_hover;
        v.widgets.open.weak_bg_fill = p.widget_hover;
        v.selection.bg_fill = Color32::from_rgb(0xd0, 0x6a, 0x1e);
        v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        if self.is_paper() {
            // Angles droits et contours nets à l'encre.
            let square = CornerRadius::ZERO;
            let line = p.ink.gamma_multiply(0.35);
            for w in [
                &mut v.widgets.noninteractive,
                &mut v.widgets.inactive,
                &mut v.widgets.hovered,
                &mut v.widgets.active,
                &mut v.widgets.open,
            ] {
                w.corner_radius = square;
                w.expansion = 0.0;
            }
            v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, line);
            v.widgets.inactive.bg_stroke = Stroke::new(1.0, line);
            v.widgets.hovered.bg_stroke = Stroke::new(1.5, p.ink);
            v.widgets.active.bg_stroke = Stroke::new(1.5, p.ink);
            v.widgets.open.bg_stroke = Stroke::new(1.5, p.ink);
            v.window_corner_radius = square;
            v.menu_corner_radius = square;
            v.window_stroke = Stroke::new(1.5, p.ink);
            v.window_shadow = egui::Shadow::NONE;
            v.popup_shadow = egui::Shadow::NONE;
            v.selection.bg_fill = p.accent;
            v.selection.stroke = Stroke::new(1.0, if self.is_light() { p.ink } else { p.bg });
            v.hyperlink_color = p.accent;
        }
        // Les deux thèmes reçoivent le skin et le thème est forcé : sinon eframe suit le thème du
        // Mac au démarrage et le skin choisi disparaît.
        ctx.set_theme(if self.is_light() {
            egui::ThemePreference::Light
        } else {
            egui::ThemePreference::Dark
        });
        ctx.set_visuals_of(egui::Theme::Dark, v.clone());
        ctx.set_visuals_of(egui::Theme::Light, v);
        // Police : à chasse fixe partout pour le design Papier, celle d'egui sinon.
        let paper = self.is_paper();
        ctx.all_styles_mut(|style| {
            let defaults = egui::Style::default().text_styles;
            for (ts, font) in style.text_styles.iter_mut() {
                let size = defaults.get(ts).map_or(font.size, |f| f.size);
                // Un peu plus petite : la chasse fixe est plus large que la police d'egui.
                *font = if paper {
                    egui::FontId::monospace((size * 0.9).round())
                } else {
                    defaults.get(ts).cloned().unwrap_or_else(|| font.clone())
                };
            }
        });
    }

    /// Dossier des réglages de l'app (et de la sauvegarde automatique).
    pub fn settings_dir() -> Option<PathBuf> {
        Self::settings_path().and_then(|p| p.parent().map(|d| d.to_path_buf()))
    }

    fn settings_path() -> Option<PathBuf> {
        let home = std::env::var_os("HOME").map(PathBuf::from)?;
        let dir = if cfg!(target_os = "macos") {
            home.join("Library/Application Support/MPC Sampler")
        } else if let Some(x) = std::env::var_os("XDG_CONFIG_HOME") {
            PathBuf::from(x).join("mpc-sampler")
        } else {
            home.join(".config/mpc-sampler")
        };
        Some(dir.join("reglages.json"))
    }

    /// Skin enregistré lors de la dernière session (gris anthracite par défaut).
    pub fn load() -> Skin {
        Settings::load().skin
    }
}

/// Réglages gardés d'une session à l'autre (skin, machine…).
#[derive(Serialize, Deserialize, Clone)]
pub struct Settings {
    #[serde(default)]
    pub skin: Skin,
    /// Ancienne case « Couleur » : décochée = machine « Neutre » (voir [`Settings::machine`]).
    /// Toujours écrite pour que les anciennes versions relisent les réglages.
    #[serde(default = "yes")]
    pub colour_on: bool,
    #[serde(default)]
    pub machine: Machine,
    /// Repères de temps et de mesure sur la forme d'onde (affichés par défaut).
    #[serde(default = "yes")]
    pub beat_grid: bool,
    /// Bibliothèque (panneau de gauche) : dossier des sons, projets récents, affichée ou non.
    #[serde(default)]
    pub library_dir: Option<PathBuf>,
    #[serde(default)]
    pub recent_projects: Vec<PathBuf>,
    #[serde(default = "yes")]
    pub library_open: bool,
    /// Méthode d'étirement (« Caler le son sur le projet », « Caler et découper »).
    #[serde(default)]
    pub stretch_method: crate::stretch::Methode,
}

pub(crate) fn yes() -> bool {
    true
}

impl Settings {
    /// Machine à utiliser : « Neutre » si l'ancienne case « Couleur » était décochée.
    pub fn machine(&self) -> Machine {
        if self.colour_on {
            self.machine
        } else {
            Machine::Neutre
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            skin: Skin::default(),
            colour_on: true,
            machine: Machine::default(),
            beat_grid: true,
            library_dir: None,
            recent_projects: Vec::new(),
            library_open: true,
            stretch_method: crate::stretch::Methode::default(),
        }
    }
}

impl Settings {
    /// Réglages de la dernière session (valeurs par défaut s'il n'y en a pas).
    pub fn load() -> Settings {
        Skin::settings_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str::<Settings>(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(p) = Skin::settings_path() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(s) = serde_json::to_string_pretty(self) {
                let _ = std::fs::write(p, s);
            }
        }
    }
}

/// Pictogramme d'une touche de transport.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TransportKey {
    Rec,
    Stop,
    Play,
    Pause,
}

impl TransportKey {
    fn label(self) -> &'static str {
        match self {
            TransportKey::Rec => "REC",
            TransportKey::Stop => "STOP",
            TransportKey::Play => "PLAY",
            TransportKey::Pause => "PAUSE",
        }
    }

    fn led(self) -> Color32 {
        match self {
            TransportKey::Rec => Color32::from_rgb(255, 59, 48),
            TransportKey::Stop => Color32::from_rgb(255, 59, 48),
            TransportKey::Play => Color32::from_rgb(71, 224, 106),
            TransportKey::Pause => Color32::from_rgb(255, 196, 40),
        }
    }
}

pub const KEY_SIZE: Vec2 = Vec2::new(78.0, 49.0);

/// Grosse touche de transport : LED au-dessus, touche en relief, nom en dessous.
pub fn transport_key(
    ui: &mut egui::Ui,
    skin: Skin,
    key: TransportKey,
    lit: bool,
) -> egui::Response {
    let p = skin.palette();
    let led_h = 16.0;
    let label_h = 18.0;
    let size = Vec2::new(KEY_SIZE.x, led_h + KEY_SIZE.y + 4.0 + label_h);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter_at(rect.expand(2.0));
    if skin.is_paper() {
        paper_transport_key(&painter, &p, rect, &resp, key, lit, led_h, label_h);
        return resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    // LED
    let led_c = egui::pos2(rect.center().x, rect.top() + 6.0);
    let on = key.led();
    let off = Color32::from_rgb(on.r() / 5, on.g() / 5, on.b() / 5);
    if lit {
        painter.circle_filled(led_c, 9.0, on.gamma_multiply(0.25));
    }
    painter.circle(
        led_c,
        5.0,
        if lit { on } else { off },
        Stroke::new(1.0, Color32::from_black_alpha(120)),
    );
    // Touche
    let pressed = resp.is_pointer_button_down_on();
    let key_rect = egui::Rect::from_min_size(egui::pos2(rect.left(), rect.top() + led_h), KEY_SIZE);
    let shadow = if pressed { 1.0 } else { 4.0 };
    let r = CornerRadius::same(6);
    painter.rect_filled(
        key_rect.translate(Vec2::new(0.0, shadow)),
        r,
        Color32::from_black_alpha(150),
    );
    let face = key_rect.translate(Vec2::new(0.0, if pressed { 3.0 } else { 0.0 }));
    let (top, bottom) = if resp.hovered() && !pressed {
        (
            p.key_top.linear_multiply(1.06),
            p.key_bottom.linear_multiply(1.06),
        )
    } else {
        (p.key_top, p.key_bottom)
    };
    // Dégradé vertical simple : moitié haute claire, moitié basse plus sombre.
    painter.rect_filled(face, r, bottom);
    let upper = egui::Rect::from_min_max(face.min, egui::pos2(face.max.x, face.center().y + 6.0));
    painter.rect_filled(
        upper,
        CornerRadius {
            nw: 6,
            ne: 6,
            sw: 10,
            se: 10,
        },
        top,
    );
    painter.hline(
        face.x_range().shrink(5.0),
        face.top() + 1.0,
        Stroke::new(1.0, Color32::from_white_alpha(50)),
    );
    // Pictogramme
    let c = face.center();
    let icon = p.key_icon;
    match key {
        TransportKey::Rec => {
            painter.circle_filled(c, 8.5, Color32::from_rgb(216, 54, 44));
        }
        TransportKey::Stop => {
            painter.rect_filled(
                egui::Rect::from_center_size(c, Vec2::splat(15.0)),
                CornerRadius::same(1),
                icon,
            );
        }
        TransportKey::Play => {
            let pts = vec![
                c + Vec2::new(-6.0, -9.0),
                c + Vec2::new(10.0, 0.0),
                c + Vec2::new(-6.0, 9.0),
            ];
            painter.add(egui::Shape::convex_polygon(pts, icon, Stroke::NONE));
        }
        TransportKey::Pause => {
            for dx in [-5.5, 5.5] {
                painter.rect_filled(
                    egui::Rect::from_center_size(c + Vec2::new(dx, 0.0), Vec2::new(5.0, 17.0)),
                    CornerRadius::same(1),
                    icon,
                );
            }
        }
    }
    // Nom
    painter.text(
        egui::pos2(rect.center().x, rect.bottom() - label_h / 2.0 + 1.0),
        egui::Align2::CENTER_CENTER,
        key.label(),
        egui::FontId::proportional(11.5),
        p.text,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Touche de transport du design Papier : un rond tracé à l'encre, plein quand il est allumé.
#[allow(clippy::too_many_arguments)]
fn paper_transport_key(
    painter: &egui::Painter,
    p: &Palette,
    rect: egui::Rect,
    resp: &egui::Response,
    key: TransportKey,
    lit: bool,
    led_h: f32,
    label_h: f32,
) {
    let c = egui::pos2(rect.center().x, rect.top() + led_h + KEY_SIZE.y / 2.0 - 2.0);
    let r = 27.0;
    let pressed = resp.is_pointer_button_down_on();
    let (fill, icon) = if lit || pressed {
        (p.ink, p.bg)
    } else if resp.hovered() {
        (p.widget_hover, p.ink)
    } else {
        (p.key_top, p.ink)
    };
    painter.circle(c, r, fill, Stroke::new(1.5, p.ink));
    match key {
        TransportKey::Rec => {
            painter.circle_filled(c, 7.5, p.accent);
        }
        TransportKey::Stop => {
            painter.rect_filled(
                egui::Rect::from_center_size(c, Vec2::splat(13.0)),
                0.0,
                icon,
            );
        }
        TransportKey::Play => {
            let pts = vec![
                c + Vec2::new(-5.0, -8.0),
                c + Vec2::new(9.0, 0.0),
                c + Vec2::new(-5.0, 8.0),
            ];
            painter.add(egui::Shape::convex_polygon(pts, icon, Stroke::NONE));
        }
        TransportKey::Pause => {
            for dx in [-4.5, 4.5] {
                painter.rect_filled(
                    egui::Rect::from_center_size(c + Vec2::new(dx, 0.0), Vec2::new(4.5, 15.0)),
                    0.0,
                    icon,
                );
            }
        }
    }
    painter.text(
        egui::pos2(rect.center().x, rect.bottom() - label_h / 2.0 + 1.0),
        egui::Align2::CENTER_CENTER,
        key.label(),
        egui::FontId::monospace(11.0),
        if lit { p.text } else { p.text_dim },
    );
}

/// Petit écran LCD : vert façon MPC60, ou noir à lettres orange pour le design Papier.
pub fn lcd(ui: &mut egui::Ui, skin: Skin, lines: &[String]) {
    let p = skin.palette();
    let font = egui::FontId::monospace(13.0);
    let line_h = 17.0;
    let size = Vec2::new(214.0, 14.0 + line_h * lines.len() as f32);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    let paper = skin.is_paper();
    let r = CornerRadius::same(if paper { 0 } else { 3 });
    painter.rect_filled(rect, r, p.lcd_bg);
    if !paper {
        painter.rect_stroke(
            rect,
            r,
            Stroke::new(2.0, Color32::from_black_alpha(90)),
            egui::StrokeKind::Inside,
        );
    }
    for (i, l) in lines.iter().enumerate() {
        painter.text(
            egui::pos2(rect.left() + 10.0, rect.top() + 7.0 + line_h * i as f32),
            egui::Align2::LEFT_TOP,
            l,
            font.clone(),
            p.lcd_text,
        );
    }
}

/// Molette graduée de 1 à 127 (vélocité). Se tourne en glissant (le pointeur donne
/// directement l'angle), avec la molette de la souris ou deux doigts sur le trackpad.
/// Renvoie la réponse et `true` si la valeur a changé.
pub fn velocity_knob(
    ui: &mut egui::Ui,
    skin: Skin,
    value: &mut u8,
    caption: &str,
    wheel_acc: &mut f32,
) -> (egui::Response, bool) {
    use std::f32::consts::PI;
    let p = skin.palette();
    let size = Vec2::new(96.0, 87.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let painter = ui.painter_at(rect.expand(2.0));
    let r = 26.0;
    let center = egui::pos2(rect.center().x, rect.top() + 16.0 + r + 2.0);
    // Course de 270° : de 135° (en bas à gauche) à 405° (en bas à droite), sens horaire à l'écran.
    let (a0, sweep) = (0.75 * PI, 1.5 * PI);
    let angle_of = |v: f32| a0 + sweep * (v - 1.0) / 126.0;
    let at = |a: f32, rad: f32| center + Vec2::new(a.cos(), a.sin()) * rad;

    let before = *value;
    // Glisser : la valeur suit l'angle du pointeur autour de la molette.
    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let d = pos - center;
            if d.length() > 4.0 {
                let mut a = d.y.atan2(d.x);
                if a < a0 - 0.25 * PI {
                    a += 2.0 * PI;
                }
                let t = ((a - a0) / sweep).clamp(0.0, 1.0);
                *value = (1.0 + t * 126.0).round() as u8;
            }
        }
    }
    // Molette / trackpad : un cran = 4.
    if resp.hovered() {
        let dy = ui.input(|i| i.smooth_scroll_delta.y + i.smooth_scroll_delta.x);
        if dy != 0.0 {
            ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
            *wheel_acc += dy;
            let steps = (*wheel_acc / 12.0).trunc();
            if steps != 0.0 {
                *wheel_acc -= steps * 12.0;
                *value = (*value as i32 + steps as i32 * 4).clamp(1, 127) as u8;
            }
        }
    }

    // Titre
    painter.text(
        egui::pos2(center.x, rect.top() + 6.0),
        egui::Align2::CENTER_CENTER,
        "VÉLOCITÉ",
        egui::FontId::proportional(10.0),
        p.text_dim,
    );
    // Graduations : un trait tous les 8, plus long tous les 32.
    for v in (0..=128).step_by(8) {
        let v = (v as f32).clamp(1.0, 127.0);
        let a = angle_of(v);
        let major = (v as u32) % 32 == 0 || v == 1.0 || v == 127.0;
        let (inner, outer) = if major {
            (r + 3.0, r + 9.0)
        } else {
            (r + 3.0, r + 6.0)
        };
        painter.line_segment(
            [at(a, inner), at(a, outer)],
            Stroke::new(if major { 1.6 } else { 1.0 }, p.text_dim),
        );
    }
    // Arc de la valeur
    let v = *value as f32;
    let steps = 48;
    let pts: Vec<egui::Pos2> = (0..=steps)
        .map(|i| at(a0 + (angle_of(v) - a0) * i as f32 / steps as f32, r + 1.0))
        .collect();
    painter.add(egui::Shape::line(pts, Stroke::new(3.0, p.accent)));
    // Bouton
    let hot = resp.hovered() || resp.dragged();
    if skin.is_paper() {
        painter.circle(
            center,
            r - 2.0,
            if hot { p.widget_hover } else { p.key_top },
            Stroke::new(1.5, p.ink),
        );
    } else {
        painter.circle_filled(center, r - 2.0, if hot { p.key_top } else { p.key_bottom });
        painter.circle_stroke(
            center,
            r - 2.0,
            Stroke::new(1.0, Color32::from_black_alpha(90)),
        );
    }
    painter.line_segment(
        [at(angle_of(v), 8.0), at(angle_of(v), r - 5.0)],
        Stroke::new(3.0, p.key_icon),
    );
    painter.text(
        center + Vec2::new(0.0, 9.0),
        egui::Align2::CENTER_CENTER,
        format!("{}", *value),
        egui::FontId::monospace(11.0),
        p.key_icon,
    );
    // Légende : ce que la molette règle.
    painter.text(
        egui::pos2(center.x, rect.bottom() - 7.0),
        egui::Align2::CENTER_CENTER,
        caption,
        egui::FontId::proportional(10.0),
        p.text_dim,
    );
    let changed = *value != before;
    (resp, changed)
}

/// Plage du bouton de volume de piste, en dB : tout à gauche = silence, puis −40 dB à +6 dB.
pub const TRACK_VOL_MIN_DB: f32 = -40.0;
pub const TRACK_VOL_MAX_DB: f32 = 6.0;

/// Position du bouton (0 à 1) pour un gain linéaire.
pub fn track_vol_pos(gain: f32) -> f32 {
    if gain <= 1e-4 {
        return 0.0;
    }
    let db = 20.0 * gain.log10();
    ((db - TRACK_VOL_MIN_DB) / (TRACK_VOL_MAX_DB - TRACK_VOL_MIN_DB)).clamp(0.0, 1.0)
}

/// Gain linéaire pour une position du bouton (0 à 1). La position 0 coupe le son.
pub fn track_vol_gain(pos: f32) -> f32 {
    if pos <= 0.0 {
        return 0.0;
    }
    let db = TRACK_VOL_MIN_DB + pos.min(1.0) * (TRACK_VOL_MAX_DB - TRACK_VOL_MIN_DB);
    10f32.powf(db / 20.0)
}

/// Texte du volume en dB (« −∞ » pour le silence).
pub fn track_vol_label(gain: f32) -> String {
    if gain <= 1e-4 {
        "−∞ dB".into()
    } else {
        let db = 20.0 * gain.log10();
        if db.abs() < 0.05 {
            "0 dB".into()
        } else {
            format!("{db:+.1} dB").replace('-', "−")
        }
    }
}

/// Petit bouton rotatif de volume pour une ligne du séquenceur. Glisser vers le haut ou la
/// droite monte le volume, molette = ±1 dB, double-clic = 0 dB. `dimmed` grise la piste coupée.
pub fn track_volume_knob(
    ui: &mut egui::Ui,
    skin: Skin,
    size: Vec2,
    gain: &mut f32,
    dimmed: bool,
    wheel_acc: &mut f32,
) -> (egui::Response, bool) {
    use std::f32::consts::PI;
    let p = skin.palette();
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let before = *gain;
    let mut pos = track_vol_pos(*gain);
    let span = TRACK_VOL_MAX_DB - TRACK_VOL_MIN_DB;

    if resp.double_clicked() {
        *gain = 1.0;
    } else if resp.dragged() {
        let d = resp.drag_delta();
        // 150 px pour toute la course ; Maj = réglage fin.
        let fine = if ui.input(|i| i.modifiers.shift) {
            0.2
        } else {
            1.0
        };
        let delta = (d.x - d.y) / 150.0 * fine;
        if delta != 0.0 {
            pos = (pos + delta).clamp(0.0, 1.0);
            *gain = track_vol_gain(pos);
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
                    TRACK_VOL_MIN_DB - 1.0
                } else {
                    20.0 * gain.log10()
                };
                let db = (db + steps).min(TRACK_VOL_MAX_DB);
                *gain = if db < TRACK_VOL_MIN_DB {
                    0.0
                } else {
                    10f32.powf(db / 20.0)
                };
            }
        }
    }

    let painter = ui.painter_at(rect.expand(1.0));
    let center = rect.center();
    let r = (rect.width().min(rect.height()) * 0.5 - 1.5).max(4.0);
    let (a0, sweep) = (0.75 * PI, 1.5 * PI);
    let at = |a: f32, rad: f32| center + Vec2::new(a.cos(), a.sin()) * rad;
    let t = track_vol_pos(*gain);
    let accent = if dimmed {
        p.text_dim
    } else if *gain > 1.0 + 1e-3 {
        Color32::from_rgb(230, 70, 50)
    } else {
        p.accent
    };
    // Piste de l'arc, puis la valeur.
    let arc = |from: f32, to: f32| -> Vec<egui::Pos2> {
        (0..=24)
            .map(|i| at(a0 + sweep * (from + (to - from) * i as f32 / 24.0), r))
            .collect()
    };
    painter.add(egui::Shape::line(arc(0.0, 1.0), Stroke::new(2.0, p.cell)));
    if t > 0.0 {
        painter.add(egui::Shape::line(arc(0.0, t), Stroke::new(2.0, accent)));
    }
    // Repère 0 dB.
    let unity = -TRACK_VOL_MIN_DB / span;
    painter.circle_filled(at(a0 + sweep * unity, r + 1.5), 1.0, p.text_dim);
    let hot = resp.hovered() || resp.dragged();
    painter.circle_filled(center, r - 3.0, if hot { p.key_top } else { p.key_bottom });
    if skin.is_paper() {
        painter.circle_stroke(center, r - 3.0, Stroke::new(1.0, p.ink));
    }
    painter.line_segment(
        [at(a0 + sweep * t, 1.5), at(a0 + sweep * t, r - 3.5)],
        Stroke::new(1.6, if dimmed { p.text_dim } else { p.key_icon }),
    );
    let changed = (*gain - before).abs() > 1e-6;
    (resp, changed)
}

#[cfg(test)]
mod track_vol_tests {
    use super::*;

    #[test]
    fn position_and_gain_round_trip() {
        assert_eq!(track_vol_pos(0.0), 0.0);
        assert_eq!(track_vol_gain(0.0), 0.0);
        let unity = track_vol_pos(1.0);
        assert!((unity - 40.0 / 46.0).abs() < 1e-5);
        assert!((track_vol_gain(unity) - 1.0).abs() < 1e-4);
        assert!((track_vol_gain(1.0) - 2.0).abs() < 0.01);
        for g in [0.05f32, 0.3, 0.7, 1.0, 1.5] {
            assert!((track_vol_gain(track_vol_pos(g)) - g).abs() < 1e-3 * g.max(1.0));
        }
    }

    #[test]
    fn labels() {
        assert_eq!(track_vol_label(0.0), "−∞ dB");
        assert_eq!(track_vol_label(1.0), "0 dB");
        assert_eq!(track_vol_label(0.5), "−6.0 dB");
    }
}

#[cfg(test)]
mod skin_tests {
    use super::*;

    #[test]
    fn paper_skins_twin_and_default() {
        assert_eq!(Skin::default(), Skin::Papier);
        assert_eq!(Skin::Papier.light_dark_twin(), Skin::PapierClair);
        assert_eq!(Skin::PapierClair.light_dark_twin(), Skin::Papier);
        for sk in Skin::ALL {
            assert_ne!(sk.is_light(), sk.light_dark_twin().is_light(), "{sk:?}");
        }
        assert!(Skin::PapierClair.is_light() && Skin::PapierClair.is_paper());
        assert_eq!(Skin::Papier.palette().radius, 0);
    }

    #[test]
    fn old_settings_keep_their_skin() {
        let s: Settings = serde_json::from_str(r#"{"skin":"Noir"}"#).unwrap();
        assert_eq!(s.skin, Skin::Noir);
        let s: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(s.skin, Skin::Papier);
    }

    #[test]
    fn unticked_colour_becomes_neutre() {
        let s: Settings =
            serde_json::from_str(r#"{"colour_on":false,"machine":"Sp1200"}"#).unwrap();
        assert_eq!(s.machine(), Machine::Neutre);
        let s: Settings = serde_json::from_str(r#"{"machine":"Sp1200"}"#).unwrap();
        assert_eq!(s.machine(), Machine::Sp1200);
        let s: Settings = serde_json::from_str(r#"{"machine":"Neutre"}"#).unwrap();
        assert_eq!(s.machine(), Machine::Neutre);
    }
}
