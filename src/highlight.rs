//! Resaltado sintáctico de Markdown para el editor en modo nativo.
//!
//! El editor de egui recibe un `LayoutJob` cuyas secciones deben cubrir el
//! texto original byte a byte y en orden. Aquí nunca se transforma el texto:
//! solo se le asignan formatos (color, tamaño, fuente) a cada tramo.
//!
//! La idea estética (estilo Obsidian) es que la sintaxis (`#`, `**`, comillas
//! invertidas, enlaces...) quede *visible pero atenuada*, mientras que el
//! contenido se ve con jerarquía: títulos grandes y coloreados, negritas
//! reales, código en monoespaciada, etc.

use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{
    self, Color32, FontFamily, FontId, Galley, Stroke, TextFormat,
    epaint::text::{ByteIndex, LayoutSection},
    text::LayoutJob,
};

use crate::fonts;
use crate::theme::Palette;

/// Coincidencias de búsqueda que se pintan como fondo sobre el texto del editor.
#[derive(Clone, Copy, Default)]
pub struct SearchPaint<'a> {
    /// Rangos de bytes de todas las coincidencias (ordenados).
    pub matches: &'a [Range<usize>],
    /// Índice de la coincidencia activa dentro de `matches`.
    pub active: Option<usize>,
    /// Etiqueta estable de este conjunto (0 = nada que pintar); invalida la caché.
    pub tag: u64,
}

const EDITOR_SIZE: f32 = 15.5;

/// Tamaños de los títulos H1..H6 dentro del editor.
const HEADING_SIZES: [f32; 6] = [22.0, 19.5, 17.8, 16.8, 15.8, 15.0];

/// Caché del `Galley` del editor: evita volver a resaltar en cada frame
/// cuando ni el texto ni el ancho cambiaron.
pub struct Highlighter {
    key: u64,
    len: usize,
    width_bits: u32,
    tag: u8,
    /// Etiqueta de las coincidencias de búsqueda pintadas (0 = ninguna).
    search_tag: u64,
    galley: Option<Arc<Galley>>,
}

impl Default for Highlighter {
    fn default() -> Self {
        Self {
            key: 0,
            len: usize::MAX,
            width_bits: 0,
            tag: 255,
            search_tag: 0,
            galley: None,
        }
    }
}

impl Highlighter {
    /// Fuerza a recalcular el resaltado en el próximo frame (por ejemplo tras
    /// abrir otro archivo o cambiar el tema).
    pub fn invalidate(&mut self) {
        self.galley = None;
    }

    /// Devuelve el `Galley` con el resaltado aplicado, usando la caché si es válida.
    pub fn layout(
        &mut self,
        ui: &egui::Ui,
        text: &str,
        wrap_width: f32,
        p: &Palette,
        tag: u8,
        search: SearchPaint<'_>,
    ) -> Arc<Galley> {
        let key = fnv1a(text.as_bytes());
        let width_bits = wrap_width.to_bits();

        if self.tag == tag
            && self.key == key
            && self.len == text.len()
            && self.width_bits == width_bits
            && self.search_tag == search.tag
            && let Some(g) = &self.galley
        {
            return g.clone();
        }

        let mut job = build_job(text, p, wrap_width);
        paint_search(&mut job, p, search);
        let galley = ui.ctx().fonts_mut(|f| f.layout_job(job));

        self.key = key;
        self.len = text.len();
        self.width_bits = width_bits;
        self.tag = tag;
        self.search_tag = search.tag;
        self.galley = Some(galley.clone());
        galley
    }
}

/// Colores de fondo para las coincidencias de búsqueda y la activa.
pub fn search_colors(p: &Palette) -> (Color32, Color32) {
    if p.is_dark {
        (
            Color32::from_rgba_unmultiplied(0x8b, 0x5c, 0xf6, 85),
            Color32::from_rgba_unmultiplied(0xf0, 0xb3, 0x5e, 150),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(0x7c, 0x3a, 0xed, 45),
            Color32::from_rgba_unmultiplied(0xf0, 0xb3, 0x5e, 200),
        )
    }
}

