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
///
/// `render_text` es el texto con las anclas `{#pg-hN}` que prepara
/// [`crate::outline::render_text`]. Si `scroll_to` trae un ancla, la vista se
/// desplaza hasta ese título en este mismo cuadro (navegación desde el
/// esquema lateral). `viewer_id` identifica esta vista dentro de la caché.
pub fn show(
    ui: &mut egui::Ui,
    render_text: &str,
    scroll_to: Option<&str>,
    viewer_id: egui::Id,
    cache: &mut CommonMarkCache,
    p: &Palette,
) {
    // Tipografía de documento solo dentro de esta vista: serif (Georgia) para
    // el cuerpo; los títulos derivan de TextStyle::Body y TextStyle::Heading.
    ui.style_mut().text_styles.insert(
        TextStyle::Body,
        FontId::new(READING_SIZE, FontFamily::Name(fonts::FAM_SERIF.into())),
    );
    // Un poco más de aire entre bloques que en la interfaz.
    ui.style_mut().spacing.item_spacing.y = 9.0;

    let body = strip_frontmatter(render_text);
    if body.trim().is_empty() {
        empty_placeholder(ui, p);
        return;
    }

    let full_w = ui.available_width();
    let col_w = content_width(full_w);
    let pad = ((full_w - col_w) / 2.0).max(24.0);

    if let Some(anchor) = scroll_to {
        cache.scroll_to_heading(&viewer_id, Some(anchor.to_owned()));
    }

    // Mismos colores de coincidencias de búsqueda que en el editor.
    let (match_bg, active_bg) = crate::highlight::search_colors(p);

    ui.add_space(34.0);
    ui.horizontal(|ui| {
        ui.add_space(pad);
        ui.vertical(|ui| {
            ui.set_width(col_w);
            CommonMarkViewer::new()
                .max_image_width(Some(col_w as usize))
                // Las anclas `{#id}` permiten saltar a un título con
                // `CommonMarkCache::scroll_to_heading`.
                .enable_scroll_to_heading(true)
                .search_match_color(match_bg)
                .search_active_match_color(active_bg)
                .show_with_id(viewer_id, ui, cache, body);
        });
    });
}

/// Quita el frontmatter YAML inicial (`---` … `---` o `...`) antes de renderizar.
///
/// `pulldown-cmark` no reconoce el frontmatter: sin esto, el bloque se ve como
/// una regla horizontal seguida de un título gigante con todos los metadatos.
/// Si el documento no empieza con un bloque de frontmatter cerrado, se devuelve
/// el texto tal cual.
pub fn strip_frontmatter(text: &str) -> &str {
    let Some(after_open) = text.strip_prefix("---") else {
        return text;
    };
    let rest = if let Some(r) = after_open.strip_prefix('\n') {
        r
    } else if let Some(r) = after_open.strip_prefix("\r\n") {
        r
    } else {
        return text;
    };

    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        let trimmed = line.trim_end();
        if trimmed == "---" || trimmed == "..." {
            return &rest[offset + line.len()..];
        }
        offset += line.len();
    }
    text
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

    #[test]
    fn quita_frontmatter_yaml_inicial() {
        let doc = "---\ntitle: Hola\ntags: [a, b]\n---\n\n# Título\n\nTexto\n";
        assert_eq!(strip_frontmatter(doc), "\n# Título\n\nTexto\n");

        // Cierre con puntos suspensivos y sin línea en blanco intermedia.
        let doc = "---\na: 1\n...\nCuerpo";
        assert_eq!(strip_frontmatter(doc), "Cuerpo");

        // Frontmatter con CRLF (por si el texto no viene normalizado).
        let doc = "---\r\na: 1\r\n---\r\nCuerpo";
        assert_eq!(strip_frontmatter(doc), "Cuerpo");

        // Sin frontmatter no se toca nada.
        let doc = "# Título\n\n---\n\nOtra sección";
        assert_eq!(strip_frontmatter(doc), doc);

        // Una regla horizontal al inicio (sin cierre) es contenido normal.
        let doc = "---\n\nSolo una regla";
        assert_eq!(strip_frontmatter(doc), doc);

        // Bloque sin cerrar: se deja tal cual.
        let doc = "---\ntitle: Hola\n# Título";
        assert_eq!(strip_frontmatter(doc), doc);

        // Un documento que es solo frontmatter queda vacío.
        let doc = "---\ntitle: Hola\n---\n";
        assert!(strip_frontmatter(doc).trim().is_empty());
    }

    #[test]
    fn ejemplo_del_repo_conserva_el_contenido_tras_el_frontmatter() {
        let src = include_str!("../docs/ejemplo.md");
        let body = strip_frontmatter(src);
        assert!(!body.starts_with("---"));
        assert!(body.contains("# Pergamino"));
        assert!(!body.contains("title: Ejemplo de Pergamino"));
    }
}
