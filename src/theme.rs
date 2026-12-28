//! Paleta de colores y estilos visuales de Pergamino (temas oscuro y claro).
//!
//! El tema oscuro está inspirado en Obsidian: fondos neutros muy oscuros, texto
//! claro suave y un acento violeta. El tema claro imita papel: fondo cálido y
//! tinta oscura.

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Margin, Stroke, TextStyle, Theme, Visuals,
    style::{CodeVisuals, Selection, TextCursorStyle, WidgetVisuals, Widgets},
};

use crate::fonts;

/// Construye un color opaco a partir de un literal `0xRRGGBB`.
const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeKind {
    Dark,
    Light,
}

impl ThemeKind {
    pub fn palette(self) -> &'static Palette {
        match self {
            ThemeKind::Dark => &DARK,
            ThemeKind::Light => &LIGHT,
        }
    }

    pub fn to_egui(self) -> Theme {
        match self {
            ThemeKind::Dark => Theme::Dark,
            ThemeKind::Light => Theme::Light,
        }
    }

    pub fn toggled(self) -> Self {
        match self {
            ThemeKind::Dark => ThemeKind::Light,
            ThemeKind::Light => ThemeKind::Dark,
        }
    }

    /// Etiqueta para el botón que cambia al *otro* tema.
    pub fn switch_label(self) -> &'static str {
        match self {
            ThemeKind::Dark => "Modo claro",
            ThemeKind::Light => "Modo oscuro",
        }
    }

    /// Identificador estable para la caché del resaltador.
    pub fn tag(self) -> u8 {
        match self {
            ThemeKind::Dark => 0,
            ThemeKind::Light => 1,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ThemeKind::Dark => "dark",
            ThemeKind::Light => "light",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "dark" => Some(ThemeKind::Dark),
            "light" => Some(ThemeKind::Light),
            _ => None,
        }
    }
}

/// Todos los colores que usa la aplicación.
pub struct Palette {
    pub is_dark: bool,

    // Superficies
    pub bg: Color32,
    pub bg_panel: Color32,
    pub bg_elevated: Color32,
    pub bg_input: Color32,
    pub bg_hover: Color32,
    pub bg_active: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub shadow: Color32,

    // Texto
    pub text: Color32,
    pub text_strong: Color32,
    pub text_muted: Color32,
    pub text_faint: Color32,

    // Acento
    pub accent: Color32,
    pub accent_strong: Color32,
    pub accent_text: Color32,
    pub link: Color32,
    pub selection_bg: Color32,

    // Editor de código / markdown
    pub code: Color32,
    pub code_bg: Color32,
    pub code_block_fg: Color32,
    pub marker: Color32,
    pub quote: Color32,
    pub hr: Color32,
    pub heading: [Color32; 6],

    // Estados
    pub warn: Color32,
    pub error: Color32,
    pub success: Color32,
}

pub static DARK: Palette = Palette {
    is_dark: true,

    bg: rgb(0x1e1e1e),
    bg_panel: rgb(0x18181a),
    bg_elevated: rgb(0x252528),
    bg_input: rgb(0x27272b),
    bg_hover: rgb(0x2e2e34),
    bg_active: rgb(0x3a3a43),
    border: rgb(0x2e2e33),
    border_strong: rgb(0x3f3f48),
    shadow: Color32::from_rgba_premultiplied(0, 0, 0, 140),

    text: rgb(0xd8d8de),
    text_strong: rgb(0xf5f2ff),
    text_muted: rgb(0x9a9aa6),
    text_faint: rgb(0x686874),

    accent: rgb(0xa882ff),
    accent_strong: rgb(0x8b5cf6),
    accent_text: rgb(0xffffff),
    link: rgb(0x82aaff),
    selection_bg: rgb(0x4b3f86),

    code: rgb(0xe8b36a),
    code_bg: rgb(0x2b2b31),
    code_block_fg: rgb(0xc9d3e3),
    marker: rgb(0x7e7e8e),
    quote: rgb(0xa9a9b8),
    hr: rgb(0x4c4c58),
    heading: [
        rgb(0xc9a8ff),
        rgb(0xb597ff),
        rgb(0xa09cff),
        rgb(0x8fb8ff),
        rgb(0x86cdf2),
        rgb(0x9aa3b2),
    ],

    warn: rgb(0xf0b35e),
    error: rgb(0xff6b6b),
    success: rgb(0x7ee787),
};

pub static LIGHT: Palette = Palette {
    is_dark: false,

    bg: rgb(0xfbfaf7),
    bg_panel: rgb(0xf2f0ea),
    bg_elevated: rgb(0xffffff),
    bg_input: rgb(0xf0ede6),
    bg_hover: rgb(0xe9e5dc),
    bg_active: rgb(0xddd8cc),
    border: rgb(0xe2ddd2),
    border_strong: rgb(0xcfc8ba),
    shadow: Color32::from_rgba_premultiplied(40, 30, 10, 40),

    text: rgb(0x2f2c28),
    text_strong: rgb(0x120f0c),
    text_muted: rgb(0x7a756c),
    text_faint: rgb(0xaaa398),

    accent: rgb(0x7c3aed),
    accent_strong: rgb(0x6d28d9),
    accent_text: rgb(0xffffff),
    link: rgb(0x2563eb),
    selection_bg: rgb(0xd3c6f7),

    code: rgb(0xb45309),
    code_bg: rgb(0xf0ebe0),
    code_block_fg: rgb(0x3c3a36),
    marker: rgb(0xb0a99d),
    quote: rgb(0x6f6a62),
    hr: rgb(0xcac4b7),
    heading: [
        rgb(0x6d28d9),
        rgb(0x7c3aed),
        rgb(0x4f46e5),
        rgb(0x2563eb),
        rgb(0x0e7490),
        rgb(0x6b7280),
    ],

    warn: rgb(0xb45309),
    error: rgb(0xc81e1e),
    success: rgb(0x15803d),
};