/// Pinta el fondo de las coincidencias de búsqueda partiendo las secciones del
/// `LayoutJob` en los límites de cada coincidencia. Las secciones siguen
/// cubriendo el texto byte a byte y en orden.
fn paint_search(job: &mut LayoutJob, p: &Palette, search: SearchPaint<'_>) {
    if search.matches.is_empty() {
        return;
    }
    let (match_bg, active_bg) = search_colors(p);
    let total_len = job.text.len();

    // Coincidencias válidas (dentro del texto y en límites de carácter).
    let mut matches: Vec<(usize, usize, bool)> = Vec::with_capacity(search.matches.len());
    for (i, r) in search.matches.iter().enumerate() {
        let s = r.start.min(total_len);
        let e = r.end.min(total_len);
        if s < e && job.text.is_char_boundary(s) && job.text.is_char_boundary(e) {
            matches.push((s, e, search.active == Some(i)));
        }
    }
    if matches.is_empty() {
        return;
    }
    let mut cuts: Vec<usize> = matches.iter().flat_map(|&(s, e, _)| [s, e]).collect();
    cuts.sort_unstable();
    cuts.dedup();

    let old = std::mem::take(&mut job.sections);
    let mut out: Vec<LayoutSection> = Vec::with_capacity(old.len() + cuts.len());
    for sec in old {
        let s = sec.byte_range.start.0;
        let e = sec.byte_range.end.0;
        let mut pos = s;
        let mut idx = cuts.partition_point(|&c| c <= s);
        loop {
            let next = cuts.get(idx).copied().filter(|&c| c < e).unwrap_or(e);
            if next > pos {
                let inside = matches.iter().find(|&&(ms, me, _)| ms <= pos && next <= me);
                let mut fmt = sec.format.clone();
                if let Some(&(_, _, is_active)) = inside {
                    fmt.background = if is_active { active_bg } else { match_bg };
                }
                out.push(LayoutSection {
                    leading_space: sec.leading_space,
                    wrap_indent: sec.wrap_indent,
                    byte_range: ByteIndex(pos)..ByteIndex(next),
                    format: fmt,
                });
                pos = next;
            }
            if pos >= e {
                break;
            }
            idx += 1;
        }
    }
    job.sections = out;
}

pub(crate) fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

// ---------------------------------------------------------------------------
// Formatos
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Fmt {
    size: f32,
    color: Color32,
    bold: bool,
    italic: bool,
    strike: bool,
    underline: bool,
    /// Código en línea: monoespaciada con fondo tenue.
    code: bool,
    /// Contenido de un bloque de código: monoespaciada sin fondo.
    mono: bool,
}

impl Fmt {
    fn base(size: f32, color: Color32) -> Self {
        Self {
            size,
            color,
            bold: false,
            italic: false,
            strike: false,
            underline: false,
            code: false,
            mono: false,
        }
    }

    fn text_format(&self, p: &Palette) -> TextFormat {
        let mut tf = TextFormat::default();

        if self.code || self.mono {
            let family = if self.bold {
                FontFamily::Name(fonts::FAM_MONO_BOLD.into())
            } else {
                FontFamily::Monospace
            };
            tf.font_id = FontId::new((self.size - 1.0).max(10.0), family);
            tf.color = self.color;
            if self.code {
                tf.background = p.code_bg;
                tf.expand_bg = 1.0;
            }
        } else {
            let family = match (self.bold, self.italic) {
                (true, true) => FontFamily::Name(fonts::FAM_BOLD_ITALIC.into()),
                (true, false) => FontFamily::Name(fonts::FAM_BOLD.into()),
                (false, true) => FontFamily::Name(fonts::FAM_ITALIC.into()),
                (false, false) => FontFamily::Proportional,
            };
            tf.font_id = FontId::new(self.size, family);
            tf.color = self.color;
        }

        if self.strike {
            tf.strikethrough = Stroke::new(1.0, tf.color);
        }
        if self.underline {
            tf.underline = Stroke::new(1.0, tf.color.gamma_multiply(0.8));
        }
        tf
    }
}

fn plain_tf(size: f32, family: FontFamily, color: Color32) -> TextFormat {
    TextFormat {
        font_id: FontId::new(size, family),
        color,
        ..Default::default()
    }
}

/// Formato de la puntuación de Markdown: mismo tamaño que el contexto, atenuada.
fn marker_tf(p: &Palette, base: &Fmt) -> TextFormat {
    plain_tf(base.size, FontFamily::Proportional, p.marker)
}

fn mono_marker_tf(p: &Palette) -> TextFormat {
    plain_tf(EDITOR_SIZE - 1.0, FontFamily::Monospace, p.marker)
}

// ---------------------------------------------------------------------------
// Constructor del LayoutJob
// ---------------------------------------------------------------------------

struct JobBuilder<'a> {
    text: &'a str,
    job: LayoutJob,
    pos: usize,
}

impl<'a> JobBuilder<'a> {
    /// Agrega el tramo `[pos, end)` con el formato indicado.
    fn push(&mut self, end: usize, fmt: TextFormat) {
        if end <= self.pos {
            return;
        }
        debug_assert!(end <= self.text.len());
        debug_assert!(self.text.is_char_boundary(self.pos));
        debug_assert!(self.text.is_char_boundary(end));
        self.job.append(&self.text[self.pos..end], 0.0, fmt);
        self.pos = end;
    }
}

