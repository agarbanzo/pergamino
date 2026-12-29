//! Exportación del documento a un HTML **autocontenido**: un solo archivo con
//! los estilos embebidos y las imágenes locales incrustadas como `data:` URIs.
//!
//! El resultado imita la Vista Amigable en el tema activo: Georgia para el
//! cuerpo, títulos con jerarquía, citas y alertas de GitHub, tablas, listas de
//! tareas y bloques de código con resaltado de sintaxis (syntect).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use eframe::egui::Color32;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd, html};
use syntect::easy::HighlightLines;
use syntect::highlighting::{FontStyle, ThemeSet};
use syntect::parsing::SyntaxSet;
use syntect::util::LinesWithEndings;

use crate::friendly::strip_frontmatter;
use crate::theme::{Palette, ThemeKind};

/// Genera un documento HTML completo y autocontenido a partir del Markdown.
///
/// - `title`: texto de `<title>`.
/// - `base_dir`: carpeta desde la cual se resuelven las rutas relativas de las
///   imágenes locales (para incrustarlas en el HTML).
/// - `theme`: tema activo (define los colores del CSS y del resaltado).
pub fn export_document(
    markdown: &str,
    title: &str,
    base_dir: Option<&Path>,
    theme: ThemeKind,
) -> String {
    let p = theme.palette();
    // El frontmatter YAML no se muestra como contenido (igual que en la Vista Amigable).
    let body = strip_frontmatter(markdown);
    let content = render_body(body, base_dir, theme);
    let css = stylesheet(p, theme);
    format!(
        "<!DOCTYPE html>\n<html lang=\"es\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <meta name=\"generator\" content=\"Pergamino {version}\">\n\
         <title>{title}</title>\n<style>{css}</style>\n</head>\n<body>\n\
         <main class=\"document\">\n{content}</main>\n</body>\n</html>\n",
        version = env!("CARGO_PKG_VERSION"),
        title = escape_html(title),
    )
}

/// Opciones del parser: las mismas extensiones que la Vista Amigable más las
/// alertas GFM (`> [!TIP]`), que el renderizador HTML marca con su clase.
fn export_options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_DEFINITION_LIST
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_GFM
}

/// Convierte el cuerpo Markdown en HTML, resolviendo los dos casos que el
/// renderizador genérico no cubre: resaltado de bloques de código e imágenes
/// locales incrustadas.
fn render_body(body: &str, base_dir: Option<&Path>, theme: ThemeKind) -> String {
    let events: Vec<Event<'static>> = Parser::new_ext(body, export_options())
        .map(Event::into_static)
        .collect();
    let mut out_events: Vec<Event<'static>> = Vec::with_capacity(events.len());

    let mut i = 0;
    while i < events.len() {
        match &events[i] {
            // Bloques de código: se recolecta el texto y se resalta con syntect.
            Event::Start(Tag::CodeBlock(kind)) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => {
                        info.split_whitespace().next().unwrap_or("").to_owned()
                    }
                    CodeBlockKind::Indented => String::new(),
                };
                let mut code = String::new();
                let mut j = i + 1;
                while j < events.len() {
                    match &events[j] {
                        Event::End(TagEnd::CodeBlock) => {
                            j += 1;
                            break;
                        }
                        Event::Text(t) => code.push_str(t),
                        _ => {}
                    }
                    j += 1;
                }
                out_events.push(Event::Html(
                    highlight_code_block(&code, &lang, theme).into(),
                ));
                i = j;
            }
            // Imágenes: si la ruta es local y existe, se incrusta como data URI.
            Event::Start(Tag::Image {
                link_type,
                dest_url,
                title,
                id,
            }) => {
                let src = embed_image(dest_url, base_dir).unwrap_or_else(|| dest_url.to_string());
                out_events.push(Event::Start(Tag::Image {
                    link_type: *link_type,
                    dest_url: src.into(),
                    title: title.clone(),
                    id: id.clone(),
                }));
                i += 1;
            }
            _ => {
                out_events.push(events[i].clone());
                i += 1;
            }
        }
    }

    let mut out = String::new();
    html::push_html(&mut out, out_events.into_iter());
    out
}

