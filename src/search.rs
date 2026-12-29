//! Búsqueda y reemplazo de texto dentro de un documento.
//!
//! Las coincidencias se calculan sobre el texto Markdown original (el que se
//! edita) y se devuelven como rangos de bytes ordenados y sin solaparse.

use std::ops::Range;

/// ¿Es `c` parte de una palabra a efectos de la opción «palabras completas»?
/// Letras, dígitos y guion bajo (incluye letras acentuadas y ñ).
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Busca todas las apariciones (no solapadas) de `query` en `text`.
///
/// - `case_sensitive = false` compara sin distinguir mayúsculas/minúsculas
///   (incluidos acentos como «Canción» ↔ «canción»).
/// - `whole_word = true` exige que la coincidencia no esté pegada a letras,
///   dígitos ni guion bajo.
pub fn find_matches(
    text: &str,
    query: &str,
    case_sensitive: bool,
    whole_word: bool,
) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }

    // Texto «plegado» a minúsculas con el mapa de cada carácter a su byte en
    // el original, para que los índices del plegado vuelvan al texto real.
    let (folded, map) = if case_sensitive {
        (String::new(), Vec::new())
    } else {
        fold_with_map(text)
    };
    let needle = if case_sensitive {
        query.to_owned()
    } else {
        query.to_lowercase()
    };
    if needle.is_empty() {
        return Vec::new();
    }
    let hay: &str = if case_sensitive { text } else { &folded };

    let mut out = Vec::new();
    let mut from = 0usize;
    while from < hay.len() {
        let Some(rel) = hay[from..].find(&needle) else {
            break;
        };
        let hs = from + rel;
        let he = hs + needle.len();

        let mapped = if case_sensitive {
            Some((hs, he))
        } else {
            match (orig_offset(&map, hs), orig_offset(&map, he)) {
                (Some(a), Some(b)) => Some((a, b)),
                _ => None,
            }
        };

        if let Some((os, oe)) = mapped {
            let boundaries_ok = if whole_word {
                let before = text[..os]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !is_word_char(c));
                let after = text[oe..].chars().next().is_none_or(|c| !is_word_char(c));
                before && after
            } else {
                true
            };
            if boundaries_ok {
                out.push(os..oe);
            }
        }
        // Las coincidencias no se solapan: seguir desde el final de esta.
        from = he;
    }
    out
}

/// Pasa `text` a minúsculas guardando, por cada carácter original, su byte en
/// el texto original y su byte en el plegado (más un centinela final).
fn fold_with_map(text: &str) -> (String, Vec<(usize, usize)>) {
    let mut folded = String::with_capacity(text.len());
    let mut map = Vec::with_capacity(text.len() + 1);
    for (orig, ch) in text.char_indices() {
        map.push((folded.len(), orig));
        folded.extend(ch.to_lowercase());
    }
    map.push((folded.len(), text.len()));
    (folded, map)
}

/// Byte del texto original para un byte del texto plegado (si es un límite de carácter).
fn orig_offset(map: &[(usize, usize)], folded_off: usize) -> Option<usize> {
    map.binary_search_by_key(&folded_off, |&(f, _)| f)
        .ok()
        .map(|i| map[i].1)
}

/// Reemplaza en `text` todos los rangos indicados (ordenados y sin solaparse)
/// por `replacement`. Los rangos inválidos se ignoran.
pub fn replace_all(text: &str, ranges: &[Range<usize>], replacement: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0usize;
    for r in ranges {
        if r.start < last || r.end > text.len() || r.start > r.end {
            continue;
        }
        if !text.is_char_boundary(r.start) || !text.is_char_boundary(r.end) {
            continue;
        }
        out.push_str(&text[last..r.start]);
        out.push_str(replacement);
        last = r.end;
    }
    out.push_str(&text[last..]);
    out
}