/// Construye el `LayoutJob` resaltado para `text` con el ancho de ajuste dado.
pub fn build_job(text: &str, p: &Palette, wrap_width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;

    let mut b = JobBuilder { text, job, pos: 0 };

    let body = Fmt::base(EDITOR_SIZE, p.text);
    let body_tf = body.text_format(p);

    let fm_end = frontmatter_end(text).unwrap_or(0);
    let mut fence: Option<(u8, usize)> = None; // (carácter, longitud de la cerca)
    let mut offset = 0usize;

    for line in text.split_inclusive('\n') {
        let start = offset;
        let end = start + line.len();
        offset = end;

        let content_end = start + line.trim_end_matches(['\n', '\r']).len();

        // --- Frontmatter YAML ---
        if start < fm_end {
            frontmatter_line(&mut b, p, start, content_end);
            b.push(end, body_tf.clone());
            continue;
        }

        // --- Dentro de un bloque de código cercado ---
        if let Some((ch, n)) = fence {
            if is_closing_fence(line, ch, n) {
                b.push(end, mono_marker_tf(p));
                fence = None;
            } else {
                let code = Fmt {
                    mono: true,
                    ..Fmt::base(EDITOR_SIZE - 1.0, p.code_block_fg)
                };
                b.push(end, code.text_format(p));
            }
            continue;
        }

        // --- Apertura de bloque de código cercado ---
        if let Some((run_start, ch, n)) = opening_fence(line, content_end - start) {
            fence = Some((ch, n));
            b.push(start + run_start, body_tf.clone());
            b.push(start + run_start + n, mono_marker_tf(p));
            // El resto de la línea (info string, p. ej. "rust") y el salto.
            b.push(
                end,
                plain_tf(EDITOR_SIZE - 1.0, FontFamily::Monospace, p.text_muted),
            );
            continue;
        }

        // --- Línea en blanco ---
        if line.trim().is_empty() {
            b.push(end, body_tf.clone());
            continue;
        }

        // --- Encabezados ATX (# .. ######) ---
        if let Some(h) = heading_start(line) {
            let level = h.level as usize; // 1..=6
            let size = HEADING_SIZES[level - 1];
            let color = p.heading[level - 1];
            let hbase = Fmt {
                size,
                color,
                bold: true,
                ..Fmt::base(size, color)
            };

            // Espacios iniciales
            b.push(start + h.indent, body_tf.clone());
            // '#' + un espacio opcional como marcador
            let mut marker_end = start + h.indent + h.hashes;
            if marker_end < content_end && matches!(b.text.as_bytes()[marker_end], b' ' | b'\t') {
                marker_end += 1;
            }
            b.push(marker_end, marker_tf(p, &hbase));

            // Contenido, detectando un posible cierre " ###"
            let (inline_end, _) = split_closing_hashes(b.text, marker_end, content_end);
            inline(&mut b, p, marker_end, inline_end, hbase, 0);
            // Resto (espacios, hashes de cierre y salto de línea)
            b.push(end, hbase.text_format(p));
            continue;
        }

        // --- Línea horizontal (---, ***, ___) ---
        let t = &line[..content_end - start];
        let indent = t.len() - t.trim_start_matches(' ').len();
        let tt = &t[indent..];
        if indent <= 3 && is_thematic_break(tt) {
            b.push(end, plain_tf(EDITOR_SIZE, FontFamily::Proportional, p.hr));
            continue;
        }

        // --- Cita (>) ---
        if indent <= 3 && tt.starts_with('>') {
            b.push(start + indent, body_tf.clone());
            let mut cur = start + indent;
            while cur < content_end && b.text.as_bytes()[cur] == b'>' {
                b.push(
                    cur + 1,
                    plain_tf(EDITOR_SIZE, FontFamily::Proportional, p.accent),
                );
                cur += 1;
                if cur < content_end && b.text.as_bytes()[cur] == b' ' {
                    b.push(cur + 1, marker_tf(p, &body));
                    cur += 1;
                }
            }
            let qbase = Fmt {
                color: p.quote,
                italic: true,
                ..Fmt::base(EDITOR_SIZE, p.quote)
            };
            inline(&mut b, p, cur, content_end, qbase, 0);
            b.push(end, qbase.text_format(p));
            continue;
        }

        // --- Separador de tabla (|---|---|) ---
        if tt.contains('|')
            && tt.contains('-')
            && tt
                .bytes()
                .all(|c| matches!(c, b'|' | b'-' | b':' | b' ' | b'\t'))
        {
            b.push(
                end,
                plain_tf(EDITOR_SIZE, FontFamily::Proportional, p.text_faint),
            );
            continue;
        }

        // --- Elemento de lista (-, *, +, 1. ...) ---
        if let Some(marker_len) = list_marker_len(tt) {
            b.push(start + indent, body_tf.clone());
            let m_end = start + indent + marker_len;
            // El marcador incluye el espacio que lo sigue; lo pintamos como acento.
            b.push(
                m_end,
                plain_tf(EDITOR_SIZE, FontFamily::Proportional, p.accent),
            );
            let mut cur = m_end;

            // Casilla de tarea: [ ] o [x]
            if cur + 3 <= content_end {
                let r = &b.text[cur..content_end];
                let rb = r.as_bytes();
                if rb[0] == b'[' && rb[2] == b']' && matches!(rb[1], b' ' | b'x' | b'X') {
                    b.push(cur + 1, marker_tf(p, &body));
                    if rb[1] == b' ' {
                        b.push(cur + 2, body_tf.clone());
                    } else {
                        let check = Fmt {
                            color: p.success,
                            bold: true,
                            ..Fmt::base(EDITOR_SIZE, p.success)
                        };
                        b.push(cur + 2, check.text_format(p));
                    }
                    b.push(cur + 3, marker_tf(p, &body));
                    cur += 3;
                    if cur < content_end && b.text.as_bytes()[cur] == b' ' {
                        b.push(cur + 1, body_tf.clone());
                        cur += 1;
                    }
                }
            }

            inline(&mut b, p, cur, content_end, body, 0);
            b.push(end, body_tf.clone());
            continue;
        }

        // --- Párrafo normal ---
        inline(&mut b, p, start, content_end, body, 0);
        b.push(end, body_tf.clone());
    }

    // Por si acaso quedara texto sin emitir (no debería ocurrir).
    if b.pos < text.len() {
        b.push(text.len(), body_tf);
    }

    b.job
}

