//! Lectura y escritura de archivos Markdown con preservación de fin de línea.

use std::path::Path;

/// Resultado de cargar un archivo.
pub struct LoadedFile {
    /// Contenido normalizado a `\n` (así trabaja el editor).
    pub text: String,
    /// `true` si el archivo original usaba CRLF (Windows); se respeta al guardar.
    pub crlf: bool,
}

/// Lee un archivo de texto UTF-8 y normaliza sus saltos de línea a `\n`.
pub fn read_markdown(path: &Path) -> Result<LoadedFile, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("No se pudo leer el archivo.\n\n{e}"))?;

    // Quitar BOM UTF-8 si existe
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);

    let raw = String::from_utf8(bytes.to_vec()).map_err(|_| {
        "El archivo no está codificado en UTF-8, que es el único formato que Pergamino puede abrir por ahora.".to_owned()
    })?;

    let crlf = raw.contains("\r\n");
    let text = raw.replace("\r\n", "\n").replace('\r', "\n");
    Ok(LoadedFile { text, crlf })
}

/// Escribe el contenido en disco respetando el estilo de fin de línea elegido.
pub fn write_markdown(path: &Path, text: &str, crlf: bool) -> Result<(), String> {
    // Normalizar por si el texto contiene CRLF (por ejemplo, pegado desde el portapapeles).
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let out = if crlf {
        normalized.replace('\n', "\r\n")
    } else {
        normalized
    };
    std::fs::write(path, out).map_err(|e| format!("No se pudo guardar el archivo.\n\n{e}"))
}

/// Devuelve el nombre visible de un archivo (última componente de la ruta).
pub fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// Asegura que la ruta tenga una extensión de Markdown cuando el usuario no
/// escribió ninguna en el diálogo "Guardar como".
pub fn ensure_markdown_extension(path: std::path::PathBuf) -> std::path::PathBuf {
    if path.extension().is_some() {
        path
    } else {
        path.with_extension("md")
    }
}
