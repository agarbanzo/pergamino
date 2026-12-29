//! Controles dibujados a mano para conseguir el aspecto de Obsidian:
//! botones planos con hover suave, control segmentado, filas de archivos, etc.

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Painter, Pos2, Rect, Response,
    Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::fonts;
use crate::theme::Palette;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// Botón plano: fondo transparente, se ilumina al pasar el mouse.
    Ghost,
    /// Botón plano en estado «activo» (alternable encendido): fondo tenue y
    /// texto con el color de acento.
    GhostActive,
    /// Acción secundaria: fondo tenue y borde visible.
    Secondary,
    /// Acción principal: fondo violeta y texto blanco.
    Primary,
    /// Acción destructiva: texto rojizo con borde tenue.
    Danger,
}

/// Botón con etiqueta de texto, alto fijo (30 px).
pub fn button(ui: &mut Ui, p: &Palette, label: &str, enabled: bool, kind: ButtonKind) -> Response {
    button_sized(ui, p, label, enabled, kind, ButtonSize::Normal)
}

/// Botón grande de ancho fijo para las acciones destacadas de la bienvenida.
pub fn action_button(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    enabled: bool,
    kind: ButtonKind,
    width: f32,
) -> Response {
    button_sized(ui, p, label, enabled, kind, ButtonSize::Wide(width))
}

enum ButtonSize {
    Normal,
    Wide(f32),
}

fn button_sized(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    enabled: bool,
    kind: ButtonKind,
    button_size: ButtonSize,
) -> Response {
    let (fixed_width, height, font_size) = match button_size {
        ButtonSize::Normal => (None, 30.0, 13.5),
        ButtonSize::Wide(width) => (Some(width), 42.0, 14.5),
    };

    let font = FontId::new(font_size, FontFamily::Proportional);

    let measure_color = match kind {
        ButtonKind::Primary => p.accent_text,
        ButtonKind::Danger => {
            if enabled {
                p.error
            } else {
                p.text_faint
            }
        }
        ButtonKind::Ghost | ButtonKind::Secondary => p.text,
        ButtonKind::GhostActive => p.accent,
    };
    let measured = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), measure_color);
    let width = fixed_width.unwrap_or((measured.size().x + 26.0).max(44.0));
    let size = Vec2::new(width, height);

    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);

    if ui.is_rect_visible(rect) {
        let hovered = enabled && response.hovered();
        let pressed = enabled && response.is_pointer_button_down_on();
        let radius = CornerRadius::same(if height > 34.0 { 9 } else { 7 });

        match kind {
            ButtonKind::Primary => {
                let fill = if pressed {
                    p.accent_strong
                } else if hovered {
                    p.accent
                } else {
                    p.accent_strong
                };
                ui.painter().rect_filled(rect, radius, fill);
            }
            ButtonKind::Secondary => {
                let fill = if pressed {
                    p.bg_active
                } else if hovered {
                    p.bg_hover
                } else {
                    p.bg_input
                };
                let stroke_color = if hovered {
                    p.accent.gamma_multiply(0.65)
                } else if pressed {
                    p.accent
                } else {
                    p.border_strong
                };
                ui.painter().rect_filled(rect, radius, fill);
                ui.painter().rect_stroke(
                    rect,
                    radius,
                    Stroke::new(1.0, stroke_color),
                    StrokeKind::Inside,
                );
            }
            ButtonKind::Danger => {
                if pressed {
                    ui.painter().rect_filled(rect, radius, p.bg_active);
                } else if hovered {
                    ui.painter().rect_filled(rect, radius, p.bg_hover);
                }
                let stroke_color = if enabled {
                    p.error.gamma_multiply(0.55)
                } else {
                    p.border
                };
                ui.painter().rect_stroke(
                    rect,
                    radius,
                    Stroke::new(1.0, stroke_color),
                    StrokeKind::Inside,
                );
            }
            ButtonKind::Ghost => {
                if pressed {
                    ui.painter().rect_filled(rect, radius, p.bg_active);
                } else if hovered {
                    ui.painter().rect_filled(rect, radius, p.bg_hover);
                }
            }
            ButtonKind::GhostActive => {
                let fill = if hovered { p.bg_hover } else { p.bg_active };
                ui.painter().rect_filled(rect, radius, fill);
            }
        }

        let text_color = match kind {
            ButtonKind::Primary => p.accent_text,
            ButtonKind::Danger => {
                if enabled {
                    p.error
                } else {
                    p.text_faint
                }
            }
            ButtonKind::Ghost | ButtonKind::Secondary => {
                if !enabled {
                    p.text_faint
                } else if hovered {
                    p.text_strong
                } else {
                    p.text
                }
            }
            ButtonKind::GhostActive => p.accent,
        };
        let galley = ui
            .painter()
            .layout_no_wrap(label.to_owned(), font, text_color);
        let pos = rect.center() - galley.size() / 2.0;
        ui.painter().galley(pos, galley, text_color);
    }

    if enabled && response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response
}

