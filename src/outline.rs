//! Esquema del documento: extrae los títulos (H1–H6) para el panel lateral y
//! prepara el texto con anclas para que la Vista Amigable pueda desplazarse
//! hasta cada título.
//!
//! El editor conserva siempre el texto tal cual lo escribió el usuario; las
//! anclas (`{#pg-hN}`) solo se agregan a una copia que se le pasa al
//! renderizador de la Vista Amigable.

use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use crate::friendly::strip_frontmatter;

/// Un título del documento.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    /// Nivel del título (1 = H1 … 6 = H6).
    pub level: u8,
    /// Texto plano del título, sin los marks de Markdown.
    pub text: String,
    /// Byte donde empieza el título en el texto original (para el editor).
    pub start: usize,
    /// Línea (base 0) donde empieza el título en el texto original.
    pub line: usize,
    /// Ancla del título: la propia si el documento la trae (`{#id}`) o una
    /// generada (`pg-hN`).
    pub anchor: String,
    /// Byte del texto original donde hay que insertar `{#anchor}` antes de
    /// renderizar; `None` si el título ya traía su propio id.
    pub attr_at: Option<usize>,
}

impl Heading {
    /// Texto para mostrar en el panel (si el título está vacío, un aviso).
    pub fn display_text(&self) -> &str {
        if self.text.is_empty() {
            "(sin título)"
        } else {
            &self.text
        }
    }
}

/// Opciones del parser: los atributos `{#id}` son las anclas que usa la Vista
/// Amigable para desplazarse a cada título.
fn parser_options() -> Options {
    Options::ENABLE_HEADING_ATTRIBUTES
}

/// Extrae los títulos del documento, en orden de aparición. Ignora el
/// frontmatter YAML inicial y los `#` que estén dentro de bloques de código.
pub fn extract(text: &str) -> Vec<Heading> {
    let body = strip_frontmatter(text);
    let base = text.len() - body.len();
    let mut out: Vec<Heading> = Vec::new();
    let mut it = Parser::new_ext(body, parser_options()).into_offset_iter();

    while let Some((event, range)) = it.next() {
        let Event::Start(Tag::Heading { level, id, .. }) = event else {
            continue;
        };

        // Texto plano del título: se juntan texto, código en línea, mates…
        let mut title = String::new();
        for (ev, _) in it.by_ref() {
            match ev {
                Event::End(TagEnd::Heading(_)) => break,
                Event::Text(t) | Event::Code(t) | Event::InlineMath(t) | Event::DisplayMath(t) => {
                    title.push_str(&t);
                }
                Event::SoftBreak | Event::HardBreak => title.push(' '),
                _ => {}
            }
        }
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");

        let start = base + range.start;
        let line = text[..start].matches('\n').count();

        let (anchor, attr_at) = match id {
            // El título ya tiene su propio `{#id}`: se usa tal cual.
            Some(id) => (id.into_string(), None),
            None => {
                let anchor = format!("pg-h{}", out.len());
                let pos = attr_insert_pos(body, range.clone()).map(|p| base + p);
                (anchor, pos)
            }
        };

        out.push(Heading {
            level: level as u8,
            text: title,
            start,
            line,
            anchor,
            attr_at,
        });
    }

    out
}

/// Posición (relativa a `body`) donde hay que insertar `{#id}` para que el
/// parser lo reconozca como atributo del título:
///
/// - ATX (`## Título`): al final de la línea (después de los `#` de cierre).
/// - Setext (`Título` + `====`): al final de la última línea del título, justo
///   antes de la línea del subrayado.
fn attr_insert_pos(body: &str, range: Range<usize>) -> Option<usize> {
    let block = body.get(range.clone())?;
    let first_line = block.lines().next().unwrap_or("");
    let is_atx = first_line.trim_start_matches(' ').starts_with('#');

    let rel_end = if is_atx {
        first_line.len()
    } else {
        // Setext: la última línea no vacía es el subrayado (=== o ---).
        let trimmed = block.trim_end_matches(['\n', '\r']);
        trimmed.rfind('\n')?
    };

    // Pegado al texto: sin espacios al final de la línea.
    let bytes = block.as_bytes();
    let mut end = rel_end;
    while end > 0 && matches!(bytes[end - 1], b' ' | b'\t' | b'\r') {
        end -= 1;
    }
    Some(range.start + end)
}

/// Longitud del texto que se inserta por cada ancla generada: ` {#ancla}`.
fn inserted_len(anchor: &str) -> usize {
    anchor.len() + 4
}