// ---------------------------------------------------------------------------
// Detección de bloques
// ---------------------------------------------------------------------------

/// Devuelve el final (en bytes) del frontmatter YAML si el documento empieza
/// con `---` y hay una línea de cierre `---` o `...` en las primeras líneas.
fn frontmatter_end(text: &str) -> Option<usize> {
    let mut lines = text.split_inclusive('\n');
    let first = lines.next()?;
    if first.trim_end() != "---" {
        return None;
    }
    let mut pos = first.len();
    for line in lines.take(300) {
        pos += line.len();
        let t = line.trim_end();
        if t == "---" || t == "..." {
            return Some(pos);
        }
    }
    None
}

fn frontmatter_line(b: &mut JobBuilder, p: &Palette, start: usize, content_end: usize) {
    let line = &b.text[start..content_end];
    let trimmed = line.trim_end();
    let muted = plain_tf(13.5, FontFamily::Proportional, p.text_muted);
    let faint = plain_tf(13.5, FontFamily::Proportional, p.text_faint);

    let t = trimmed.trim_start();
    if t == "---" || t == "..." {
        b.push(content_end, faint);
        return;
    }

    // Clave: valor
    if let Some(colon) = trimmed.find(':') {
        let key_fmt = plain_tf(13.5, FontFamily::Name(fonts::FAM_BOLD.into()), p.accent);
        b.push(start + colon, key_fmt);
        b.push(start + colon + 1, faint.clone());

        let val_start = start + colon + 1;
        if let Some(rel) = b.text[val_start..content_end].find(" #") {
            b.push(val_start + rel + 1, muted.clone());
            b.push(content_end, faint);
        } else {
            b.push(content_end, muted);
        }
        return;
    }

    // Elemento de lista YAML ("- algo")
    let tstart = line.len() - line.trim_start().len();
    if t.starts_with("- ") {
        b.push(start + tstart + 1, faint.clone());
        b.push(content_end, muted);
        return;
    }

    b.push(content_end, faint);
}

/// Detecta una línea de apertura de bloque de código.
/// Devuelve `(inicio relativo de la cerca, carácter, longitud)`.
fn opening_fence(line: &str, content_len: usize) -> Option<(usize, u8, usize)> {
    let content = &line[..content_len];
    let t = content.trim_start_matches(' ');
    let indent = content.len() - t.len();
    if indent > 3 {
        return None;
    }
    let bytes = t.as_bytes();
    let ch = *bytes.first()?;
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let n = bytes.iter().take_while(|&&c| c == ch).count();
    if n < 3 {
        return None;
    }
    let rest = &t[n..];
    // La cadena de información de una cerca con backticks no puede tener backticks.
    if ch == b'`' && rest.contains('`') {
        return None;
    }
    Some((indent, ch, n))
}

fn is_closing_fence(line: &str, ch: u8, min_len: usize) -> bool {
    let t = line.trim_start_matches(' ');
    let n = t.bytes().take_while(|&c| c == ch).count();
    n >= min_len && t.as_bytes()[..n].iter().all(|&c| c == ch) && t[n..].trim().is_empty()
}

struct HeadingStart {
    indent: usize,
    hashes: usize,
    level: u8,
}