/// Control segmentado tipo Obsidian: `[ Editar | Vista Amigable ]`.
/// Devuelve `Some(indice)` si se hizo clic en una opción.
pub fn segmented(
    ui: &mut Ui,
    p: &Palette,
    items: &[(&str, &str)],
    selected: usize,
) -> Option<usize> {
    let font = FontId::new(13.0, FontFamily::Proportional);
    let font_selected = FontId::new(13.0, FontFamily::Name(fonts::FAM_BOLD.into()));
    let pad_x = 14.0;
    let seg_h = 26.0;
    let gap = 2.0;
    let min_seg_w = 74.0;

    let widths: Vec<f32> = items
        .iter()
        .map(|(label, _)| {
            let g = ui
                .painter()
                .layout_no_wrap((*label).to_owned(), font.clone(), p.text);
            (g.size().x + pad_x * 2.0).max(min_seg_w)
        })
        .collect();
    let total_w: f32 = widths.iter().sum::<f32>() + gap * 2.0;

    let (rect, _) = ui.allocate_exact_size(Vec2::new(total_w, seg_h + gap * 2.0), Sense::hover());
    let outer_radius = CornerRadius::same(9);
    ui.painter().rect_filled(rect, outer_radius, p.bg_input);
    ui.painter().rect_stroke(
        rect,
        outer_radius,
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );

    let mut clicked = None;
    let mut x = rect.left() + gap;
    for (i, (label, tip)) in items.iter().enumerate() {
        let seg = Rect::from_min_size(pos2(x, rect.top() + gap), vec2(widths[i], seg_h));
        x += widths[i];

        let resp = ui
            .interact(seg, ui.scope_id().with(("pg-seg", *label)), Sense::click())
            .on_hover_text(*tip);
        let is_selected = i == selected;
        let hovered = resp.hovered();

        if is_selected {
            ui.painter()
                .rect_filled(seg, CornerRadius::same(7), p.accent_strong);
        } else if hovered {
            ui.painter()
                .rect_filled(seg, CornerRadius::same(7), p.bg_hover);
        }

        let text_color = if is_selected {
            p.accent_text
        } else if hovered {
            p.text_strong
        } else {
            p.text_muted
        };
        let galley = ui.painter().layout_no_wrap(
            (*label).to_owned(),
            if is_selected {
                font_selected.clone()
            } else {
                font.clone()
            },
            text_color,
        );
        let pos = seg.center() - galley.size() / 2.0;
        ui.painter().galley(pos, galley, text_color);

        if hovered {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            clicked = Some(i);
        }
    }

    clicked
}

