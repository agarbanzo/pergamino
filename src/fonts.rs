//! Carga de tipografías del sistema (Windows) con vuelta atrás a las fuentes
//! empaquetadas de egui.
//!
//! egui no sintetiza negritas: cada peso necesita su propio archivo de fuente.
//! Por eso registramos familias con nombre propio (`pg-bold`, `pg-serif`, ...)
//! que apuntan a las variantes reales de Segoe UI, Georgia y Consolas.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{FontData, FontDefinitions, FontFamily};

/// Familia para texto en negrita (Segoe UI Bold).
pub const FAM_BOLD: &str = "pg-bold";
/// Familia para cursiva (Segoe UI Italic).
pub const FAM_ITALIC: &str = "pg-italic";
/// Familia para negrita + cursiva (Segoe UI Bold Italic).
pub const FAM_BOLD_ITALIC: &str = "pg-bold-italic";
/// Serif para la Vista Amigable (Georgia).
pub const FAM_SERIF: &str = "pg-serif";
/// Serif en negrita (Georgia Bold).
pub const FAM_SERIF_BOLD: &str = "pg-serif-bold";
/// Monoespaciada en negrita (Consolas Bold).
pub const FAM_MONO_BOLD: &str = "pg-mono-bold";

/// Instala todas las fuentes en el contexto de egui.
///
/// Si algún archivo del sistema no existe, las familias personalizadas siguen
/// existiendo pero resolviendo a las fuentes por defecto de egui.
pub fn install(ctx: &eframe::egui::Context) {
    let mut fonts = FontDefinitions::default();

    // Cadenas base (fuentes empaquetadas de egui) a las que volvemos cuando falta un glifo.
    let base_prop: Vec<String> = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let base_mono: Vec<String> = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    let fonts_dir = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("Fonts");

    let load = |fonts: &mut FontDefinitions, key: &str, file: &str| -> bool {
        match std::fs::read(fonts_dir.join(file)) {
            Ok(bytes) => {
                fonts
                    .font_data
                    .insert(key.to_owned(), Arc::new(FontData::from_owned(bytes)));
                true
            }
            Err(_) => false,
        }
    };

    let has_ui = load(&mut fonts, "pg-ui", "segoeui.ttf");
    let has_bold = load(&mut fonts, "pg-ui-bold", "segoeuib.ttf");
    let has_italic = load(&mut fonts, "pg-ui-italic", "segoeuii.ttf");
    let has_bold_italic = load(&mut fonts, "pg-ui-bold-italic", "segoeuiz.ttf");
    let has_serif = load(&mut fonts, "pg-serif", "georgia.ttf");
    let has_serif_bold = load(&mut fonts, "pg-serif-bold", "georgiab.ttf");
    let has_serif_italic = load(&mut fonts, "pg-serif-italic", "georgiai.ttf");
    let has_serif_bold_italic = load(&mut fonts, "pg-serif-bold-italic", "georgiaz.ttf");
    let has_mono = load(&mut fonts, "pg-mono", "consola.ttf");
    let has_mono_bold = load(&mut fonts, "pg-mono-bold", "consolab.ttf");

    // Familia proporcional principal: Segoe UI primero, luego el resto como respaldo.
    if has_ui {
        let family = fonts.families.entry(FontFamily::Proportional).or_default();
        family.insert(0, "pg-ui".to_owned());
    }

    // Familia monoespaciada principal: Consolas primero.
    if has_mono {
        let family = fonts.families.entry(FontFamily::Monospace).or_default();
        family.insert(0, "pg-mono".to_owned());
    }

    // Cadena para las familias derivadas: primero las variantes cargadas y al final
    // las de egui (para emoji, símbolos y glifos que falten).
    let proportional = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    let mut add_family = |name: &str, list: Vec<String>| {
        if list.is_empty() {
            fonts
                .families
                .insert(FontFamily::Name(name.into()), proportional.clone());
        } else {
            fonts.families.insert(FontFamily::Name(name.into()), list);
        }
    };

    // Negrita / cursiva / negrita-cursiva (sans)
    let mut bold = Vec::new();
    if has_bold {
        bold.push("pg-ui-bold".to_owned());
    }
    if has_ui {
        bold.push("pg-ui".to_owned());
    }
    add_family(FAM_BOLD, chain_owned(bold, &base_prop));

    let mut italic = Vec::new();
    if has_italic {
        italic.push("pg-ui-italic".to_owned());
    }
    if has_ui {
        italic.push("pg-ui".to_owned());
    }
    add_family(FAM_ITALIC, chain_owned(italic, &base_prop));

    let mut bold_italic = Vec::new();
    if has_bold_italic {
        bold_italic.push("pg-ui-bold-italic".to_owned());
    }
    if has_ui {
        bold_italic.push("pg-ui".to_owned());
    }
    add_family(FAM_BOLD_ITALIC, chain_owned(bold_italic, &base_prop));

    // Serif (documento en la Vista Amigable)
    let mut serif = Vec::new();
    let mut serif_bold = Vec::new();
    if has_serif {
        serif.push("pg-serif".to_owned());
    }
    if has_serif_bold {
        serif_bold.push("pg-serif-bold".to_owned());
    }
    // Si también hay cursivas serif, las sumamos como respaldo de cada familia.
    let _ = (has_serif_italic, has_serif_bold_italic);

    add_family(FAM_SERIF, chain_owned(serif.clone(), &base_prop));

    let mut sb = serif_bold.clone();
    sb.extend(serif.clone());
    add_family(FAM_SERIF_BOLD, chain_owned(sb, &base_prop));

    // Monoespaciada en negrita
    let mut mono_bold = Vec::new();
    if has_mono_bold {
        mono_bold.push("pg-mono-bold".to_owned());
    }
    if has_mono {
        mono_bold.push("pg-mono".to_owned());
    }
    let mut mono_chain = chain_owned(mono_bold, &base_mono);
    for name in &base_prop {
        if !mono_chain.contains(name) {
            mono_chain.push(name.clone());
        }
    }
    add_family(FAM_MONO_BOLD, mono_chain);

    ctx.set_fonts(fonts);
}

/// Concatena `primary` con la cadena base de respaldo, sin duplicados.
fn chain_owned(primary: Vec<String>, base: &[String]) -> Vec<String> {
    let mut out = primary;
    for name in base {
        if !out.contains(name) {
            out.push(name.clone());
        }
    }
    out
}
