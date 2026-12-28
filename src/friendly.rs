//! "Vista Amigable": el documento renderizado como si fuera un libro o una
//! página de lectura, al estilo del modo lectura de Obsidian.

use eframe::egui::{self, FontFamily, FontId, TextStyle};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};

use crate::fonts;
use crate::theme::Palette;

/// Ancho máximo de la columna de lectura (en puntos).
const READING_WIDTH: f32 = 760.0;
/// Tamaño del texto del documento.
const READING_SIZE: f32 = 17.5;

/// Dibuja el Markdown renderizado en una columna centrada y legible.
pub fn show(ui: &mut egui::Ui, text: &str, cache: &mut CommonMarkCache, p: &Palette) {
    // Tipografía de documento solo dentro de esta vista: serif (Georgia) para
    // el cuerpo; los títulos derivan de TextStyle::Body y TextStyle::Heading.
    ui.style_mut().text_styles.insert(
        TextStyle::Body,
        FontId::new(READING_SIZE, FontFamily::Name(fonts::FAM_SERIF.into())),
    );
    // Un poco más de aire entre bloques que en la interfaz.
    ui.style_mut().spacing.item_spacing.y = 9.0;

    if text.trim().is_empty() {
        empty_placeholder(ui, p);
        return;
    }

    let full_w = ui.available_width();
    let col_w = (full_w - 96.0).clamp(320.0, READING_WIDTH);
    let pad = ((full_w - col_w) / 2.0).max(24.0);

    ui.add_space(34.0);
    ui.horizontal(|ui| {
        ui.add_space(pad);
        ui.vertical(|ui| {
            ui.set_width(col_w);
            CommonMarkViewer::new()
                .max_image_width(Some(col_w as usize))
                .show(ui, cache, text);
        });
    });
}

fn empty_placeholder(ui: &mut egui::Ui, p: &Palette) {
    ui.add_space(120.0);
    ui.vertical_centered(|ui| {
        ui.label(
            egui::RichText::new("Este documento está vacío")
                .size(18.0)
                .color(p.text_muted),
        );
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new("Pasá a «Editar» (Ctrl+E) para empezar a escribir.")
                .size(13.5)
                .color(p.text_faint),
        );
    });
}