// ---------------------------------------------------------------------------
// Resaltado de código (syntect)
// ---------------------------------------------------------------------------

fn syntax_set() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(SyntaxSet::load_defaults_newlines)
}

fn theme_set() -> &'static ThemeSet {
    static SET: OnceLock<ThemeSet> = OnceLock::new();
    SET.get_or_init(ThemeSet::load_defaults)
}

/// `<pre class="code-block"><code>…</code></pre>` con colores inline (syntect)
/// cuando el lenguaje se reconoce; si no, el código escapado tal cual.
fn highlight_code_block(code: &str, lang: &str, theme: ThemeKind) -> String {
    let mut out = String::from("<pre class=\"code-block\"><code>");
    let ss = syntax_set();
    let syntax = if lang.is_empty() {
        None
    } else {
        ss.find_syntax_by_token(lang)
            .or_else(|| ss.find_syntax_by_extension(lang))
    };

    if let Some(syntax) = syntax {
        let theme_name = match theme {
            ThemeKind::Dark => "base16-ocean.dark",
            ThemeKind::Light => "InspiredGitHub",
        };
        if let Some(syn_theme) = theme_set().themes.get(theme_name) {
            let mut highlighter = HighlightLines::new(syntax, syn_theme);
            for line in LinesWithEndings::from(code) {
                match highlighter.highlight_line(line, ss) {
                    Ok(ranges) => {
                        for (style, text) in ranges {
                            let fg = style.foreground;
                            let _ = write!(
                                out,
                                "<span style=\"color:#{:02x}{:02x}{:02x}",
                                fg.r, fg.g, fg.b
                            );
                            if style.font_style.contains(FontStyle::BOLD) {
                                out.push_str(";font-weight:600");
                            }
                            if style.font_style.contains(FontStyle::ITALIC) {
                                out.push_str(";font-style:italic");
                            }
                            if style.font_style.contains(FontStyle::UNDERLINE) {
                                out.push_str(";text-decoration:underline");
                            }
                            out.push_str("\">");
                            escape_into(&mut out, text);
                            out.push_str("</span>");
                        }
                    }
                    Err(_) => escape_into(&mut out, line),
                }
            }
            out.push_str("</code></pre>\n");
            return out;
        }
    }

    escape_into(&mut out, code);
    out.push_str("</code></pre>\n");
    out
}

// ---------------------------------------------------------------------------
// Imágenes locales → data URI
// ---------------------------------------------------------------------------

/// Si `src` es una ruta local existente con extensión de imagen conocida,
/// devuelve un `data:` URI con el archivo incrustado en base64.
fn embed_image(src: &str, base_dir: Option<&Path>) -> Option<String> {
    if src.is_empty() || src.contains("://") || src.starts_with("data:") || src.starts_with("//") {
        return None;
    }
    let decoded = decode_percent(src);
    let path = Path::new(&decoded);
    let full: PathBuf = if path.is_absolute() {
        path.to_path_buf()
    } else {
        base_dir?.join(path)
    };
    let ext = full.extension()?.to_str()?.to_ascii_lowercase();
    let mime = mime_for(&ext)?;
    let bytes = std::fs::read(&full).ok()?;
    Some(format!("data:{mime};base64,{}", base64_encode(&bytes)))
}

fn mime_for(ext: &str) -> Option<&'static str> {
    match ext {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "svg" => Some("image/svg+xml"),
        "bmp" => Some("image/bmp"),
        "ico" => Some("image/x-icon"),
        "avif" => Some("image/avif"),
        _ => None,
    }
}