/// Etiqueta estable para la caché del resaltado del editor: cambia si cambian
/// las coincidencias o la coincidencia activa.
pub fn paint_tag(matches: &[Range<usize>], active: Option<usize>) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut mix = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    mix(matches.len() as u64);
    for r in matches {
        mix(r.start as u64);
        mix(r.end as u64);
    }
    mix(active.map(|a| a as u64 + 1).unwrap_or(0));
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found<'a>(text: &'a str, query: &str, cs: bool, ww: bool) -> Vec<&'a str> {
        find_matches(text, query, cs, ww)
            .into_iter()
            .map(|r| &text[r])
            .collect()
    }

    #[test]
    fn encuentra_todas_las_apariciones() {
        let text = "hola mundo, hola de nuevo. HOLA";
        assert_eq!(found(text, "hola", true, false), vec!["hola", "hola"]);
        assert_eq!(
            found(text, "hola", false, false),
            vec!["hola", "hola", "HOLA"]
        );
        let rs = find_matches(text, "hola", false, false);
        assert_eq!(rs[0], 0..4);
        assert_eq!(rs[1], 12..16);
        assert_eq!(rs[2], 27..31);
    }

    #[test]
    fn sin_distinguir_mayusculas_con_acentos() {
        let text = "Canción, CANCIÓN y canción. También ÑANDÚ y ñandú.";
        assert_eq!(found(text, "canción", false, false).len(), 3);
        assert_eq!(found(text, "canción", true, false), vec!["canción"]);
        assert_eq!(found(text, "ñandú", false, false), vec!["ÑANDÚ", "ñandú"]);
        // Los rangos son bytes del texto original.
        let rs = find_matches(text, "canción", false, false);
        assert!(text.is_char_boundary(rs[0].start) && text.is_char_boundary(rs[0].end));
        assert_eq!(&text[rs[1].clone()], "CANCIÓN");
    }

    #[test]
    fn palabras_completas() {
        let text = "casa casado casa_casa casa. (casa)";
        assert_eq!(
            found(text, "casa", true, true),
            vec!["casa", "casa", "casa"]
        );
        assert_eq!(found("casa", "casa", true, true), vec!["casa"]);
        assert!(found("casado", "casa", true, true).is_empty());
        assert!(found("_casa", "casa", true, true).is_empty());
        // Números y letras cuentan como parte de palabra.
        assert!(found("casa1", "casa", true, true).is_empty());
    }

    #[test]
    fn consulta_vacia_o_sin_resultados() {
        assert!(find_matches("hola", "", false, false).is_empty());
        assert!(find_matches("hola", "adiós", false, false).is_empty());
        assert!(find_matches("", "hola", false, false).is_empty());
    }

    #[test]
    fn no_se_solapan() {
        let text = "aaaa";
        assert_eq!(find_matches(text, "aa", true, false), vec![0..2, 2..4]);
        assert_eq!(find_matches("aaa", "aa", true, false), vec![0..2]);
    }

    #[test]
    fn reemplaza_todos_los_rangos() {
        let text = "hola mundo, hola de nuevo";
        let rs = find_matches(text, "hola", true, false);
        assert_eq!(
            replace_all(text, &rs, "adiós"),
            "adiós mundo, adiós de nuevo"
        );
        // Reemplazo que contiene la consulta.
        let rs = find_matches("a a a", "a", true, false);
        assert_eq!(replace_all("a a a", &rs, "aa"), "aa aa aa");
        // Sin rangos: el texto queda igual.
        assert_eq!(replace_all(text, &[], "x"), text);
    }

    #[test]
    fn etiqueta_de_pintado_cambia_con_las_coincidencias() {
        let uno: Vec<Range<usize>> = std::iter::once(0usize..4).collect();
        let dos: Vec<Range<usize>> = vec![0..4, 10..14];
        let a = paint_tag(&uno, Some(0));
        let b = paint_tag(&dos, Some(0));
        let c = paint_tag(&dos, Some(1));
        assert_ne!(a, b);
        assert_ne!(b, c);
        assert_eq!(a, paint_tag(&uno, Some(0)));
    }
}