/// Ficha de pestaña dibujada a mano para la barra de pestañas.
///
/// Devuelve la respuesta de la ficha (clic = seleccionar) y `true` si se hizo
/// clic en la «×» de cerrar. `key` identifica la pestaña para los ids de egui.
pub fn tab(
    ui: &mut Ui,
    p: &Palette,
    key: u64,
    label: &str,
    dirty: bool,
    active: bool,
) -> (Response, bool) {
    let font = FontId::new(13.0, FontFamily::Proportional);
    let font_active = FontId::new(13.0, FontFamily::Name(fonts::FAM_BOLD.into()));
    let max_label_w = 168.0;
    let dot_w = if dirty { 11.0 } else { 0.0 };
    let close_w = 22.0;

    // Se mide con la negrita (la más ancha) para que el ancho no salte al activar.
    let shown = elide_end(label, 26);
    let measured = ui
        .painter()
        .layout_no_wrap(shown.clone(), font_active.clone(), p.text);
    let text_w = measured.size().x.min(max_label_w);
    let width = (12.0 + text_w + dot_w + 4.0 + close_w + 4.0).clamp(96.0, 240.0);

    let (rect, resp) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    let hovered = resp.hovered();

    // La ficha llega hasta el borde inferior de la barra para que la pestaña
    // activa se funda con el fondo del contenido.
    let tab_rect = Rect::from_min_max(pos2(rect.left(), rect.top() + 4.0), rect.max);
    let radius = CornerRadius {
        nw: 9,
        ne: 9,
        sw: 0,
        se: 0,
    };

    if active {
        ui.painter().rect_filled(tab_rect, radius, p.bg);
        // Hilo de acento en el borde superior de la pestaña activa.
        ui.painter().hline(
            (tab_rect.left() + 10.0)..=(tab_rect.right() - 10.0),
            tab_rect.top() + 1.0,
            Stroke::new(1.6, p.accent),
        );
    } else if hovered {
        ui.painter().rect_filled(tab_rect, radius, p.bg_hover);
    }

    let text_color = if active {
        p.text_strong
    } else if hovered {
        p.text
    } else {
        p.text_muted
    };
    let used_font = if active { font_active } else { font };
    let galley = ui.painter().layout_no_wrap(shown, used_font, text_color);
    let cy = tab_rect.center().y;
    let tx = rect.left() + 12.0;
    let tg = galley.size();
    ui.painter()
        .galley(pos2(tx, cy - tg.y / 2.0), galley, text_color);

    // Punto de «sin guardar».
    if dirty {
        ui.painter()
            .circle_filled(pos2(tx + text_w + 7.0, cy), 3.0, p.warn);
    }

    // Botón de cerrar («×»).
    let close_rect = Rect::from_center_size(pos2(rect.right() - 15.0, cy), vec2(18.0, 18.0));
    let close_resp = ui.interact(
        close_rect,
        ui.scope_id().with(("pg_tab_close", key)),
        Sense::click(),
    );
    let close_hovered = close_resp.hovered();
    if close_hovered {
        ui.painter()
            .rect_filled(close_rect, CornerRadius::same(5), p.bg_active);
    }
    let x_color = if close_hovered {
        p.text_strong
    } else if active {
        p.text_muted
    } else {
        p.text_faint
    };
    let c = close_rect.center();
    let arm = 3.6;
    let stroke = Stroke::new(1.5, x_color);
    ui.painter().line_segment(
        [pos2(c.x - arm, c.y - arm), pos2(c.x + arm, c.y + arm)],
        stroke,
    );
    ui.painter().line_segment(
        [pos2(c.x - arm, c.y + arm), pos2(c.x + arm, c.y - arm)],
        stroke,
    );

    if hovered || close_hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    (resp, close_resp.clicked())
}

/// Separador vertical fino para la barra de herramientas.
pub fn vseparator(ui: &mut Ui, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(vec2(17.0, 22.0), Sense::hover());
    let x = rect.center().x;
    ui.painter().line_segment(
        [pos2(x, rect.top() + 2.0), pos2(x, rect.bottom() - 2.0)],
        Stroke::new(1.0, p.border_strong),
    );
}

/// Fila clicable para la lista de archivos recientes.
pub fn file_row(ui: &mut Ui, p: &Palette, name: &str, subtitle: &str, width: f32) -> Response {
    let height = 46.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), p.bg_hover);
    }

    let name_chars = ((width - 28.0) / 7.2).max(8.0) as usize;
    let sub_chars = ((width - 28.0) / 6.0).max(8.0) as usize;
    let name_text = elide_end(name, name_chars);
    let sub_text = elide_start(subtitle, sub_chars);

    let name_font = FontId::new(13.5, FontFamily::Name(fonts::FAM_BOLD.into()));
    let sub_font = FontId::new(11.5, FontFamily::Proportional);

    ui.painter().text(
        pos2(rect.left() + 14.0, rect.top() + 13.0),
        Align2::LEFT_CENTER,
        &name_text,
        name_font,
        if hovered { p.text_strong } else { p.text },
    );
    ui.painter().text(
        pos2(rect.left() + 14.0, rect.top() + 32.0),
        Align2::LEFT_CENTER,
        &sub_text,
        sub_font,
        p.text_muted,
    );

    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