/// Instala fuentes y estilos (oscuro y claro) en el contexto de egui.
pub fn install(ctx: &egui::Context) {
    fonts::install(ctx);

    install_style(ctx, Theme::Dark, &DARK);
    install_style(ctx, Theme::Light, &LIGHT);
}

fn install_style(ctx: &egui::Context, theme: Theme, p: &Palette) {
    let mut style = (*ctx.style_of(theme)).clone();

    style.visuals = visuals(p);
    style.url_in_tooltip = true;

    // Tipografía de la interfaz. El cuerpo (Body) es el texto de controles y
    // pestañas; la Vista Amigable sobrescribe su propio Body localmente.
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Body,
        FontId::new(13.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(13.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(13.0, FontFamily::Monospace),
    );
    // Los títulos de la Vista Amigable derivan su tamaño de Heading y Body.
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(36.0, FontFamily::Name(fonts::FAM_SERIF_BOLD.into())),
    );

    // Espaciado general
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.interact_size = egui::vec2(40.0, 28.0);
    style.spacing.window_margin = Margin::same(16);
    style.spacing.menu_margin = Margin::same(8);
    // Barra de desplazamiento flotante y discreta, como en Obsidian.
    style.spacing.scroll.floating = true;

    ctx.set_style_of(theme, style);
}

fn visuals(p: &Palette) -> Visuals {
    let mut v = if p.is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    v.dark_mode = p.is_dark;
    v.override_text_color = Some(p.text);
    v.weak_text_color = Some(p.text_muted);
    v.hyperlink_color = p.link;

    v.faint_bg_color = p.bg_input;
    v.extreme_bg_color = p.bg;
    v.text_edit_bg_color = Some(p.bg);
    v.panel_fill = p.bg;

    v.window_fill = p.bg_elevated;
    v.window_stroke = Stroke::new(1.0, p.border_strong);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_shadow = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 24,
        spread: 0,
        color: p.shadow,
    };
    v.popup_shadow = egui::epaint::Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: p.shadow,
    };

    v.selection = Selection {
        bg_fill: p.selection_bg,
        stroke: Stroke::new(1.0, p.accent),
    };

    v.warn_fg_color = p.warn;
    v.error_fg_color = p.error;

    // Código en línea (RichText::code en la Vista Amigable)
    v.code = CodeVisuals {
        bg_color: p.code_bg,
        stroke: Stroke::NONE,
        text_color: Some(p.code),
        corner_radius: CornerRadius::same(4),
        margin: Margin::symmetric(4, 1),
    };

    // Cursor de texto con el color de acento
    v.text_cursor = TextCursorStyle {
        stroke: Stroke::new(2.0, p.accent),
        ..Default::default()
    };

    // `strong_text_color()` (negritas y títulos de la Vista Amigable) devuelve el
    // color del estado `active`; por eso lo pintamos con el blanco cálido del tema.
    v.widgets = Widgets {
        noninteractive: WidgetVisuals {
            bg_fill: p.bg,
            weak_bg_fill: p.bg,
            bg_stroke: Stroke::new(1.0, p.border),
            fg_stroke: Stroke::new(1.0, p.text),
            corner_radius: CornerRadius::same(6),
            expansion: 0.0,
        },
        inactive: WidgetVisuals {
            bg_fill: p.bg_input,
            weak_bg_fill: Color32::TRANSPARENT,
            bg_stroke: Stroke::NONE,
            fg_stroke: Stroke::new(1.0, p.text),
            corner_radius: CornerRadius::same(6),
            expansion: 0.0,
        },
        hovered: WidgetVisuals {
            bg_fill: p.bg_hover,
            weak_bg_fill: p.bg_hover,
            bg_stroke: Stroke::NONE,
            fg_stroke: Stroke::new(1.0, p.text_strong),
            corner_radius: CornerRadius::same(6),
            expansion: 0.0,
        },
        active: WidgetVisuals {
            bg_fill: p.bg_active,
            weak_bg_fill: p.bg_active,
            bg_stroke: Stroke::NONE,
            fg_stroke: Stroke::new(1.0, p.text_strong),
            corner_radius: CornerRadius::same(6),
            expansion: 0.0,
        },
        open: WidgetVisuals {
            bg_fill: p.bg_hover,
            weak_bg_fill: p.bg_hover,
            bg_stroke: Stroke::NONE,
            fg_stroke: Stroke::new(1.0, p.text),
            corner_radius: CornerRadius::same(6),
            expansion: 0.0,
        },
    };

    v
}