/// Traduce un rango de bytes del cuerpo que renderiza la Vista Amigable
/// (`render_text` sin el frontmatter) a un rango del texto original.
///
/// Devuelve `None` si el rango pisa un ancla inyectada (`{#pg-hN}`), que no
/// existe en el texto original y por tanto no se puede reemplazar.
pub fn body_range_to_source(
    text: &str,
    headings: &[Heading],
    body: &str,
    range: Range<usize>,
) -> Option<Range<usize>> {
    // El frontmatter es idéntico en el original y en el texto con anclas (las
    // anclas solo se insertan en títulos, que están después).
    let prefix = text.len().checked_sub(strip_frontmatter(text).len())?;
    if range.start > range.end || range.end > body.len() {
        return None;
    }
    let rs = prefix + range.start;
    let re = prefix + range.end;

    let mut shift = 0usize; // bytes insertados antes de la posición actual
    for h in headings {
        let Some(at) = h.attr_at else { continue };
        let a_start = at + shift;
        let a_len = inserted_len(&h.anchor);
        let a_end = a_start + a_len;
        if rs < a_end && re > a_start {
            // El rango cae dentro (o pisa) un ancla inyectada.
            return None;
        }
        if a_end <= rs {
            shift += a_len;
        }
    }
    // `rs` y `re` ya están en coordenadas del texto con anclas: descontar los
    // bytes insertados antes de cada posición da el offset en el original.
    let raw_start = rs.checked_sub(shift)?;
    let raw_end = re.checked_sub(shift)?;
    if raw_end > text.len() {
        return None;
    }
    Some(raw_start..raw_end)
}