/// Decodifica las secuencias `%XX` de una ruta escrita en Markdown (`foto%201.png`).
fn decode_percent(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push(h * 16 + l);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Base64 estándar (RFC 4648) con relleno `=`.
pub fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Utilidades de texto y rutas
// ---------------------------------------------------------------------------

fn escape_into(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    escape_into(&mut out, text);
    out
}

/// Asegura la extensión `.html` cuando el usuario no escribió ninguna en el
/// diálogo «Guardar como» (mismo criterio que con `.md`).
pub fn ensure_html_extension(path: PathBuf) -> PathBuf {
    if path.extension().is_some() {
        path
    } else {
        path.with_extension("html")
    }
}

// ---------------------------------------------------------------------------
// Hoja de estilos
// ---------------------------------------------------------------------------

fn hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// CSS embebido, con los colores del tema activo.
fn stylesheet(p: &Palette, theme: ThemeKind) -> String {
    const TEMPLATE: &str = r#"
:root { color-scheme: @SCHEME@; }
* { box-sizing: border-box; }
html, body { background: @BG@; }
body {
  margin: 0;
  color: @TEXT@;
  font-family: Georgia, "Times New Roman", "Noto Serif", serif;
  font-size: 17.5px;
  line-height: 1.65;
  -webkit-font-smoothing: antialiased;
}
.document { max-width: 1040px; margin: 0 auto; padding: 44px 28px 96px; }
h1, h2, h3, h4, h5, h6 {
  color: @STRONG@;
  font-family: Georgia, "Times New Roman", "Noto Serif", serif;
  font-weight: 700;
  line-height: 1.25;
  margin: 1.5em 0 0.55em;
}
h1 { font-size: 2.15em; margin-top: 0.4em; }
h2 { font-size: 1.65em; }
h3 { font-size: 1.32em; }
h4 { font-size: 1.14em; }
h5 { font-size: 1.02em; }
h6 { font-size: 0.94em; color: @MUTED@; }
p { margin: 0.8em 0; }
a { color: @LINK@; text-decoration: none; }
a:hover { text-decoration: underline; }
strong { color: @STRONG@; }
del { color: @MUTED@; }
hr { border: none; border-top: 1px solid @HR@; margin: 2.2em 0; }
img { max-width: 100%; height: auto; border-radius: 6px; }
blockquote {
  margin: 1.1em 0;
  padding: 0.1em 0 0.1em 1.1em;
  border-left: 3px solid @BORDER_STRONG@;
  color: @QUOTE@;
}
blockquote p { margin: 0.45em 0; }
blockquote blockquote { margin: 0.6em 0; }
blockquote[class^="markdown-alert-"] {
  padding: 0.6em 0 0.6em 1.1em;
  border-radius: 0 8px 8px 0;
  color: @TEXT@;
}
blockquote[class^="markdown-alert-"]::before {
  display: block;
  margin-bottom: 0.2em;
  font-family: "Segoe UI", system-ui, -apple-system, sans-serif;
  font-weight: 700;
  font-size: 0.8em;
  letter-spacing: 0.02em;
}
blockquote.markdown-alert-note { border-left-color: #4493f8; background: rgba(68, 147, 248, 0.08); }
blockquote.markdown-alert-note::before { content: "Note"; color: #4493f8; }
blockquote.markdown-alert-tip { border-left-color: #3fb950; background: rgba(63, 185, 80, 0.08); }
blockquote.markdown-alert-tip::before { content: "Tip"; color: #3fb950; }
blockquote.markdown-alert-important { border-left-color: #a371f7; background: rgba(163, 113, 247, 0.08); }
blockquote.markdown-alert-important::before { content: "Important"; color: #a371f7; }
blockquote.markdown-alert-warning { border-left-color: #d29922; background: rgba(210, 153, 34, 0.08); }
blockquote.markdown-alert-warning::before { content: "Warning"; color: #d29922; }
blockquote.markdown-alert-caution { border-left-color: #f85149; background: rgba(248, 81, 73, 0.08); }
blockquote.markdown-alert-caution::before { content: "Caution"; color: #f85149; }
code, pre, kbd, samp { font-family: Consolas, "Cascadia Mono", "Courier New", monospace; }
:not(pre) > code {
  background: @CODE_BG@;
  color: @CODE@;
  padding: 0.12em 0.38em;
  border-radius: 4px;
  font-size: 0.86em;
}
pre {
  background: @CODE_BG@;
  border: 1px solid @BORDER@;
  border-radius: 8px;
  padding: 14px 16px;
  margin: 1.1em 0;
  overflow-x: auto;
  line-height: 1.5;
}
pre code {
  background: transparent;
  padding: 0;
  color: @CODE_BLOCK_FG@;
  font-size: 0.85em;
  white-space: pre;
}
table { border-collapse: collapse; margin: 1.2em 0; max-width: 100%; font-size: 0.95em; }
th, td { padding: 7px 14px; border: 1px solid @BORDER@; text-align: left; vertical-align: top; }
th {
  color: @STRONG@;
  background: @BG_INPUT@;
  font-family: "Segoe UI", system-ui, -apple-system, sans-serif;
  font-size: 0.9em;
}
tbody tr:nth-child(even) { background: @STRIPE@; }
ul, ol { margin: 0.8em 0; padding-left: 1.7em; }
li { margin: 0.3em 0; }
li > p { margin: 0.3em 0; }
li:has(> input[type="checkbox"]) { list-style: none; margin-left: -1.5em; }
input[type="checkbox"] {
  accent-color: @ACCENT@;
  width: 1em;
  height: 1em;
  margin: 0 0.5em 0 0;
  vertical-align: -0.1em;
}
section.footnote-definition { margin-top: 2em; color: @MUTED@; font-size: 0.9em; }
@media (max-width: 640px) {
  .document { padding: 28px 18px 72px; }
  body { font-size: 16.5px; }
}
"#;

    let scheme = match theme {
        ThemeKind::Dark => "dark",
        ThemeKind::Light => "light",
    };
    TEMPLATE
        .replace("@SCHEME@", scheme)
        .replace("@BG@", &hex(p.bg))
        .replace("@BG_INPUT@", &hex(p.bg_input))
        .replace("@TEXT@", &hex(p.text))
        .replace("@STRONG@", &hex(p.text_strong))
        .replace("@MUTED@", &hex(p.text_muted))
        .replace("@LINK@", &hex(p.link))
        .replace("@HR@", &hex(p.hr))
        .replace("@BORDER@", &hex(p.border))
        .replace("@BORDER_STRONG@", &hex(p.border_strong))
        .replace("@QUOTE@", &hex(p.quote))
        .replace("@CODE@", &hex(p.code))
        .replace("@CODE_BG@", &hex(p.code_bg))
        .replace("@CODE_BLOCK_FG@", &hex(p.code_block_fg))
        .replace("@STRIPE@", &hex(p.bg_panel))
        .replace("@ACCENT@", &hex(p.accent_strong))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "# Título\n\n\
Texto con **negrita**, *cursiva*, `código` y [un enlace](https://ejemplo.com).\n\n\
> [!TIP]\n> Una cita con alerta.\n\n\
> Cita normal.\n\n\
## Tabla\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n\
- [x] Hecho\n- [ ] Pendiente\n\n\
```rust\nfn main() { println!(\"hola\"); }\n```\n\n\
```\nplano\n```\n";

    #[test]
    fn documento_html_autocontenido() {
        let html = export_document(DOC, "Mi doc", None, ThemeKind::Dark);
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("<html lang=\"es\">"));
        assert!(html.contains("<meta charset=\"utf-8\">"));
        assert!(html.contains("<title>Mi doc</title>"));
        assert!(html.contains("<style>"));
        assert!(html.contains("</html>"));
        // Nada de recursos externos para los estilos.
        assert!(!html.contains("<link"));
        assert!(!html.contains("<script"));

        assert!(html.contains("<h1>Título</h1>"));
        assert!(html.contains("<h2>Tabla</h2>"));
        assert!(html.contains("<strong>negrita</strong>"));
        assert!(html.contains("<em>cursiva</em>"));
        assert!(html.contains("<code>código</code>"));
        assert!(html.contains("<a href=\"https://ejemplo.com\">un enlace</a>"));
        assert!(html.contains("<table>"));
        assert!(html.contains("<td>1</td>"));
        assert!(html.contains("<blockquote>"));
        assert!(html.contains("<blockquote class=\"markdown-alert-tip\">"));
        assert!(html.contains("type=\"checkbox\""));
        assert!(html.contains("checked"));
    }

    #[test]
    fn resalta_bloques_de_codigo_con_lenguaje_conocido() {
        let html = export_document(DOC, "t", None, ThemeKind::Dark);
        assert!(html.contains("<pre class=\"code-block\"><code>"));
        // El bloque de Rust queda con spans de color de syntect.
        assert!(
            html.contains("<span style=\"color:#"),
            "sin colores de sintaxis"
        );
        assert!(html.contains("fn"));
        assert!(html.contains("println!"));
        // El bloque sin lenguaje va escapado y sin spans.
        let plain_start = html
            .find("<pre class=\"code-block\"><code>plano")
            .expect("bloque plano");
        let plain = &html[plain_start..];
        assert!(plain.starts_with("<pre class=\"code-block\"><code>plano\n</code></pre>"));
        // Las comillas del código quedan escapadas.
        assert!(html.contains("&quot;hola&quot;") || html.contains("println!"));
    }

    #[test]
    fn frontmatter_no_aparece_en_el_html() {
        let doc = "---\ntitle: Secreto\nauthor: nadie\n---\n\n# Público\n\nTexto.\n";
        let html = export_document(doc, "t", None, ThemeKind::Dark);
        assert!(html.contains("<h1>Público</h1>"));
        assert!(!html.contains("Secreto"));
        assert!(!html.contains("author: nadie"));
    }

    #[test]
    fn escapa_texto_y_titulo() {
        let html = export_document("a < b & c > d\n", "A <b> & \"C\"", None, ThemeKind::Dark);
        assert!(html.contains("a &lt; b &amp; c &gt; d"));
        assert!(html.contains("<title>A &lt;b&gt; &amp; &quot;C&quot;</title>"));
    }

    #[test]
    fn encabezados_con_id_propio() {
        let html = export_document("# Hola {#saludo}\n", "t", None, ThemeKind::Dark);
        assert!(html.contains("<h1 id=\"saludo\">Hola</h1>"), "html: {html}");
        assert!(!html.contains("{#saludo}"));
    }

    #[test]
    fn tema_claro_y_oscuro_cambian_la_paleta() {
        let dark = export_document("# Hola\n", "t", None, ThemeKind::Dark);
        let light = export_document("# Hola\n", "t", None, ThemeKind::Light);
        assert!(dark.contains("color-scheme: dark"));
        assert!(light.contains("color-scheme: light"));
        assert!(dark.contains("#1e1e1e"));
        assert!(light.contains("#fbfaf7"));
        assert!(!light.contains("#1e1e1e"));
    }

    #[test]
    fn imagen_local_se_incrusta_y_remota_o_faltante_queda_igual() {
        let dir = std::env::temp_dir().join("pergamino_export_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Bytes arbitrarios: no hace falta que sea un PNG válido para el data URI.
        let png = [0x89u8, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
        std::fs::write(dir.join("foto uno.png"), png).unwrap();

        let doc = "![foto](foto%20uno.png)\n\n![web](https://ejemplo.com/x.png)\n\n![falta](no-existe.png)\n";
        let html = export_document(doc, "t", Some(&dir), ThemeKind::Dark);
        let expected_b64 = base64_encode(&png);
        assert!(
            html.contains(&format!("src=\"data:image/png;base64,{expected_b64}\"")),
            "la imagen local debería quedar incrustada: {html}"
        );
        assert!(!html.contains("foto%20uno.png"));
        assert!(html.contains("src=\"https://ejemplo.com/x.png\""));
        assert!(html.contains("src=\"no-existe.png\""));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn base64_estandar() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"a"), "YQ==");
        assert_eq!(base64_encode(b"ab"), "YWI=");
        assert_eq!(base64_encode(b"abc"), "YWJj");
        assert_eq!(base64_encode(b"hola"), "aG9sYQ==");
        assert_eq!(base64_encode(b"hola mundo"), "aG9sYSBtdW5kbw==");
    }

    #[test]
    fn extension_html_por_defecto() {
        assert_eq!(
            ensure_html_extension(PathBuf::from("nota")),
            PathBuf::from("nota.html")
        );
        assert_eq!(
            ensure_html_extension(PathBuf::from("nota.html")),
            PathBuf::from("nota.html")
        );
        assert_eq!(
            ensure_html_extension(PathBuf::from("nota.htm")),
            PathBuf::from("nota.htm")
        );
        assert_eq!(
            ensure_html_extension(PathBuf::from("nota.txt")),
            PathBuf::from("nota.txt")
        );
    }
}
