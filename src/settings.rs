//! Preferencias persistentes del usuario: tema y archivos recientes.
//!
//! Se guardan en `%APPDATA%\pergamino\settings.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::theme::ThemeKind;

const MAX_RECENT: usize = 8;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub theme: Option<String>,
    #[serde(default)]
    pub recent: Vec<PathBuf>,
    /// ¿Está visible el panel del esquema de títulos? (`None` = sí, por defecto).
    #[serde(default)]
    pub outline: Option<bool>,
}

impl Settings {
    pub fn path() -> Option<PathBuf> {
        let base = std::env::var_os("APPDATA").map(PathBuf::from)?;
        Some(base.join("pergamino").join("settings.json"))
    }

    pub fn load() -> Self {
        Self::path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }

    pub fn theme(&self) -> ThemeKind {
        self.theme
            .as_deref()
            .and_then(ThemeKind::from_str)
            .unwrap_or(ThemeKind::Dark)
    }

    pub fn set_theme(&mut self, theme: ThemeKind) {
        self.theme = Some(theme.as_str().to_owned());
        self.save();
    }

    /// El esquema de títulos se muestra por defecto hasta que el usuario lo oculta.
    pub fn outline_visible(&self) -> bool {
        self.outline.unwrap_or(true)
    }

    pub fn set_outline(&mut self, visible: bool) {
        self.outline = Some(visible);
        self.save();
    }

    /// Coloca la ruta al principio de la lista de recientes (sin duplicados).
    pub fn touch_recent(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(MAX_RECENT);
        self.save();
    }

    pub fn remove_recent(&mut self, path: &Path) {
        let before = self.recent.len();
        self.recent.retain(|p| p != path);
        if self.recent.len() != before {
            self.save();
        }
    }
}