/// Fila del esquema lateral (un título del documento).
///
/// La jerarquía se ve por la sangría y el peso de la tipografía: H1 en negrita
/// destacada, H2 normal, H3–H6 atenuados. Devuelve la respuesta (clic =
/// navegar a ese título).
pub fn outline_row(ui: &mut Ui, p: &Palette, level: u8, text: &str, width: f32) -> Response {
    let level = level.clamp(1, 6);
    let height = 27.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let hovered = resp.hovered();

    if hovered {
        ui.painter().rect_filled(
            rect.shrink2(vec2(4.0, 1.0)),
            CornerRadius::same(6),
            p.bg_hover,
        );
    }

    let indent = 14.0 + (level as f32 - 1.0) * 12.0;
    let font = match level {
        1 => FontId::new(13.0, FontFamily::Name(fonts::FAM_BOLD.into())),
        2 => FontId::new(12.5, FontFamily::Proportional),
        _ => FontId::new(12.0, FontFamily::Proportional),
    };
    let color = if hovered && level > 1 {
        p.text_strong
    } else {
        match level {
            1 => p.text_strong,
            2 => p.text,
            _ => p.text_muted,
        }
    };

    let avail = (width - indent - 10.0).max(24.0);
    let shown = elide_to_width(ui, text, &font, avail, color);
    let galley = ui.painter().layout_no_wrap(shown, font, color);
    let pos = pos2(
        rect.left() + indent,
        rect.center().y - galley.size().y / 2.0,
    );
    ui.painter().galley(pos, galley, color);

    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

/// Recorta `text` con puntos suspensivos para que ocupe como máximo `max_width`
/// píxeles (mide el ancho real con la tipografía indicada).
fn elide_to_width(ui: &Ui, text: &str, font: &FontId, max_width: f32, color: Color32) -> String {
    let measure = |s: String| ui.painter().layout_no_wrap(s, font.clone(), color);
    let full = measure(text.to_owned());
    let full_w = full.size().x;
    if full_w <= max_width {
        return text.to_owned();
    }
    let total = text.chars().count();
    let avg = (full_w / total as f32).max(1.0);
    let mut keep = total.saturating_sub(1);
    loop {
        let candidate = elide_end(text, keep + 1); // `keep` caracteres + «…»
        let w = measure(candidate.clone()).size().x;
        if w <= max_width || keep <= 1 {
            return candidate;
        }
        // Estimar cuántos caracteres sobran según el exceso medido.
        let drop = (((w - max_width) / avg).ceil() as usize).max(1);
        keep = keep.saturating_sub(drop);
    }
}

/// Etiqueta con un punto de color a la izquierda (para la barra de estado).
pub fn dot_label(ui: &mut Ui, color: Color32, text: &str, size: f32) {
    let font = FontId::new(size, FontFamily::Proportional);
    let g = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let h = g.size().y;
    let (rect, _) = ui.allocate_exact_size(vec2(g.size().x + 14.0, h), Sense::hover());
    ui.painter()
        .circle_filled(pos2(rect.left() + 4.0, rect.center().y), 3.0, color);
    ui.painter().galley(
        pos2(rect.left() + 12.0, rect.center().y - h / 2.0),
        g,
        color,
    );
}

/// Dibuja el logotipo de Pergamino: una página con renglones sobre un cuadrado
/// violeta redondeado. `rect` es un cuadrado.
pub fn paint_logo(painter: &Painter, rect: Rect, accent: Color32, accent_text: Color32) {
    let s = rect.width();
    let r = |fx: f32, fy: f32, fw: f32, fh: f32| -> Rect {
        Rect::from_min_size(
            pos2(rect.left() + fx * s, rect.top() + fy * s),
            vec2(fw * s, fh * s),
        )
    };
    let radius = |f: f32| CornerRadius::same((f * s).round().clamp(0.0, 255.0) as u8);

    // Fondo violeta
    painter.rect_filled(rect, radius(0.24), accent);
    // Brillo sutil en la esquina superior izquierda
    painter.rect_filled(
        r(0.06, 0.06, 0.88, 0.44),
        radius(0.18),
        Color32::from_rgba_unmultiplied(255, 255, 255, 14),
    );
    // Página
    painter.rect_filled(r(0.28, 0.17, 0.44, 0.66), radius(0.07), accent_text);
    // Renglones
    let lines: [(f32, f32, f32); 4] = [
        (0.37, 0.30, 0.26),
        (0.37, 0.42, 0.19),
        (0.37, 0.54, 0.26),
        (0.37, 0.66, 0.13),
    ];
    for (x, y, w) in lines {
        painter.rect_filled(r(x, y, w, 0.055), radius(0.03), accent);
    }
}

/// Ajusta un texto al final con puntos suspensivos.
fn elide_end(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_owned();
    }
    let keep = max_chars.saturating_sub(1);
    let mut out: String = s.chars().take(keep).collect();
    out.push('…');
    out
}

/// Recorta el principio de un texto (útil para rutas: se conserva el final).
fn elide_start(s: &str, max_chars: usize) -> String {
    let n = s.chars().count();
    if n <= max_chars {
        return s.to_owned();
    }
    let keep = max_chars.saturating_sub(1);
    let skip = n - keep;
    let mut out = String::from("…");
    out.extend(s.chars().skip(skip));
    out
}

/// Posición centrada horizontalmente para dibujar un texto en una columna.
#[allow(dead_code)]
pub fn center_x(rect: Rect) -> Pos2 {
    rect.center()
}

#[allow(dead_code)]
pub fn default_font() -> FontId {
    FontId::new(13.5, FontFamily::Proportional)
}
