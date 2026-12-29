//! "Vista Amigable": el documento renderizado como si fuera un libro o una
//! página de lectura, al estilo del modo lectura de Obsidian.

use eframe::egui::{self, FontFamily, FontId, TextStyle};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};

use crate::fonts;
use crate::theme::Palette;

/// Ancho máximo del contenido (en puntos). Es compartido por la Vista Amigable
/// y el editor para que el texto use el mismo espacio en ambos modos.
pub const CONTENT_MAX_WIDTH: f32 = 1040.0;
/// Margen mínimo a cada lado del contenido.
const CONTENT_SIDE_MARGIN: f32 = 28.0;
/// Tamaño del texto del documento.
const READING_SIZE: f32 = 17.5;

/// Ancho de la columna de contenido según el ancho disponible: ocupa todo el
/// espacio útil hasta `CONTENT_MAX_WIDTH`, con un mínimo para ventanas angostas.
pub fn content_width(available: f32) -> f32 {
    (available - CONTENT_SIDE_MARGIN * 2.0).clamp(320.0, CONTENT_MAX_WIDTH)
}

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
    let col_w = content_width(full_w);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ancho_de_contenido_usa_el_espacio_disponible_con_tope() {
        // En ventanas medianas el texto aprovecha casi todo el ancho.
        assert_eq!(content_width(700.0), 644.0);
        assert_eq!(content_width(894.0), 838.0);
        // Llega al máximo y no crece sin límite en pantallas grandes.
        assert_eq!(content_width(1180.0), CONTENT_MAX_WIDTH);
        assert_eq!(content_width(2560.0), CONTENT_MAX_WIDTH);
        // En ventanas muy angostas la columna no colapsa.
        assert_eq!(content_width(300.0), 320.0);
    }
}