/// Devuelve una copia del texto con las anclas `{#pg-hN}` insertadas en cada
/// título que no traiga un id propio, lista para la Vista Amigable.
pub fn render_text(text: &str, headings: &[Heading]) -> String {
    let mut out = text.to_owned();
    // Los títulos vienen en orden del documento; se inserta de atrás hacia
    // adelante para que los offsets sigan siendo válidos.
    for h in headings.iter().rev() {
        if let Some(at) = h.attr_at
            && at <= out.len()
            && out.is_char_boundary(at)
        {
            out.insert_str(at, &format!(" {{#{}}}", h.anchor));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Títulos que ve el renderizador de la Vista Amigable: `(nivel, texto, id)`.
    fn rendered_headings(text: &str) -> Vec<(u8, String, Option<String>)> {
        let mut out = Vec::new();
        let mut it = Parser::new_ext(text, parser_options()).into_offset_iter();
        while let Some((ev, _)) = it.next() {
            if let Event::Start(Tag::Heading { level, id, .. }) = ev {
                let mut t = String::new();
                for (e, _) in it.by_ref() {
                    match e {
                        Event::End(TagEnd::Heading(_)) => break,
                        Event::Text(x) | Event::Code(x) => t.push_str(&x),
                        Event::SoftBreak | Event::HardBreak => t.push(' '),
                        _ => {}
                    }
                }
                out.push((
                    level as u8,
                    t.split_whitespace().collect::<Vec<_>>().join(" "),
                    id.map(|i| i.into_string()),
                ));
            }
        }
        out
    }

    #[test]
    fn extrae_titulos_con_nivel_texto_y_linea() {
        let doc =
            "# Uno\n\n## Dos con **negrita** y `código`\n\ntexto\n\n### Tres\n\n###### Seis\n";
        let hs = extract(doc);
        let resumen: Vec<(u8, &str, usize)> = hs
            .iter()
            .map(|h| (h.level, h.text.as_str(), h.line))
            .collect();
        assert_eq!(
            resumen,
            vec![
                (1, "Uno", 0),
                (2, "Dos con negrita y código", 2),
                (3, "Tres", 6),
                (6, "Seis", 8),
            ]
        );
        let anchors: Vec<&str> = hs.iter().map(|h| h.anchor.as_str()).collect();
        assert_eq!(anchors, vec!["pg-h0", "pg-h1", "pg-h2", "pg-h3"]);
    }

    #[test]
    fn ignora_frontmatter_y_bloques_de_codigo() {
        let doc = "---\ntitle: Ejemplo\n---\n\n# Real\n\n```md\n# No es título\n```\n\n## Otro\n";
        let hs = extract(doc);
        let resumen: Vec<(u8, &str, usize)> = hs
            .iter()
            .map(|h| (h.level, h.text.as_str(), h.line))
            .collect();
        assert_eq!(resumen, vec![(1, "Real", 4), (2, "Otro", 10)]);
    }

    #[test]
    fn anclas_en_titulos_atx() {
        let doc = "# Uno\n\n## Dos ##\n";
        let hs = extract(doc);
        let rendered = render_text(doc, &hs);
        assert_eq!(rendered, "# Uno {#pg-h0}\n\n## Dos ## {#pg-h1}\n");
        assert_eq!(
            rendered_headings(&rendered),
            vec![
                (1, "Uno".into(), Some("pg-h0".into())),
                (2, "Dos".into(), Some("pg-h1".into())),
            ]
        );
        // El texto original no se toca.
        assert_eq!(doc, "# Uno\n\n## Dos ##\n");
    }

    #[test]
    fn anclas_en_titulos_setext() {
        let doc = "Título\n======\n\ntexto\n\nOtro\n-----\n";
        let hs = extract(doc);
        let resumen: Vec<(u8, &str)> = hs.iter().map(|h| (h.level, h.text.as_str())).collect();
        assert_eq!(resumen, vec![(1, "Título"), (2, "Otro")]);

        let rendered = render_text(doc, &hs);
        assert_eq!(
            rendered,
            "Título {#pg-h0}\n======\n\ntexto\n\nOtro {#pg-h1}\n-----\n"
        );
        assert_eq!(
            rendered_headings(&rendered),
            vec![
                (1, "Título".into(), Some("pg-h0".into())),
                (2, "Otro".into(), Some("pg-h1".into())),
            ]
        );
    }

    #[test]
    fn setext_en_varias_lineas() {
        let doc = "Primera línea\nsegunda línea\n===\n";
        let hs = extract(doc);
        assert_eq!(hs.len(), 1);
        assert_eq!(hs[0].text, "Primera línea segunda línea");
        let rendered = render_text(doc, &hs);
        assert_eq!(rendered, "Primera línea\nsegunda línea {#pg-h0}\n===\n");
        assert_eq!(
            rendered_headings(&rendered),
            vec![(
                1,
                "Primera línea segunda línea".into(),
                Some("pg-h0".into())
            )]
        );
    }

    #[test]
    fn respeta_los_ids_que_ya_trae_el_documento() {
        let doc = "# Hola {#mio}\n\n## Otro\n";
        let hs = extract(doc);
        assert_eq!(hs[0].text, "Hola");
        assert_eq!(hs[0].anchor, "mio");
        assert!(hs[0].attr_at.is_none());

        let rendered = render_text(doc, &hs);
        assert_eq!(rendered, "# Hola {#mio}\n\n## Otro {#pg-h1}\n");
        assert_eq!(
            rendered_headings(&rendered),
            vec![
                (1, "Hola".into(), Some("mio".into())),
                (2, "Otro".into(), Some("pg-h1".into())),
            ]
        );
    }

    #[test]
    fn titulos_con_enlaces_imagenes_y_vacios() {
        let doc = "# [Enlace](https://ejemplo.com) y ![alt](img.png)\n\n#\n";
        let hs = extract(doc);
        assert_eq!(hs.len(), 2);
        assert_eq!(hs[0].text, "Enlace y alt");
        assert_eq!(hs[1].text, "");
        assert_eq!(hs[1].display_text(), "(sin título)");

        // Un título vacío también recibe su ancla y sigue siendo un título.
        let rendered = render_text(doc, &hs);
        let parsed = rendered_headings(&rendered);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[1].2.as_deref(), Some("pg-h1"));
    }

    #[test]
    fn rango_del_cuerpo_renderizado_al_texto_original() {
        let doc = "---\ntitle: X\n---\n\n# Uno\n\nTexto con Tablas dentro.\n\n## Tablas {#mias}\n\nMás texto y Tablas.\n";
        let hs = extract(doc);
        let rendered = render_text(doc, &hs);
        let body = crate::friendly::strip_frontmatter(&rendered);

        // La segunda aparición de «Tablas» (en el texto, no en el título con id propio).
        let second = body.rfind("Tablas").unwrap();
        let raw = body_range_to_source(doc, &hs, body, second..second + 6).unwrap();
        assert_eq!(&doc[raw.clone()], "Tablas");
        assert_eq!(raw.start, doc.rfind("Tablas").unwrap());

        // Una palabra del primer párrafo, después del ancla inyectada de «# Uno».
        let pos = body.find("Tablas").unwrap(); // primera aparición en el cuerpo ("Texto con Tablas dentro.")
        let raw = body_range_to_source(doc, &hs, body, pos..pos + 6).unwrap();
        assert_eq!(&doc[raw.clone()], "Tablas");

        // Un rango que pisa el ancla inyectada `{#pg-h0}` no se puede traducir.
        let anchor_pos = body.find("{#pg-h0}").unwrap();
        assert!(body_range_to_source(doc, &hs, body, anchor_pos..anchor_pos + 8).is_none());
        // Un rango que contiene el ancla tampoco.
        let around = body.find("# Uno").unwrap();
        assert!(body_range_to_source(doc, &hs, body, around..around + 15).is_none());
    }

    #[test]
    fn titulos_sin_frontmatter_ni_cambios_en_texto_vacio() {
        assert!(extract("").is_empty());
        assert!(extract("solo texto\nsin títulos\n").is_empty());
        let doc = "---\na: 1\n---\n";
        assert!(extract(doc).is_empty());
    }
}
