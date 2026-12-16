//! Habillage de la fenêtre (« skins ») et gros boutons de transport façon MPC.
//!
//! Deux skins : gris anthracite et noir. Le choix est gardé dans un petit fichier de
//! réglages (`~/Library/Application Support/MPC Sampler/reglages.json` sur Mac,
//! `~/.config/mpc-sampler/reglages.json` ailleurs).

use std::path::PathBuf;

use eframe::egui::{self, Color32, CornerRadius, Sense, Stroke, Vec2};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Skin {
    #[default]
    Anthracite,
    Noir,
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
}

impl Skin {
    pub const ALL: [Skin; 2] = [Skin::Anthracite, Skin::Noir];

    pub fn label(self) -> &'static str {
        match self {
            Skin::Anthracite => "Gris anthracite",
            Skin::Noir => "Noir",
        }
    }

    pub fn palette(self) -> Palette {
        match self {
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
            },
        }
    }

    /// Applique le skin à toute l'interface egui.
    pub fn apply(self, ctx: &egui::Context) {
        let p = self.palette();
        let mut v = egui::Visuals::dark();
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
        ctx.set_visuals(v);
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
        Self::settings_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str::<Settings>(&s).ok())
            .map(|s| s.skin)
            .unwrap_or_default()
    }

    pub fn save(self) {
        if let Some(p) = Self::settings_path() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(s) = serde_json::to_string_pretty(&Settings { skin: self }) {
                let _ = std::fs::write(p, s);
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Settings {
    skin: Skin,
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

/// Petit écran LCD vert façon MPC60.
pub fn lcd(ui: &mut egui::Ui, lines: &[String]) {
    let font = egui::FontId::monospace(13.0);
    let line_h = 17.0;
    let size = Vec2::new(214.0, 14.0 + line_h * lines.len() as f32);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(
        rect,
        CornerRadius::same(3),
        Color32::from_rgb(0x9f, 0xb3, 0x6a),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(2.0, Color32::from_black_alpha(90)),
        egui::StrokeKind::Inside,
    );
    for (i, l) in lines.iter().enumerate() {
        painter.text(
            egui::pos2(rect.left() + 10.0, rect.top() + 7.0 + line_h * i as f32),
            egui::Align2::LEFT_TOP,
            l,
            font.clone(),
            Color32::from_rgb(0x1d, 0x26, 0x10),
        );
    }
}
