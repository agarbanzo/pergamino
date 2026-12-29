//! Vista de edición: el editor de texto en modo nativo con resaltado de marks.

use eframe::egui::{self, FontFamily, FontId, Margin};

use crate::highlight::Highlighter;
use crate::theme::Palette;

/// Muestra el `TextEdit` multilínea con el resaltado de Markdown aplicado.
///
/// `tab_id` da a cada pestaña su propio estado de edición (cursor, selección e
/// historial de deshacer). `min_height` permite que el área de clic cubra toda
/// la ventana aunque el documento sea corto. Devuelve el `TextEditOutput` para
/// poder enfocar el editor o desplazarse hasta una posición del texto.
pub fn show(
    ui: &mut egui::Ui,
    text: &mut String,
    highlighter: &mut Highlighter,
    p: &Palette,
    theme_tag: u8,
    tab_id: u64,
    min_height: f32,
) -> egui::text_edit::TextEditOutput {
    let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
        // Reservamos unos píxeles para que el cursor no quede pegado al borde.
        highlighter.layout(ui, buf.as_str(), (wrap_width - 6.0).max(80.0), p, theme_tag)
    };

    let edit = egui::TextEdit::multiline(text)
        .id(egui::Id::unique("pergamino_editor").with(tab_id))
        .frame(egui::Frame::NONE)
        .margin(Margin::symmetric(0, 10))
        .desired_width(f32::INFINITY)
        .min_size(egui::vec2(0.0, min_height.max(120.0)))
        .font(FontId::new(15.5, FontFamily::Proportional))
        .text_color(p.text)
        .background_color(egui::Color32::TRANSPARENT)
        .lock_focus(false)
        .layouter(&mut layouter);

    edit.show(ui)
}