fn heading_start(line: &str) -> Option<HeadingStart> {
    let t = line.trim_start_matches(' ');
    let indent = line.len() - t.len();
    if indent > 3 {
        return None;
    }
    let hashes = t.bytes().take_while(|&c| c == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let after = &t[hashes..];
    if after.is_empty()
        || after.starts_with(' ')
        || after.starts_with('\t')
        || after.starts_with('\n')
        || after.starts_with('\r')
    {
        Some(HeadingStart {
            indent,
            hashes,
            level: hashes as u8,
        })
    } else {
        None
    }
}

/// Separa un posible cierre ` ###` al final del contenido de un título.
/// Devuelve `(fin_del_contenido, inicio_del_cierre)`.
fn split_closing_hashes(text: &str, start: usize, content_end: usize) -> (usize, usize) {
    let bytes = text.as_bytes();
    let mut cend = content_end;
    while cend > start && matches!(bytes[cend - 1], b' ' | b'\t') {
        cend -= 1;
    }
    let mut hstart = cend;
    while hstart > start && bytes[hstart - 1] == b'#' {
        hstart -= 1;
    }
    if hstart < cend && (hstart == start || matches!(bytes[hstart - 1], b' ' | b'\t')) {
        let mut e = hstart;
        while e > start && matches!(bytes[e - 1], b' ' | b'\t') {
            e -= 1;
        }
        (e, hstart)
    } else {
        (cend, hstart)
    }
}

fn is_thematic_break(t: &str) -> bool {
    let mut count = 0;
    let mut ch = 0u8;
    for &b in t.as_bytes() {
        match b {
            b' ' | b'\t' | b'\r' | b'\n' => {}
            b'-' | b'*' | b'_' => {
                if ch == 0 {
                    ch = b;
                } else if ch != b {
                    return false;
                }
                count += 1;
            }
            _ => return false,
        }
    }
    count >= 3
}

/// Longitud (en bytes) del marcador de lista al inicio de `t`, incluyendo el
/// espacio que lo separa del contenido.
fn list_marker_len(t: &str) -> Option<usize> {
    let bytes = t.as_bytes();
    let first = *bytes.first()?;
    if matches!(first, b'-' | b'+' | b'*') {
        if bytes.get(1).is_some_and(|&c| c == b' ' || c == b'\t') {
            return Some(2);
        }
        return None;
    }
    let mut j = 0;
    while j < bytes.len() && bytes[j].is_ascii_digit() && j < 9 {
        j += 1;
    }
    if j > 0
        && j + 1 < bytes.len()
        && matches!(bytes[j], b'.' | b')')
        && matches!(bytes[j + 1], b' ' | b'\t')
    {
        return Some(j + 2);
    }
    None
}

// ---------------------------------------------------------------------------
// Inline
// ---------------------------------------------------------------------------

fn is_special(b: u8) -> bool {
    matches!(
        b,
        b'\\' | b'`' | b'*' | b'_' | b'~' | b'[' | b'!' | b'<' | b'|'
    )
}

fn count_run(bytes: &[u8], at: usize, end: usize, ch: u8) -> usize {
    let mut n = 0;
    while at + n < end && bytes[at + n] == ch {
        n += 1;
    }
    n
}

/// Procesa el tramo `[start, end)` (dentro de una misma línea) aplicando
/// negritas, cursivas, código, enlaces, imágenes, tachado, etc.
fn inline(b: &mut JobBuilder, p: &Palette, start: usize, end: usize, base: Fmt, depth: u8) {
    if start >= end {
        return;
    }
    if depth > 12 {
        b.push(end, base.text_format(p));
        return;
    }

    let text = b.text;
    let bytes = text.as_bytes();
    let mut i = start;

    while i < end {
        let c = bytes[i];
        match c {
            b'\\' => {
                if i + 1 < end {
                    let next = bytes[i + 1];
                    if next.is_ascii_punctuation() {
                        // La barra invertida se atenúa; el carácter escapado va normal.
                        b.push(i + 1, marker_tf(p, &base));
                        b.push(i + 2, base.text_format(p));
                        i += 2;
                        continue;
                    }
                }
                b.push(i + 1, base.text_format(p));
                i += 1;
            }
            b'`' => {
                let run = count_run(bytes, i, end, b'`');
                if let Some(close) = find_backtick_close(bytes, i + run, end, run) {
                    let after = close + run;
                    b.push(i + run, marker_tf(p, &base));
                    let mut code = base;
                    code.code = true;
                    code.color = p.code;
                    b.push(close, code.text_format(p));
                    b.push(after, marker_tf(p, &base));
                    i = after;
                } else {
                    b.push(i + run, base.text_format(p));
                    i += run;
                }
            }
            b'!' | b'[' => {
                if let Some(next_i) = try_link(b, p, i, end, base, depth) {
                    i = next_i;
                } else {
                    b.push(i + 1, base.text_format(p));
                    i += 1;
                }
            }
            b'<' => {
                if let Some(next_i) = try_angle(b, p, i, end, base) {
                    i = next_i;
                } else {
                    b.push(i + 1, base.text_format(p));
                    i += 1;
                }
            }
            b'|' => {
                // Separador de tablas: visible pero atenuado.
                b.push(i + 1, marker_tf(p, &base));
                i += 1;
            }
            b'*' | b'_' | b'~' => {
                if let Some(next_i) = try_emphasis(b, p, i, end, base, depth) {
                    i = next_i;
                } else {
                    let run = count_run(bytes, i, end, c);
                    b.push(i + run, base.text_format(p));
                    i += run;
                }
            }
            _ => {
                let mut j = i + 1;
                while j < end && !is_special(bytes[j]) {
                    j += 1;
                }
                b.push(j, base.text_format(p));
                i = j;
            }
        }
    }
}

fn find_backtick_close(bytes: &[u8], from: usize, end: usize, run_len: usize) -> Option<usize> {
    let mut j = from;
    while j < end {
        if bytes[j] == b'`' {
            let r = count_run(bytes, j, end, b'`');
            if r == run_len {
                return Some(j);
            }
            j += r;
        } else {
            j += 1;
        }
    }
    None
}

fn try_link(
    b: &mut JobBuilder,
    p: &Palette,
    i: usize,
    end: usize,
    base: Fmt,
    depth: u8,
) -> Option<usize> {
    let text = b.text;
    let bytes = text.as_bytes();
    let is_image = bytes[i] == b'!';
    let bracket = if is_image { i + 1 } else { i };
    if bracket >= end || bytes[bracket] != b'[' {
        return None;
    }

    // Buscar el ']' que cierra (respetando corchetes anidados).
    let mut j = bracket + 1;
    let mut level = 1usize;
    while j < end {
        match bytes[j] {
            b'[' => level += 1,
            b']' => {
                level -= 1;
                if level == 0 {
                    break;
                }
            }
            _ => {}
        }
        j += 1;
    }
    if j >= end || bytes[j] != b']' {
        return None;
    }
    let label_end = j;
    if j + 1 >= end || bytes[j + 1] != b'(' {
        return None;
    }
    let mut k = j + 2;
    while k < end && bytes[k] != b')' {
        k += 1;
    }
    if k >= end {
        return None;
    }
    let url_start = j + 2;
    let url_end = k;
    let after = k + 1;

    if is_image {
        b.push(bracket, marker_tf(p, &base)); // '!'
        b.push(bracket + 1, marker_tf(p, &base)); // '['
    } else {
        b.push(bracket + 1, marker_tf(p, &base)); // '['
    }

    let mut inner_fmt = base;
    if is_image {
        inner_fmt.color = p.text_strong;
        inner_fmt.underline = false;
    } else {
        inner_fmt.color = p.link;
        inner_fmt.underline = true;
    }
    inner_fmt.code = false;
    inline(b, p, bracket + 1, label_end, inner_fmt, depth + 1);

    b.push(label_end + 1, marker_tf(p, &base)); // ']'
    b.push(url_start, marker_tf(p, &base)); // '('
    b.push(
        url_end,
        plain_tf(
            (base.size - 0.5).max(10.0),
            FontFamily::Proportional,
            p.text_muted,
        ),
    );
    b.push(after, marker_tf(p, &base)); // ')'
    Some(after)
}

fn try_angle(b: &mut JobBuilder, p: &Palette, i: usize, end: usize, base: Fmt) -> Option<usize> {
    let text = b.text;
    let bytes = text.as_bytes();
    let mut j = i + 1;
    while j < end && bytes[j] != b'>' && bytes[j] != b'<' {
        j += 1;
    }
    if j >= end || bytes[j] != b'>' {
        return None;
    }
    let inner = &text[i + 1..j];
    let is_link = inner.starts_with("http://")
        || inner.starts_with("https://")
        || inner.starts_with("mailto:")
        || (inner.contains('@') && !inner.contains(' ') && !inner.contains('/'));

    if is_link && !inner.contains(' ') {
        b.push(i + 1, marker_tf(p, &base));
        let mut lf = base;
        lf.color = p.link;
        lf.underline = true;
        lf.code = false;
        b.push(j, lf.text_format(p));
        b.push(j + 1, marker_tf(p, &base));
        return Some(j + 1);
    }

    // Etiqueta HTML: se ve tenue.
    let first = inner.as_bytes().first().copied().unwrap_or(0);
    if first.is_ascii_alphabetic() || first == b'/' || first == b'!' {
        b.push(
            j + 1,
            plain_tf(base.size, FontFamily::Proportional, p.text_faint),
        );
        return Some(j + 1);
    }
    None
}

/// Busca el cierre de un delimitador de énfasis (`*`, `_`, `~`).
/// Prefiere una corrida de longitud exactamente `need`; si no, acepta una mayor.
fn find_closing_run(
    bytes: &[u8],
    text: &str,
    from: usize,
    end: usize,
    ch: u8,
    need: usize,
) -> Option<usize> {
    let mut fallback: Option<usize> = None;
    let mut j = from;
    while j < end {
        if bytes[j] == ch {
            let r = count_run(bytes, j, end, ch);
            if r >= need {
                let prev_ok = j > from
                    && text[..j]
                        .chars()
                        .next_back()
                        .is_some_and(|c| !c.is_whitespace());
                if prev_ok {
                    if r == need {
                        return Some(j);
                    }
                    if fallback.is_none() {
                        fallback = Some(j);
                    }
                }
            }
            j += r;
        } else {
            j += 1;
        }
    }
    fallback
}

fn try_emphasis(
    b: &mut JobBuilder,
    p: &Palette,
    i: usize,
    end: usize,
    base: Fmt,
    depth: u8,
) -> Option<usize> {
    let text = b.text;
    let bytes = text.as_bytes();
    let ch = bytes[i];
    let run = count_run(bytes, i, end, ch);

    let prev = text[..i].chars().next_back();
    let prev_alnum = prev.is_some_and(|c| c.is_alphanumeric());

    // --- Tachado: ~~texto~~ ---
    if ch == b'~' {
        if run < 2 || i + 2 >= end {
            return None;
        }
        if bytes[i + 2].is_ascii_whitespace() {
            return None;
        }
        let close = find_closing_run(bytes, text, i + 2, end, ch, 2)?;
        b.push(i + 2, marker_tf(p, &base));
        let mut inner = base;
        inner.strike = true;
        inline(b, p, i + 2, close, inner, depth + 1);
        b.push(close + 2, marker_tf(p, &base));
        return Some(close + 2);
    }

    // --- Énfasis con * o _ ---
    let underscore = ch == b'_';
    // Un guion bajo entre letras/números no abre énfasis (snake_case).
    if underscore && prev_alnum {
        return None;
    }
    if i + run >= end {
        return None;
    }
    if bytes[i + run].is_ascii_whitespace() {
        return None;
    }

    let sizes: &[(usize, bool, bool)] = match run {
        r if r >= 3 => &[(3, true, true), (2, true, false), (1, false, true)],
        2 => &[(2, true, false), (1, false, true)],
        _ => &[(1, false, true)],
    };

    for &(need, bold, italic) in sizes {
        if run < need {
            continue;
        }
        let from = i + need;
        if from >= end || bytes[from].is_ascii_whitespace() {
            continue;
        }
        let Some(close) = find_closing_run(bytes, text, from, end, ch, need) else {
            continue;
        };
        if underscore {
            let after = close + need;
            if after < end
                && text[after..end]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_alphanumeric())
            {
                continue;
            }
        }
        b.push(i + need, marker_tf(p, &base));
        let mut inner = base;
        inner.bold = base.bold || bold;
        inner.italic = base.italic || italic;
        inner.code = false;
        inner.mono = false;
        inline(b, p, i + need, close, inner, depth + 1);
        b.push(close + need, marker_tf(p, &base));
        return Some(close + need);
    }

    None
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::DARK;

    /// Construye el job y verifica las invariantes que exige `TextEdit`:
    /// el texto es idéntico a la fuente y las secciones cubren todo sin huecos.
    fn check(src: &str) -> LayoutJob {
        let job = build_job(src, &DARK, 700.0);
        assert_eq!(
            job.text, src,
            "el texto del job debe coincidir con la fuente"
        );
        let mut cursor = 0usize;
        for s in &job.sections {
            let start = s.byte_range.start.0;
            let end = s.byte_range.end.0;
            assert_eq!(start, cursor, "sección no contigua en {src:?}");
            assert!(end > start);
            cursor = end;
        }
        assert_eq!(cursor, src.len(), "cobertura incompleta en {src:?}");
        job
    }

    /// Texto de una sección del job.
    fn section_text<'a>(job: &'a LayoutJob, s: &egui::epaint::text::LayoutSection) -> &'a str {
        &job.text[s.byte_range.start.0..s.byte_range.end.0]
    }

    #[test]
    fn cubre_documento_completo() {
        let src = "---\ntitle: Hola\ntags:\n  - uno\n  - dos # comentario\nurl: https://x.com\n---\n\n# Título con **negrita** y *cursiva*\n\n## Otro\n\nTexto con `código` y [enlace](https://example.com) y ![img](foto.png).\n\n> cita con _énfasis_\n> > anidada\n\n- uno\n- [ ] tarea\n- [x] hecha\n1. primero\n2. segundo\n\n```rust\nfn main() { println!(\"hola\"); }\n```\n\n~~~\nbloque con tildes\n~~~\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n---\n\nPalabras con acentos: canción, pingüino, ñandú. ~~tachado~~ y ***ambos***.\n\\*escapado\\* <https://rust-lang.org> <b>html</b> y un <correo@ejemplo.com>\n\n### Título ###\n";
        check(src);
    }

    #[test]
    fn cubre_casos_borde() {
        let casos = [
            "",
            "\n",
            "#",
            "# ",
            "## h ###  ",
            "####### siete",
            "**",
            "*",
            "***",
            "**a *b* c**",
            "*a **b** c*",
            "`",
            "``",
            "`` ``",
            "```",
            "````x````",
            "```\nsin cerrar",
            "```\ncodigo\n```\n",
            "~~~\ncodigo\n~~~",
            "a\\",
            "a\\*b",
            "a*b*c",
            "_x_",
            "snake_case_name",
            "|",
            "a | b",
            "[",
            "](",
            "![",
            "[]()",
            "[a](b)",
            "[a](b",
            "![img](x.png)",
            "<",
            "<>",
            "<a>",
            "<a href=\"x\">",
            ">",
            "> ",
            ">>> profundas",
            "- ",
            "1. ",
            "- [ ] ",
            "- [x] hecha",
            "* * *",
            "---",
            "___",
            "---\nno es frontmatter",
            "---\na: b\n---\n",
            "    indentado",
            "\r\n\r\n",
            "linea\r\ncon crlf\r\n",
            "canción ñandú 日本語 🎉 **ñ**",
            "x\n---\ny",
            "emoji 🎉 en medio *de* texto",
        ];
        for src in casos {
            check(src);
        }
    }

    #[test]
    fn cubre_ejemplo_del_repo() {
        let src = include_str!("../docs/ejemplo.md");
        check(src);
    }

    #[test]
    fn titulos_mas_grandes() {
        let job = check("# Grande\n");
        let max = job
            .sections
            .iter()
            .map(|s| s.format.font_id.size)
            .fold(0.0f32, f32::max);
        assert!(
            max > 20.0,
            "el título debe ser más grande que el cuerpo ({max})"
        );
    }

    #[test]
    fn codigo_en_linea_monoespaciado() {
        let job = check("hola `code` fin");
        let code = job
            .sections
            .iter()
            .find(|s| section_text(&job, s) == "code")
            .expect("sección de código");
        assert_eq!(code.format.font_id.family, FontFamily::Monospace);
        assert_eq!(code.format.color, DARK.code);
    }

    #[test]
    fn negrita_usa_familia_propia() {
        let job = check("hola **fuerte** fin");
        let neg = job
            .sections
            .iter()
            .find(|s| section_text(&job, s) == "fuerte")
            .expect("sección en negrita");
        assert_eq!(
            neg.format.font_id.family,
            FontFamily::Name(fonts::FAM_BOLD.into())
        );
    }

    #[test]
    fn enlace_resaltado() {
        let job = check("ver [docs](https://x.com) ya");
        let link = job
            .sections
            .iter()
            .find(|s| section_text(&job, s) == "docs")
            .expect("texto del enlace");
        assert_eq!(link.format.color, DARK.link);
        assert!(link.format.underline != Stroke::NONE);
    }

    #[test]
    fn pinta_coincidencias_de_busqueda_en_el_editor() {
        let src = "hola mundo, hola de nuevo. HOLA y **hola**\n";
        let matches = crate::search::find_matches(src, "hola", false, false);
        assert_eq!(matches.len(), 4);
        let mut job = build_job(src, &DARK, 700.0);
        paint_search(
            &mut job,
            &DARK,
            SearchPaint {
                matches: &matches,
                active: Some(1),
                tag: 1,
            },
        );
        // Las secciones siguen cubriendo el texto byte a byte y en orden.
        assert_eq!(job.text, src);
        let mut cursor = 0usize;
        for s in &job.sections {
            assert_eq!(s.byte_range.start.0, cursor);
            assert!(s.byte_range.end.0 > cursor);
            cursor = s.byte_range.end.0;
        }
        assert_eq!(cursor, src.len());

        let (match_bg, active_bg) = search_colors(&DARK);
        assert_ne!(match_bg, active_bg);
        // Cada tramo con fondo coincide exactamente con una aparición de «hola»
        // (sin distinguir mayúsculas: la cuarta es la de `**hola**`).
        let painted: Vec<&str> = job
            .sections
            .iter()
            .filter(|s| s.format.background != Color32::TRANSPARENT)
            .map(|s| section_text(&job, s))
            .collect();
        assert_eq!(painted, vec!["hola", "hola", "HOLA", "hola"]);
        // La coincidencia activa (la segunda) lleva el color activo.
        let active_secs: Vec<&str> = job
            .sections
            .iter()
            .filter(|s| s.format.background == active_bg)
            .map(|s| section_text(&job, s))
            .collect();
        assert_eq!(active_secs.len(), 1);
        // Las demás llevan el color normal.
        let normal_secs = job
            .sections
            .iter()
            .filter(|s| s.format.background == match_bg)
            .count();
        assert_eq!(normal_secs, 3);
    }

    #[test]
    fn sin_coincidencias_no_cambia_el_job() {
        let src = "texto normal\n";
        let mut job = build_job(src, &DARK, 700.0);
        let before = job.sections.len();
        paint_search(
            &mut job,
            &DARK,
            SearchPaint {
                matches: &[],
                active: None,
                tag: 0,
            },
        );
        assert_eq!(job.sections.len(), before);
        // Rangos fuera del texto o en medio de un carácter se ignoran sin romper nada.
        let mut job = build_job("canción ñ\n", &DARK, 700.0);
        let malos = [0..3, 7..8, 999..1000];
        paint_search(
            &mut job,
            &DARK,
            SearchPaint {
                matches: &malos,
                active: Some(0),
                tag: 2,
            },
        );
        let mut cursor = 0usize;
        for s in &job.sections {
            assert_eq!(s.byte_range.start.0, cursor);
            cursor = s.byte_range.end.0;
        }
        assert_eq!(cursor, job.text.len());
    }
}
