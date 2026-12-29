//! Estado y lógica de la aplicación Pergamino.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Key, KeyboardShortcut, Layout,
    Margin, Modifiers, RichText, Sense, Stroke, StrokeKind, ViewportCommand,
};
use egui_commonmark::CommonMarkCache;

use crate::editor;
use crate::export;
use crate::file_io;
use crate::fonts;
use crate::friendly;
use crate::highlight::{Highlighter, SearchPaint, fnv1a};
use crate::outline::{self, Heading};
use crate::search;
use crate::settings::Settings;
use crate::theme::{self, Palette, ThemeKind};
use crate::widgets::{self, ButtonKind};

/// Modo de visualización del documento.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ViewMode {
    /// Edición en modo nativo, con los marks visibles y resaltados.
    Edit,
    /// "Vista Amigable": el documento renderizado, listo para leer.
    Read,
}

/// Acción que quedó esperando la decisión del usuario sobre cambios sin guardar.
#[derive(Clone, PartialEq, Eq)]
enum PendingAction {
    /// Cerrar la pestaña indicada.
    CloseTab(u64),
    /// Cerrar la ventana; `discarded` son las pestañas cuyo cambio ya se descartó.
    CloseWindow { discarded: Vec<u64> },
}

enum Dialog {
    Unsaved { tab: u64, action: PendingAction },
    Error { title: String, message: String },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Decision {
    Save,
    Discard,
    Cancel,
}

enum WelcomeAction {
    OpenDialog,
    New,
    OpenPath(PathBuf),
}

enum TabBarAction {
    None,
    Select(usize),
    Close(u64),
    New,
}

/// Atajos detectados en el cuadro (se consumen una sola vez).
#[derive(Default)]
struct Shortcuts {
    save_as: bool,
    save: bool,
    export_html: bool,
    open: bool,
    new: bool,
    toggle_mode: bool,
    close_tab: bool,
    next_tab: bool,
    prev_tab: bool,
    toggle_outline: bool,
    find: bool,
    replace: bool,
    escape: bool,
}

/// Acciones que puede disparar la barra de buscar / reemplazar.
enum SearchAction {
    None,
    Next,
    Prev,
    ToggleCase,
    ToggleWord,
    ToggleReplaceRow,
    ReplaceCurrent,
    ReplaceAll,
    Close,
}

/// Estado de la barra de buscar / reemplazar de una pestaña.
#[derive(Default)]
struct SearchState {
    open: bool,
    replace: bool,
    query: String,
    replacement: String,
    case_sensitive: bool,
    whole_word: bool,
    /// Pedir foco en el campo de búsqueda (o en el de reemplazo) en el próximo cuadro.
    focus_query: bool,
    focus_replace: bool,
    /// Coincidencias sobre el texto Markdown original (modo Editar y reemplazos).
    matches: Vec<Range<usize>>,
    /// Clave con la que se calcularon `matches` (0 = hay que recalcular).
    matches_key: u64,
    /// Coincidencia activa en modo Editar.
    active: usize,
    /// Rango al que desplazar el editor (bytes) tras navegar o reemplazar.
    editor_jump: Option<Range<usize>>,
    /// Última sincronización con el motor de búsqueda de la Vista Amigable:
    /// (consulta, mayúsculas, palabras completas, hash del texto).
    read_sync: Option<(String, bool, bool, u64)>,
    /// Contador y coincidencia activa leídos de la Vista Amigable.
    read_total: usize,
    read_active: Option<usize>,
}

/// Clave para saber si hay que recalcular las coincidencias (nunca 0).
fn search_key(text: &str, query: &str, case_sensitive: bool, whole_word: bool) -> u64 {
    let mut h = fnv1a(text.as_bytes()).rotate_left(17);
    h ^= fnv1a(query.as_bytes());
    h = h.rotate_left(9) ^ (case_sensitive as u64 | ((whole_word as u64) << 1));
    if h == 0 { 1 } else { h }
}

impl SearchState {
    /// ¿Hay una búsqueda abierta con consulta (para pintar coincidencias)?
    fn is_active(&self) -> bool {
        self.open && !self.query.is_empty()
    }

    /// Recalcula las coincidencias sobre `text` si cambió el texto, la consulta
    /// o las opciones.
    fn sync_matches(&mut self, text: &str) {
        let key = search_key(text, &self.query, self.case_sensitive, self.whole_word);
        if key != self.matches_key {
            self.matches =
                search::find_matches(text, &self.query, self.case_sensitive, self.whole_word);
            self.matches_key = key;
        }
        if self.active >= self.matches.len() {
            self.active = 0;
        }
    }

    /// Rango de la coincidencia activa en modo Editar.
    fn active_range(&self) -> Option<Range<usize>> {
        if self.matches.is_empty() {
            None
        } else {
            self.matches.get(self.active).cloned()
        }
    }
}

/// Captura de pantalla de desarrollo (`--screenshot <ruta.png>`): espera unos
/// cuadros a que la interfaz se asiente, pide la captura y cierra al guardarla.
struct ScreenshotJob {
    path: PathBuf,
    frames: u32,
    requested: bool,
    saved: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// Guarda una captura de egui como PNG.
fn save_screenshot(path: &Path, image: &egui::ColorImage) -> Result<(), String> {
    let (w, h) = (image.width() as u32, image.height() as u32);
    image::RgbaImage::from_raw(w, h, image.as_raw().to_vec())
        .ok_or_else(|| "tamaño de imagen inválido".to_owned())?
        .save(path)
        .map_err(|e| e.to_string())
}

/// Una pestaña: un documento abierto con su propio estado de edición y lectura.
struct Tab {
    /// Identificador estable (clave de los ids de egui y de los diálogos).
    id: u64,
    /// Texto en edición.
    text: String,
    /// Copia del texto tal como se guardó (o se cargó) por última vez.
    saved: String,
    path: Option<PathBuf>,
    /// El archivo original usa CRLF; se respeta al guardar.
    crlf: bool,
    mode: ViewMode,
    cache: CommonMarkCache,
    highlighter: Highlighter,
    /// Esquema de títulos del documento (se recalcula cuando cambia el texto).
    outline: Vec<Heading>,
    outline_hash: u64,
    /// Copia del texto con las anclas `{#pg-hN}` para la Vista Amigable.
    render_text: String,
    render_dirty: bool,
    /// Título al que hay que saltar (índice en `outline`), pedido desde el panel.
    pending_heading: Option<usize>,
    /// Barra de buscar / reemplazar de esta pestaña.
    search: SearchState,
    focus_editor: bool,
    scroll_to_top: bool,
}

impl Tab {
    /// Pestaña nueva, vacía y sin archivo.
    fn untitled(id: u64) -> Self {
        Self {
            id,
            text: String::new(),
            saved: String::new(),
            path: None,
            crlf: false,
            mode: ViewMode::Edit,
            cache: CommonMarkCache::default(),
            highlighter: Highlighter::default(),
            outline: Vec::new(),
            outline_hash: 0,
            render_text: String::new(),
            render_dirty: false,
            pending_heading: None,
            search: SearchState::default(),
            focus_editor: true,
            scroll_to_top: true,
        }
    }

    /// Pestaña recién cargada desde disco.
    fn from_loaded(id: u64, path: PathBuf, loaded: file_io::LoadedFile) -> Self {
        Self {
            id,
            text: loaded.text.clone(),
            saved: loaded.text,
            path: Some(path),
            crlf: loaded.crlf,
            mode: ViewMode::Edit,
            cache: CommonMarkCache::default(),
            highlighter: Highlighter::default(),
            outline: Vec::new(),
            outline_hash: 0,
            render_text: String::new(),
            render_dirty: false,
            pending_heading: None,
            search: SearchState::default(),
            focus_editor: true,
            scroll_to_top: true,
        }
    }

    /// Recalcula el esquema de títulos si el texto cambió.
    fn ensure_outline(&mut self) {
        let hash = fnv1a(self.text.as_bytes());
        if hash != self.outline_hash {
            self.outline = outline::extract(&self.text);
            self.outline_hash = hash;
            self.render_dirty = true;
            self.pending_heading = None;
        }
    }

    fn is_dirty(&self) -> bool {
        self.text != self.saved
    }

    fn file_name(&self) -> String {
        self.path
            .as_deref()
            .map(file_io::display_name)
            .unwrap_or_else(|| "Sin título".to_owned())
    }

    /// Pestaña «Sin título» recién creada, sin tocar: se puede reutilizar al
    /// abrir un archivo en lugar de dejar una pestaña vacía de más.
    fn is_pristine_untitled(&self) -> bool {
        self.path.is_none() && self.text.is_empty() && self.saved.is_empty()
    }
}

/// Índice de la pestaña que queda activa tras cerrar la pestaña `closed`
/// cuando había `len_before` pestañas y la activa era `active`.
fn active_after_close(active: usize, closed: usize, len_before: usize) -> usize {
    if len_before <= 1 {
        return 0;
    }
    let new_len = len_before - 1;
    if closed < active {
        active - 1
    } else if closed == active {
        closed.min(new_len - 1)
    } else {
        active.min(new_len - 1)
    }
}

/// Siguiente índice al rotar entre `len` pestañas con `delta` (±1).
fn cycle_index(active: usize, len: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    let l = len as isize;
    (((active as isize + delta) % l + l) % l) as usize
}

/// Ajusta un rango mapeado al rango de una coincidencia literal del texto
/// original si se solapan. El motor de búsqueda de la Vista Amigable puede
/// desfasar un byte los rangos dentro de código en línea (`Code`), y aquí se
/// prefiere siempre la coincidencia real sobre el Markdown original.
fn snap_to_raw_match(mapped: Range<usize>, raw_matches: &[Range<usize>]) -> Range<usize> {
    raw_matches
        .iter()
        .find(|m| m.start < mapped.end && m.end > mapped.start)
        .cloned()
        .unwrap_or(mapped)
}

/// Índice de carácter (lo que esperan los cursor de egui) para un byte del
/// texto, con protección para bytes que caen en medio de un carácter UTF-8.
fn byte_to_char_index(text: &str, byte: usize) -> usize {
    let mut byte = byte.min(text.len());
    while byte > 0 && !text.is_char_boundary(byte) {
        byte -= 1;
    }
    text[..byte].chars().count()
}

pub struct PergaminoApp {
    // --- Documentos abiertos ---
    tabs: Vec<Tab>,
    /// Índice de la pestaña activa (válido cuando `tabs` no está vacío).
    active: usize,
    next_tab_id: u64,

    // --- Apariencia ---
    theme: ThemeKind,
    settings: Settings,
    /// ¿Está visible el panel lateral del esquema de títulos?
    outline_visible: bool,

    // --- Estado efímero de la interfaz ---
    dialog: Option<Dialog>,
    allow_close: bool,
    toast_msg: Option<String>,
    toast_until: f64,
    last_title: String,
    screenshot: Option<ScreenshotJob>,
}

impl PergaminoApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        initial_files: Vec<PathBuf>,
        screenshot: Option<PathBuf>,
    ) -> Self {
        theme::install(&cc.egui_ctx);

        let settings = Settings::load();
        let theme = settings.theme();
        let outline_visible = settings.outline_visible();
        cc.egui_ctx.set_theme(theme.to_egui());

        let mut app = Self {
            tabs: Vec::new(),
            active: 0,
            next_tab_id: 1,
            theme,
            settings,
            outline_visible,
            dialog: None,
            allow_close: false,
            toast_msg: None,
            toast_until: 0.0,
            last_title: String::new(),
            screenshot: screenshot.map(|path| ScreenshotJob {
                path,
                frames: 0,
                requested: false,
                saved: Default::default(),
            }),
        };

        for path in &initial_files {
            app.open_path(&cc.egui_ctx, path);
        }
        app
    }

    // -----------------------------------------------------------------------
    // Pestañas
    // -----------------------------------------------------------------------

    fn tab_index(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    fn tab_index_by_path(&self, path: &Path) -> Option<usize> {
        let target = path.to_string_lossy().to_lowercase();
        self.tabs.iter().position(|t| {
            t.path
                .as_deref()
                .is_some_and(|p| p.to_string_lossy().to_lowercase() == target)
        })
    }

    fn alloc_tab_id(&mut self) -> u64 {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        id
    }

    /// Activa una pestaña existente y le da el foco al editor si está en modo Editar.
    fn activate(&mut self, idx: usize) {
        if idx < self.tabs.len() && idx != self.active {
            self.active = idx;
            let tab = &mut self.tabs[idx];
            if tab.mode == ViewMode::Edit {
                tab.focus_editor = true;
            }
        }
    }

    /// Rota entre pestañas abiertas (`+1` siguiente, `-1` anterior).
    fn cycle_tab(&mut self, delta: isize) {
        let len = self.tabs.len();
        if len < 2 {
            return;
        }
        let next = cycle_index(self.active, len, delta);
        self.activate(next);
    }

    /// Crea una pestaña nueva (o reutiliza la pestaña «Sin título» vacía si ya
    /// está al frente).
    fn new_tab(&mut self) {
        if self
            .tabs
            .get(self.active)
            .is_some_and(Tab::is_pristine_untitled)
        {
            self.tabs[self.active].focus_editor = true;
            return;
        }
        let id = self.alloc_tab_id();
        self.tabs.push(Tab::untitled(id));
        self.active = self.tabs.len() - 1;
    }

    /// Pide cerrar una pestaña: si tiene cambios sin guardar, pregunta antes.
    fn request_close_tab(&mut self, id: u64) {
        let Some(idx) = self.tab_index(id) else {
            return;
        };
        if self.tabs[idx].is_dirty() {
            self.dialog = Some(Dialog::Unsaved {
                tab: id,
                action: PendingAction::CloseTab(id),
            });
        } else {
            self.close_tab_now(id);
        }
    }

    /// Cierra la pestaña sin preguntar y elige la nueva pestaña activa.
    fn close_tab_now(&mut self, id: u64) {
        let Some(idx) = self.tab_index(id) else {
            return;
        };
        let len_before = self.tabs.len();
        self.tabs.remove(idx);
        self.active = active_after_close(self.active, idx, len_before);
        if let Some(tab) = self.tabs.get_mut(self.active)
            && tab.mode == ViewMode::Edit
        {
            tab.focus_editor = true;
        }
    }

    /// Primera pestaña con cambios sin guardar, ignorando las ya descartadas.
    fn any_dirty_tab(&self, discarded: &[u64]) -> Option<u64> {
        self.tabs
            .iter()
            .find(|t| t.is_dirty() && !discarded.contains(&t.id))
            .map(|t| t.id)
    }

    // -----------------------------------------------------------------------
    // Estado de la pestaña activa
    // -----------------------------------------------------------------------

    fn active_id(&self) -> Option<u64> {
        self.tabs.get(self.active).map(|t| t.id)
    }

    fn active_file_name(&self) -> String {
        self.tabs
            .get(self.active)
            .map(Tab::file_name)
            .unwrap_or_else(|| "Sin título".to_owned())
    }

    fn set_toast(&mut self, ctx: &egui::Context, msg: impl Into<String>) {
        self.toast_msg = Some(msg.into());
        self.toast_until = ctx.input(|i| i.time) + 2.6;
    }

    fn show_error(&mut self, title: impl Into<String>, message: impl Into<String>) {
        self.dialog = Some(Dialog::Error {
            title: title.into(),
            message: message.into(),
        });
    }

    // -----------------------------------------------------------------------
    // Abrir / guardar / nuevo
    // -----------------------------------------------------------------------

    /// Abre un archivo en su propia pestaña. Si ya estaba abierto, solo activa
    /// su pestaña; si la pestaña activa es una «Sin título» intacta, la reutiliza.
    fn open_path(&mut self, ctx: &egui::Context, path: &Path) {
        // Normalizar a ruta absoluta (sin el prefijo `\\?\` de `canonicalize`)
        // para que la barra de estado y los recientes sean estables.
        let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());

        if let Some(idx) = self.tab_index_by_path(&abs) {
            self.activate(idx);
            let msg = format!("Ya estaba abierto: {}", file_io::display_name(&abs));
            self.set_toast(ctx, msg);
            return;
        }

        match file_io::read_markdown(&abs) {
            Ok(loaded) => {
                let reuse = self
                    .tabs
                    .get(self.active)
                    .is_some_and(Tab::is_pristine_untitled);
                if reuse {
                    let tab = &mut self.tabs[self.active];
                    tab.text = loaded.text.clone();
                    tab.saved = loaded.text;
                    tab.crlf = loaded.crlf;
                    tab.path = Some(abs.clone());
                    tab.mode = ViewMode::Edit;
                    tab.highlighter.invalidate();
                    tab.scroll_to_top = true;
                    tab.focus_editor = true;
                } else {
                    let id = self.alloc_tab_id();
                    self.tabs.push(Tab::from_loaded(id, abs.clone(), loaded));
                    self.active = self.tabs.len() - 1;
                }
                self.settings.touch_recent(&abs);
                let msg = format!("Abierto: {}", file_io::display_name(&abs));
                self.set_toast(ctx, msg);
            }
            Err(err) => {
                self.settings.remove_recent(&abs);
                self.show_error("No se pudo abrir el archivo", err);
            }
        }
    }

    fn open_dialog(&mut self, ctx: &egui::Context) {
        let dir = self
            .tabs
            .get(self.active)
            .and_then(|t| t.path.as_deref())
            .and_then(|p| p.parent())
            .map(Path::to_path_buf);
        let mut dialog = rfd::FileDialog::new()
            .set_title("Abrir archivo Markdown")
            .add_filter("Markdown", &["md", "markdown", "mdown", "mkd"])
            .add_filter("Texto", &["txt"]);
        if let Some(dir) = dir {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            self.open_path(ctx, &path);
        }
    }

    /// Guarda la pestaña indicada en su ruta o, si es nueva, abre «Guardar como».
    /// Devuelve `true` si se escribió en disco.
    fn save(&mut self, ctx: &egui::Context, id: u64) -> bool {
        match self.tab_index(id).and_then(|i| self.tabs[i].path.clone()) {
            Some(path) => self.write_to(ctx, id, &path),
            None => self.save_as(ctx, id),
        }
    }

    fn save_as(&mut self, ctx: &egui::Context, id: u64) -> bool {
        let Some(idx) = self.tab_index(id) else {
            return false;
        };
        let tab = &self.tabs[idx];
        let suggested = tab
            .path
            .as_deref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "sin-titulo.md".to_owned());
        let dir = tab
            .path
            .as_deref()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf);

        let mut dialog = rfd::FileDialog::new()
            .set_title("Guardar como")
            .add_filter("Markdown", &["md", "markdown"])
            .add_filter("Texto", &["txt"])
            .set_file_name(&suggested);
        if let Some(dir) = dir {
            dialog = dialog.set_directory(dir);
        }

        match dialog.save_file() {
            Some(path) => {
                let path = file_io::ensure_markdown_extension(path);
                self.write_to(ctx, id, &path)
            }
            None => false,
        }
    }

    fn write_to(&mut self, ctx: &egui::Context, id: u64, path: &Path) -> bool {
        let Some(idx) = self.tab_index(id) else {
            return false;
        };
        let text = self.tabs[idx].text.clone();
        let crlf = self.tabs[idx].crlf;
        match file_io::write_markdown(path, &text, crlf) {
            Ok(()) => {
                let tab = &mut self.tabs[idx];
                tab.path = Some(path.to_path_buf());
                tab.saved = text;
                self.settings.touch_recent(path);
                self.set_toast(ctx, "Cambios guardados");
                true
            }
            Err(err) => {
                self.show_error("No se pudo guardar el archivo", err);
                false
            }
        }
    }

    /// Ejecuta una acción que estaba esperando la decisión sobre cambios sin guardar.
    fn perform(&mut self, ctx: &egui::Context, action: PendingAction) {
        match action {
            PendingAction::CloseTab(id) => self.close_tab_now(id),
            PendingAction::CloseWindow { discarded } => {
                if let Some(id) = self.any_dirty_tab(&discarded) {
                    // Otra pestaña con cambios pendientes: preguntar por ella.
                    self.dialog = Some(Dialog::Unsaved {
                        tab: id,
                        action: PendingAction::CloseWindow { discarded },
                    });
                } else {
                    self.allow_close = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Tema y modo
    // -----------------------------------------------------------------------

    fn toggle_theme(&mut self, ctx: &egui::Context) {
        self.theme = self.theme.toggled();
        ctx.set_theme(self.theme.to_egui());
        self.settings.set_theme(self.theme);
        for tab in &mut self.tabs {
            tab.highlighter.invalidate();
        }
    }

    /// Cambia el modo de la pestaña activa.
    fn set_mode(&mut self, mode: ViewMode) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.mode = mode;
        }
    }

    fn toggle_mode(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.mode = match tab.mode {
                ViewMode::Edit => ViewMode::Read,
                ViewMode::Read => ViewMode::Edit,
            };
        }
    }

    /// Muestra u oculta el esquema lateral y recuerda la preferencia.
    fn toggle_outline(&mut self) {
        self.outline_visible = !self.outline_visible;
        self.settings.set_outline(self.outline_visible);
    }

    // -----------------------------------------------------------------------
    // Atajos de teclado
    // -----------------------------------------------------------------------

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let ctrl = Modifiers::COMMAND;
        let ctrl_shift = Modifiers {
            shift: true,
            ..Modifiers::COMMAND
        };

        let keys = ctx.input_mut(|i| {
            // Los atajos más específicos (con Shift) van primero: egui ignora
            // el Shift sobrante al comparar, así que Ctrl+Shift+S debe
            // consumirse antes que Ctrl+S (y Ctrl+Shift+E / Ctrl+Shift+O antes
            // que Ctrl+E / Ctrl+O).
            let save_as = i.consume_shortcut(&KeyboardShortcut::new(ctrl_shift, Key::S));
            let save = i.consume_shortcut(&KeyboardShortcut::new(ctrl, Key::S));
            let export_html = i.consume_shortcut(&KeyboardShortcut::new(ctrl_shift, Key::E));
            let toggle_mode = i.consume_shortcut(&KeyboardShortcut::new(ctrl, Key::E));
            let toggle_outline = i.consume_shortcut(&KeyboardShortcut::new(ctrl_shift, Key::O));
            let open = i.consume_shortcut(&KeyboardShortcut::new(ctrl, Key::O));
            let new = i.consume_shortcut(&KeyboardShortcut::new(ctrl, Key::N));
            let close_tab = i.consume_shortcut(&KeyboardShortcut::new(ctrl, Key::W));
            let prev_tab = i.consume_shortcut(&KeyboardShortcut::new(ctrl_shift, Key::Tab));
            let next_tab = i.consume_shortcut(&KeyboardShortcut::new(ctrl, Key::Tab));
            let find = i.consume_shortcut(&KeyboardShortcut::new(ctrl, Key::F));
            let replace = i.consume_shortcut(&KeyboardShortcut::new(ctrl, Key::H));
            let escape = i.consume_key(Modifiers::NONE, Key::Escape);
            Shortcuts {
                save_as,
                save,
                export_html,
                open,
                new,
                toggle_mode,
                close_tab,
                next_tab,
                prev_tab,
                toggle_outline,
                find,
                replace,
                escape,
            }
        });

        let active_id = self.active_id();
        if keys.save_as {
            if let Some(id) = active_id {
                self.save_as(ctx, id);
            }
        } else if keys.save
            && let Some(id) = active_id
        {
            self.save(ctx, id);
        }
        if keys.export_html && active_id.is_some() {
            self.export_html_dialog(ctx);
        }
        if keys.open {
            self.open_dialog(ctx);
        }
        if keys.new {
            self.new_tab();
        }
        if keys.toggle_mode {
            self.toggle_mode();
        }
        if keys.close_tab
            && let Some(id) = active_id
        {
            self.request_close_tab(id);
        }
        if keys.next_tab {
            self.cycle_tab(1);
        }
        if keys.prev_tab {
            self.cycle_tab(-1);
        }
        if keys.toggle_outline {
            self.toggle_outline();
        }
        if keys.find && active_id.is_some() {
            self.open_search(false);
        }
        if keys.replace && active_id.is_some() {
            self.open_search(true);
        }
        if keys.escape {
            self.close_search();
        }
    }

    /// Abre la barra de búsqueda de la pestaña activa (con o sin fila de reemplazo).
    fn open_search(&mut self, replace: bool) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.search.open = true;
            if replace {
                tab.search.replace = true;
                tab.search.focus_query = false;
                tab.search.focus_replace = true;
            } else {
                tab.search.focus_query = true;
                tab.search.focus_replace = false;
            }
        }
    }

    /// Cierra la barra de búsqueda y devuelve el foco al editor (si corresponde).
    fn close_search(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            if !tab.search.open {
                return;
            }
            let was_editing = tab.mode == ViewMode::Edit;
            tab.search.open = false;
            tab.search.replace = false;
            tab.search.focus_query = false;
            tab.search.focus_replace = false;
            tab.search.editor_jump = None;
            if was_editing {
                tab.focus_editor = true;
            }
        }
    }

    /// Avanza (`+1`) o retrocede (`-1`) a la siguiente coincidencia.
    fn search_step(&mut self, ctx: &egui::Context, delta: isize) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        tab.search.focus_query = true;
        match tab.mode {
            ViewMode::Edit => {
                tab.search.sync_matches(&tab.text);
                let n = tab.search.matches.len();
                if n == 0 {
                    return;
                }
                let cur = tab.search.active as isize;
                tab.search.active =
                    (((cur + delta) % n as isize + n as isize) % n as isize) as usize;
                tab.search.editor_jump = tab.search.active_range();
            }
            ViewMode::Read => {
                let viewer_id = egui::Id::unique("pg_friendly").with(tab.id);
                tab.cache.go_to_match(&viewer_id, delta);
                tab.search.read_total = tab.cache.search_ranges(&viewer_id).len();
                tab.search.read_active = tab.cache.active_match(&viewer_id);
                ctx.request_repaint();
            }
        }
    }

    /// Reemplaza la coincidencia activa por el texto de reemplazo.
    fn search_replace_current(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let replacement = tab.search.replacement.clone();
        let range = match tab.mode {
            ViewMode::Edit => {
                tab.search.sync_matches(&tab.text);
                tab.search.active_range()
            }
            ViewMode::Read => {
                // En la Vista Amigable la coincidencia activa está en el texto
                // renderizado: se traduce al texto original para reemplazarla.
                tab.search.sync_matches(&tab.text);
                let viewer_id = egui::Id::unique("pg_friendly").with(tab.id);
                let active = tab.cache.active_match(&viewer_id);
                let body = friendly::strip_frontmatter(&tab.render_text);
                active
                    .and_then(|i| tab.cache.search_ranges(&viewer_id).get(i).cloned())
                    .and_then(|r| {
                        let mapped =
                            outline::body_range_to_source(&tab.text, &tab.outline, body, r)?;
                        Some(snap_to_raw_match(mapped, &tab.search.matches))
                    })
            }
        };
        let Some(range) = range else {
            return;
        };
        if range.end > tab.text.len()
            || !tab.text.is_char_boundary(range.start)
            || !tab.text.is_char_boundary(range.end)
        {
            return;
        }
        tab.text.replace_range(range, &replacement);
        tab.search.matches_key = 0;
        tab.search.read_sync = None;
        if tab.mode == ViewMode::Edit {
            tab.search.sync_matches(&tab.text);
            tab.search.editor_jump = tab.search.active_range();
        }
        ctx.request_repaint();
    }

    /// Reemplaza todas las coincidencias de la búsqueda abierta.
    fn search_replace_all(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let replacement = tab.search.replacement.clone();
        let count = match tab.mode {
            ViewMode::Edit => {
                tab.search.sync_matches(&tab.text);
                let ranges = tab.search.matches.clone();
                if ranges.is_empty() {
                    return;
                }
                tab.text = search::replace_all(&tab.text, &ranges, &replacement);
                ranges.len()
            }
            ViewMode::Read => {
                // «Todos» reemplaza todas las apariciones literales en el texto
                // original (el mismo motor que el modo Editar).
                tab.search.sync_matches(&tab.text);
                let ranges = tab.search.matches.clone();
                if ranges.is_empty() {
                    return;
                }
                tab.text = search::replace_all(&tab.text, &ranges, &replacement);
                ranges.len()
            }
        };
        tab.search.matches_key = 0;
        tab.search.read_sync = None;
        if tab.mode == ViewMode::Edit {
            tab.search.sync_matches(&tab.text);
            tab.search.active = 0;
            tab.search.editor_jump = tab.search.active_range();
        }
        let msg = if count == 1 {
            "1 reemplazo".to_owned()
        } else {
            format!("{count} reemplazos")
        };
        self.set_toast(ctx, msg);
        ctx.request_repaint();
    }

    /// Exporta la pestaña activa a un HTML autocontenido (diálogo nativo).
    fn export_html_dialog(&mut self, ctx: &egui::Context) {
        if self.tabs.get(self.active).is_none() {
            return;
        }
        let idx = self.active;
        let tab = &self.tabs[idx];
        let suggested = tab
            .path
            .as_deref()
            .and_then(|p| p.file_stem())
            .map(|s| format!("{}.html", s.to_string_lossy()))
            .unwrap_or_else(|| "sin-titulo.html".to_owned());
        let source_dir = tab
            .path
            .as_deref()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf);

        let mut dialog = rfd::FileDialog::new()
            .set_title("Exportar a HTML")
            .add_filter("Página HTML", &["html", "htm"])
            .set_file_name(&suggested);
        if let Some(dir) = source_dir.clone() {
            dialog = dialog.set_directory(dir);
        }
        let Some(path) = dialog.save_file() else {
            return;
        };
        let path = export::ensure_html_extension(path);

        // Las imágenes relativas se resuelven desde la carpeta del documento;
        // si es un documento nuevo sin ruta, desde la carpeta de destino.
        let base_dir = source_dir
            .or_else(|| path.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        let title = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Documento".to_owned());

        let html =
            export::export_document(&self.tabs[idx].text, &title, Some(&base_dir), self.theme);
        match std::fs::write(&path, html) {
            Ok(()) => {
                let msg = format!("Exportado: {}", file_io::display_name(&path));
                self.set_toast(ctx, msg);
            }
            Err(err) => self.show_error(
                "No se pudo exportar a HTML",
                format!("No se pudo escribir el archivo.\n\n{err}"),
            ),
        }
    }

    // -----------------------------------------------------------------------
    // Interfaz
    // -----------------------------------------------------------------------

    fn toolbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        let active_id = self.active_id();
        let active_mode = self.tabs.get(self.active).map(|t| t.mode);
        let can_save = self.tabs.get(self.active).is_some_and(Tab::is_dirty);

        egui::Panel::top("pg_toolbar")
            .exact_size(48.0)
            .frame(
                egui::Frame::NONE
                    .fill(p.bg_panel)
                    .inner_margin(Margin::symmetric(14, 0)),
            )
            .show_separator_line(true)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    // Marca
                    let (logo_rect, _) =
                        ui.allocate_exact_size(egui::vec2(22.0, 22.0), Sense::hover());
                    widgets::paint_logo(ui.painter(), logo_rect, p.accent_strong, p.accent_text);
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("Pergamino")
                            .size(14.5)
                            .family(FontFamily::Name(fonts::FAM_BOLD.into()))
                            .color(p.text_strong),
                    );
                    ui.add_space(2.0);
                    widgets::vseparator(ui, p);

                    // Acciones de archivo
                    if widgets::button(ui, p, "Abrir", true, ButtonKind::Ghost)
                        .on_hover_text("Abrir un archivo Markdown en una pestaña nueva  ·  Ctrl+O")
                        .clicked()
                    {
                        self.open_dialog(ctx);
                    }

                    if widgets::button(ui, p, "Guardar", can_save, ButtonKind::Ghost)
                        .on_hover_text("Guardar los cambios  ·  Ctrl+S")
                        .clicked()
                        && let Some(id) = active_id
                    {
                        self.save(ctx, id);
                    }

                    if widgets::button(
                        ui,
                        p,
                        "Guardar como",
                        active_id.is_some(),
                        ButtonKind::Ghost,
                    )
                    .on_hover_text("Guardar en otro archivo  ·  Ctrl+Shift+S")
                    .clicked()
                        && let Some(id) = active_id
                    {
                        self.save_as(ctx, id);
                    }

                    if widgets::button(
                        ui,
                        p,
                        "Exportar HTML",
                        active_id.is_some(),
                        ButtonKind::Ghost,
                    )
                    .on_hover_text("Exportar el documento a HTML autocontenido  ·  Ctrl+Shift+E")
                    .clicked()
                    {
                        self.export_html_dialog(ctx);
                    }

                    // Zona derecha: tema y selector de modo
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(
                            ui,
                            p,
                            self.theme.switch_label(),
                            true,
                            ButtonKind::Ghost,
                        )
                        .on_hover_text("Cambiar entre tema oscuro y claro")
                        .clicked()
                        {
                            self.toggle_theme(ctx);
                        }

                        if active_id.is_some() {
                            ui.add_space(8.0);
                            let kind = if self.outline_visible {
                                ButtonKind::GhostActive
                            } else {
                                ButtonKind::Ghost
                            };
                            let tip = if self.outline_visible {
                                "Ocultar el esquema de títulos  ·  Ctrl+Mayús+O"
                            } else {
                                "Mostrar el esquema de títulos  ·  Ctrl+Mayús+O"
                            };
                            if widgets::button(ui, p, "Esquema", true, kind)
                                .on_hover_text(tip)
                                .clicked()
                            {
                                self.toggle_outline();
                            }
                        }

                        if let Some(mode) = active_mode {
                            ui.add_space(8.0);
                            let items = [
                                ("Editar", "Modo nativo: los marks a la vista  ·  Ctrl+E"),
                                (
                                    "Vista Amigable",
                                    "El documento renderizado, listo para leer  ·  Ctrl+E",
                                ),
                            ];
                            let selected = match mode {
                                ViewMode::Edit => 0,
                                ViewMode::Read => 1,
                            };
                            if let Some(i) = widgets::segmented(ui, p, &items, selected) {
                                let wanted = if i == 0 {
                                    ViewMode::Edit
                                } else {
                                    ViewMode::Read
                                };
                                if wanted != mode {
                                    self.set_mode(wanted);
                                }
                            }
                        }
                    });
                });
            });
    }

    fn tab_bar(&mut self, ui: &mut egui::Ui, p: &Palette) {
        if self.tabs.is_empty() {
            return;
        }

        let tabs: Vec<(u64, String, bool)> = self
            .tabs
            .iter()
            .map(|t| (t.id, t.file_name(), t.is_dirty()))
            .collect();
        let active = self.active;
        let mut action = TabBarAction::None;

        egui::Panel::top("pg_tabbar")
            .exact_size(36.0)
            .frame(egui::Frame::NONE.fill(p.bg_panel).inner_margin(Margin {
                left: 10,
                right: 10,
                top: 0,
                bottom: 0,
            }))
            .show_separator_line(false)
            .show(ui, |ui| {
                // Línea divisoria de la barra (las pestañas activas la tapan).
                let bar = ui.max_rect();
                ui.painter().hline(
                    bar.x_range(),
                    bar.bottom() - 0.5,
                    Stroke::new(1.0, p.border),
                );

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let plus_w = 44.0;
                    let tabs_w = (ui.available_width() - plus_w - 6.0).max(60.0);
                    egui::ScrollArea::horizontal()
                        .id_salt("pg_tabs_scroll")
                        .max_width(tabs_w)
                        .auto_shrink([false, true])
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                for (i, (id, label, dirty)) in tabs.iter().enumerate() {
                                    let (resp, close) =
                                        widgets::tab(ui, p, *id, label, *dirty, i == active);
                                    if close || resp.middle_clicked() {
                                        action = TabBarAction::Close(*id);
                                    } else if resp.clicked() && i != active {
                                        action = TabBarAction::Select(i);
                                    }
                                }
                            });
                        });

                    if widgets::button(ui, p, "+", true, ButtonKind::Ghost)
                        .on_hover_text("Nuevo documento  ·  Ctrl+N")
                        .clicked()
                    {
                        action = TabBarAction::New;
                    }
                });
            });

        match action {
            TabBarAction::None => {}
            TabBarAction::Select(i) => self.activate(i),
            TabBarAction::Close(id) => self.request_close_tab(id),
            TabBarAction::New => self.new_tab(),
        }
    }

    /// Barra de buscar / reemplazar de la pestaña activa (debajo de las pestañas).
    fn search_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if !tab.search.open {
            return;
        }
        tab.search.sync_matches(&tab.text);

        // Contador y coincidencia activa: en Editar salen de nuestro motor sobre
        // el texto original; en Vista Amigable, del motor de egui_commonmark.
        let (total, active_idx) = match tab.mode {
            ViewMode::Edit => {
                let total = tab.search.matches.len();
                (
                    total,
                    if total == 0 {
                        None
                    } else {
                        Some(tab.search.active.min(total - 1))
                    },
                )
            }
            ViewMode::Read => (tab.search.read_total, tab.search.read_active),
        };
        let query_empty = tab.search.query.is_empty();
        let has_matches = !query_empty && total > 0;
        let replace = tab.search.replace;
        let mut action = SearchAction::None;

        egui::Panel::top("pg_searchbar")
            .exact_size(if replace { 78.0 } else { 44.0 })
            .frame(egui::Frame::NONE.fill(p.bg_panel).inner_margin(Margin {
                left: 14,
                right: 14,
                top: 6,
                bottom: 6,
            }))
            .show_separator_line(true)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let field_font = FontId::new(13.0, FontFamily::Proportional);

                // --- Fila 1: buscar ---
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [66.0, 20.0],
                        egui::Label::new(RichText::new("Buscar").size(12.0).color(p.text_muted)),
                    );
                    let qid = egui::Id::unique("pg_search_query");
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut tab.search.query)
                            .id(qid)
                            .hint_text("Texto a buscar…")
                            .desired_width(230.0)
                            .font(field_font.clone())
                            .margin(Margin::symmetric(8, 4)),
                    );
                    if std::mem::take(&mut tab.search.focus_query) {
                        resp.request_focus();
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        let shift = ui.input(|i| i.modifiers.shift);
                        action = if shift {
                            SearchAction::Prev
                        } else {
                            SearchAction::Next
                        };
                    }

                    // Opciones: mayúsculas/minúsculas y palabras completas.
                    let aa_kind = if tab.search.case_sensitive {
                        ButtonKind::GhostActive
                    } else {
                        ButtonKind::Ghost
                    };
                    if widgets::button(ui, p, "Aa", true, aa_kind)
                        .on_hover_text("Distinguir mayúsculas y minúsculas")
                        .clicked()
                    {
                        action = SearchAction::ToggleCase;
                    }
                    let ww_kind = if tab.search.whole_word {
                        ButtonKind::GhostActive
                    } else {
                        ButtonKind::Ghost
                    };
                    if widgets::button(ui, p, "Palabra", true, ww_kind)
                        .on_hover_text("Solo palabras completas")
                        .clicked()
                    {
                        action = SearchAction::ToggleWord;
                    }

                    // Contador de coincidencias.
                    let (counter, color) = if query_empty {
                        (String::new(), p.text_faint)
                    } else if total == 0 {
                        ("Sin coincidencias".to_owned(), p.error)
                    } else {
                        (
                            format!("{} de {}", active_idx.unwrap_or(0) + 1, total),
                            p.text_muted,
                        )
                    };
                    if !counter.is_empty() {
                        ui.add_sized(
                            [132.0, 20.0],
                            egui::Label::new(RichText::new(counter).size(12.0).color(color))
                                .truncate(),
                        );
                    }

                    if widgets::button(ui, p, "↑", has_matches, ButtonKind::Ghost)
                        .on_hover_text("Coincidencia anterior  ·  Shift+Enter")
                        .clicked()
                    {
                        action = SearchAction::Prev;
                    }
                    if widgets::button(ui, p, "↓", has_matches, ButtonKind::Ghost)
                        .on_hover_text("Coincidencia siguiente  ·  Enter")
                        .clicked()
                    {
                        action = SearchAction::Next;
                    }

                    // A la derecha: mostrar reemplazo y cerrar.
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(ui, p, "×", true, ButtonKind::Ghost)
                            .on_hover_text("Cerrar la búsqueda  ·  Esc")
                            .clicked()
                        {
                            action = SearchAction::Close;
                        }
                        let rep_kind = if tab.search.replace {
                            ButtonKind::GhostActive
                        } else {
                            ButtonKind::Ghost
                        };
                        if widgets::button(ui, p, "Reemplazar", true, rep_kind)
                            .on_hover_text("Mostrar u ocultar el reemplazo  ·  Ctrl+H")
                            .clicked()
                        {
                            action = SearchAction::ToggleReplaceRow;
                        }
                    });
                });

                // --- Fila 2: reemplazar ---
                if replace {
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [66.0, 20.0],
                            egui::Label::new(
                                RichText::new("Reemplazar").size(12.0).color(p.text_muted),
                            ),
                        );
                        let rid = egui::Id::unique("pg_search_replace");
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut tab.search.replacement)
                                .id(rid)
                                .hint_text("Reemplazar con…")
                                .desired_width(230.0)
                                .font(field_font.clone())
                                .margin(Margin::symmetric(8, 4)),
                        );
                        if std::mem::take(&mut tab.search.focus_replace) {
                            resp.request_focus();
                        }
                        if resp.lost_focus()
                            && ui.input(|i| i.key_pressed(Key::Enter))
                            && has_matches
                        {
                            // Mantener el foco en el campo para seguir con Enter.
                            tab.search.focus_replace = true;
                            action = SearchAction::ReplaceCurrent;
                        }
                        if widgets::button(ui, p, "Reemplazar", has_matches, ButtonKind::Secondary)
                            .clicked()
                        {
                            tab.search.focus_replace = true;
                            action = SearchAction::ReplaceCurrent;
                        }
                        if widgets::button(ui, p, "Todos", has_matches, ButtonKind::Secondary)
                            .on_hover_text("Reemplazar todas las coincidencias")
                            .clicked()
                        {
                            action = SearchAction::ReplaceAll;
                        }
                    });
                }
            });

        match action {
            SearchAction::None => {}
            SearchAction::Next => self.search_step(ctx, 1),
            SearchAction::Prev => self.search_step(ctx, -1),
            SearchAction::ToggleCase => {
                if let Some(t) = self.tabs.get_mut(self.active) {
                    t.search.case_sensitive = !t.search.case_sensitive;
                    t.search.focus_query = true;
                }
            }
            SearchAction::ToggleWord => {
                if let Some(t) = self.tabs.get_mut(self.active) {
                    t.search.whole_word = !t.search.whole_word;
                    t.search.focus_query = true;
                }
            }
            SearchAction::ToggleReplaceRow => {
                if let Some(t) = self.tabs.get_mut(self.active) {
                    t.search.replace = !t.search.replace;
                    if t.search.replace {
                        t.search.focus_replace = true;
                    } else {
                        t.search.focus_query = true;
                    }
                }
            }
            SearchAction::ReplaceCurrent => self.search_replace_current(ctx),
            SearchAction::ReplaceAll => self.search_replace_all(ctx),
            SearchAction::Close => self.close_search(),
        }
    }

    /// Panel lateral con el esquema de títulos de la pestaña activa.
    fn outline_panel(&mut self, ui: &mut egui::Ui, p: &Palette) {
        if !self.outline_visible || self.tabs.is_empty() {
            return;
        }
        let active = self.active;
        let Some(tab) = self.tabs.get_mut(active) else {
            return;
        };
        tab.ensure_outline();
        let scroll_id = ("pg_outline_scroll", tab.id);
        let entries: Vec<(u8, String)> = tab
            .outline
            .iter()
            .map(|h| (h.level, h.display_text().to_owned()))
            .collect();
        let mut clicked: Option<usize> = None;

        egui::Panel::left("pg_outline")
            .resizable(true)
            .default_size(240.0)
            .size_range(170.0..=400.0)
            .frame(egui::Frame::NONE.fill(p.bg_panel).inner_margin(Margin {
                left: 6,
                right: 6,
                top: 10,
                bottom: 8,
            }))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("ESQUEMA")
                            .size(11.0)
                            .family(FontFamily::Name(fonts::FAM_BOLD.into()))
                            .color(p.text_faint),
                    );
                });
                ui.add_space(6.0);

                if entries.is_empty() {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new("Este documento no tiene títulos.")
                                .size(12.5)
                                .color(p.text_muted),
                        );
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(
                                "Los títulos se escriben con # en Markdown (por ejemplo: # Título).",
                            )
                            .size(11.5)
                            .color(p.text_faint),
                        );
                    });
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt(scroll_id)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let width = ui.available_width();
                            for (i, (level, text)) in entries.iter().enumerate() {
                                if widgets::outline_row(ui, p, *level, text, width).clicked() {
                                    clicked = Some(i);
                                }
                            }
                        });
                }
            });

        if let Some(i) = clicked
            && let Some(tab) = self.tabs.get_mut(active)
        {
            tab.pending_heading = Some(i);
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui, p: &Palette) {
        let tab_info = self.tabs.get(self.active).map(|t| {
            (
                t.is_dirty(),
                t.text.split_whitespace().count(),
                t.text.chars().count(),
                t.path.clone(),
            )
        });

        egui::Panel::bottom("pg_status")
            .exact_size(28.0)
            .frame(
                egui::Frame::NONE
                    .fill(p.bg_panel)
                    .inner_margin(Margin::symmetric(14, 0)),
            )
            .show_separator_line(true)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    // Derecha: indicador de cambios y conteos
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some((dirty, words, chars, _)) = &tab_info {
                            if *dirty {
                                widgets::dot_label(ui, p.warn, "Sin guardar", 11.5);
                                ui.add_space(10.0);
                            }
                            ui.label(
                                RichText::new(format!("{words} palabras · {chars} caracteres"))
                                    .size(11.5)
                                    .color(p.text_muted),
                            );
                            ui.add_space(8.0);
                        }

                        // Izquierda: mensaje temporal o ruta del archivo activo
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            if let Some(msg) = &self.toast_msg {
                                ui.label(
                                    RichText::new(msg)
                                        .size(11.5)
                                        .family(FontFamily::Name(fonts::FAM_BOLD.into()))
                                        .color(p.accent),
                                );
                            } else if let Some((_, _, _, path)) = &tab_info {
                                if let Some(path) = path {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(path.display().to_string())
                                                .size(11.5)
                                                .color(p.text_muted),
                                        )
                                        .truncate(),
                                    );
                                } else {
                                    ui.label(
                                        RichText::new("Sin título — todavía no se guardó en disco")
                                            .size(11.5)
                                            .color(p.text_muted),
                                    );
                                }
                            }
                        });
                    });
                });
            });
    }

    fn central(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        let theme_tag = self.theme.tag();
        let active = self.active;

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(p.bg))
            .show(ui, |ui| {
                if self.tabs.is_empty() {
                    self.welcome(ui, ctx, p);
                    return;
                }
                let Some(tab) = self.tabs.get_mut(active) else {
                    return;
                };
                tab.ensure_outline();
                let to_top = std::mem::take(&mut tab.scroll_to_top);
                match tab.mode {
                    ViewMode::Edit => Self::editor_view(ui, tab, p, theme_tag, to_top),
                    ViewMode::Read => Self::read_view(ui, tab, p, to_top),
                }
            });
    }

    fn editor_view(ui: &mut egui::Ui, tab: &mut Tab, p: &Palette, theme_tag: u8, to_top: bool) {
        let avail_h = ui.available_height();

        // Salto pedido desde el esquema: mover el cursor al título y, más abajo,
        // desplazar el editor hasta esa posición.
        let jump_char = tab
            .pending_heading
            .take()
            .and_then(|i| tab.outline.get(i))
            .map(|h| byte_to_char_index(&tab.text, h.start));
        let editor_id = egui::Id::unique("pergamino_editor").with(tab.id);
        if let Some(chars) = jump_char {
            let mut state =
                egui::text_edit::TextEditState::load(ui.ctx(), editor_id).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(
                    egui::text::CCursor::new(chars),
                )));
            state.store(ui.ctx(), editor_id);
        }

        // Resaltado de coincidencias de búsqueda y desplazamiento a la activa.
        tab.search.sync_matches(&tab.text);
        let (search_matches, search_active) = if tab.search.is_active() {
            let active = if tab.search.matches.is_empty() {
                None
            } else {
                Some(tab.search.active.min(tab.search.matches.len() - 1))
            };
            (tab.search.matches.as_slice(), active)
        } else {
            (&[][..], None)
        };
        let search_tag = if search_matches.is_empty() {
            0
        } else {
            search::paint_tag(search_matches, search_active)
        };
        let search_paint = SearchPaint {
            matches: search_matches,
            active: search_active,
            tag: search_tag,
        };
        let search_jump_char = tab
            .search
            .editor_jump
            .take()
            .map(|r| byte_to_char_index(&tab.text, r.start));

        let mut area = egui::ScrollArea::vertical()
            .id_salt(("pg_editor_scroll", tab.id))
            .auto_shrink([false, false]);
        if to_top {
            area = area.vertical_scroll_offset(0.0);
        }

        area.show(ui, |ui| {
            let full_w = ui.available_width();
            let col_w = friendly::content_width(full_w);
            let pad = ((full_w - col_w) / 2.0).max(24.0);

            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                ui.vertical(|ui| {
                    ui.set_width(col_w);
                    let out = editor::show(
                        ui,
                        &mut tab.text,
                        &mut tab.highlighter,
                        p,
                        editor::EditorOpts {
                            theme_tag,
                            tab_id: tab.id,
                            min_height: avail_h - 80.0,
                        },
                        search_paint,
                    );
                    if std::mem::take(&mut tab.focus_editor) || jump_char.is_some() {
                        out.response.request_focus();
                    }
                    if let Some(chars) = jump_char {
                        // Rectángulo del cursor en pantalla, con un margen
                        // arriba para que el título no quede pegado al borde.
                        let local = out.galley.pos_from_cursor(egui::text::CCursor::new(chars));
                        let rect = local.translate(
                            out.galley_pos.to_vec2() - egui::vec2(out.galley.rect.left(), 0.0),
                        );
                        ui.scroll_to_rect(rect.translate(egui::vec2(0.0, -18.0)), Some(Align::TOP));
                    }
                    if let Some(chars) = search_jump_char {
                        // Llevar la coincidencia activa al centro sin robar el
                        // foco (el foco se queda en la barra de búsqueda).
                        let local = out.galley.pos_from_cursor(egui::text::CCursor::new(chars));
                        let rect = local.translate(
                            out.galley_pos.to_vec2() - egui::vec2(out.galley.rect.left(), 0.0),
                        );
                        ui.scroll_to_rect(rect, Some(Align::Center));
                    }
                });
            });
            ui.add_space(140.0);
        });
    }

    fn read_view(ui: &mut egui::Ui, tab: &mut Tab, p: &Palette, to_top: bool) {
        if tab.render_dirty {
            tab.render_text = outline::render_text(&tab.text, &tab.outline);
            tab.render_dirty = false;
        }
        let anchor = tab
            .pending_heading
            .take()
            .and_then(|i| tab.outline.get(i))
            .map(|h| h.anchor.clone());
        let viewer_id = egui::Id::unique("pg_friendly").with(tab.id);

        // Sincronizar la búsqueda abierta con el motor de la Vista Amigable
        // (resalta las coincidencias en el texto renderizado y sabe saltar a ellas).
        let query = if tab.search.open {
            tab.search.query.clone()
        } else {
            String::new()
        };
        let sync_key = (
            query.clone(),
            tab.search.case_sensitive,
            tab.search.whole_word,
            fnv1a(tab.text.as_bytes()),
        );
        if tab.search.read_sync.as_ref() != Some(&sync_key) {
            *tab.cache.search_query_mut(&viewer_id) = query.clone();
            let mut opts = egui_commonmark::SearchOptions::empty();
            if tab.search.case_sensitive {
                opts |= egui_commonmark::SearchOptions::CASE_SENSITIVE;
            }
            if tab.search.whole_word {
                opts |= egui_commonmark::SearchOptions::WHOLE_WORD;
            }
            *tab.cache.search_options_mut(&viewer_id) = opts;
            if query.is_empty() {
                let sc = tab.cache.search_cache_mut(&viewer_id);
                sc.search_ranges.clear();
                sc.active_match = None;
                sc.active_search_range = None;
            } else {
                let body = friendly::strip_frontmatter(&tab.render_text);
                tab.cache.update_search_matches(&viewer_id, body);
            }
            tab.search.read_sync = Some(sync_key);
        }

        let mut area = egui::ScrollArea::vertical()
            .id_salt(("pg_read_scroll", tab.id))
            .auto_shrink([false, false]);
        if to_top {
            area = area.vertical_scroll_offset(0.0);
        }

        area.show(ui, |ui| {
            friendly::show(
                ui,
                &tab.render_text,
                anchor.as_deref(),
                viewer_id,
                &mut tab.cache,
                p,
            );
            ui.add_space(110.0);
        });

        // Mantener sincronizada la coincidencia activa con el desplazamiento.
        let user_scrolled = ui.input(|i| i.smooth_scroll_delta.y != 0.0);
        tab.cache.sync_active_match(&viewer_id, user_scrolled);
        tab.search.read_total = if query.is_empty() {
            0
        } else {
            tab.cache.search_ranges(&viewer_id).len()
        };
        tab.search.read_active = tab.cache.active_match(&viewer_id);
    }

    fn welcome(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        let avail_h = ui.available_height();
        let recent: Vec<PathBuf> = self.settings.recent.clone();
        let mut action: Option<WelcomeAction> = None;

        egui::ScrollArea::vertical()
            .id_salt("pg_welcome_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space((avail_h * 0.12).clamp(20.0, 120.0));
                ui.vertical_centered(|ui| {
                    let (logo_rect, _) =
                        ui.allocate_exact_size(egui::vec2(76.0, 76.0), Sense::hover());
                    widgets::paint_logo(ui.painter(), logo_rect, p.accent_strong, p.accent_text);
                    ui.add_space(16.0);
                    ui.label(
                        RichText::new("Pergamino")
                            .size(31.0)
                            .family(FontFamily::Name(fonts::FAM_BOLD.into()))
                            .color(p.text_strong),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("Lector y editor de Markdown, nativo y en Rust puro.")
                            .size(14.5)
                            .color(p.text_muted),
                    );
                    ui.add_space(28.0);

                    // Acciones principales apiladas y centradas: dentro de
                    // `vertical_centered` un `ui.horizontal` se pegaría al
                    // borde izquierdo en lugar de quedar centrado.
                    let btn_w = 300.0f32.min((ui.available_width() - 48.0).max(160.0));
                    if widgets::action_button(
                        ui,
                        p,
                        "Abrir archivo…",
                        true,
                        ButtonKind::Primary,
                        btn_w,
                    )
                    .on_hover_text("Elegir un archivo .md  ·  Ctrl+O")
                    .clicked()
                    {
                        action = Some(WelcomeAction::OpenDialog);
                    }
                    ui.add_space(10.0);
                    if widgets::action_button(
                        ui,
                        p,
                        "Nuevo documento",
                        true,
                        ButtonKind::Secondary,
                        btn_w,
                    )
                    .on_hover_text("Empezar un Markdown desde cero  ·  Ctrl+N")
                    .clicked()
                    {
                        action = Some(WelcomeAction::New);
                    }

                    ui.add_space(16.0);
                    ui.label(
                        RichText::new("También podés arrastrar un archivo .md hasta esta ventana")
                            .size(12.0)
                            .color(p.text_faint),
                    );

                    if !recent.is_empty() {
                        ui.add_space(30.0);
                        let list_w = 470.0f32.min((ui.available_width() - 48.0).max(120.0));
                        ui.allocate_ui_with_layout(
                            egui::vec2(list_w, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(list_w);
                                ui.label(
                                    RichText::new("RECIENTES")
                                        .size(11.0)
                                        .family(FontFamily::Name(fonts::FAM_BOLD.into()))
                                        .color(p.text_faint),
                                );
                                ui.add_space(4.0);
                                for path in &recent {
                                    let name = file_io::display_name(path);
                                    let dir = path
                                        .parent()
                                        .map(|d| d.to_string_lossy().into_owned())
                                        .unwrap_or_default();
                                    if widgets::file_row(ui, p, &name, &dir, list_w).clicked() {
                                        action = Some(WelcomeAction::OpenPath(path.clone()));
                                    }
                                }
                            },
                        );
                    }
                });
                ui.add_space(48.0);
            });

        if let Some(action) = action {
            match action {
                WelcomeAction::OpenDialog => self.open_dialog(ctx),
                WelcomeAction::New => self.new_tab(),
                WelcomeAction::OpenPath(path) => self.open_path(ctx, &path),
            }
        }
    }

    fn paint_drop_overlay(&self, ctx: &egui::Context, p: &Palette) {
        let screen = ctx.content_rect();
        let layer_id = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("pg_drop"));
        let painter = ctx.layer_painter(layer_id);

        let tint = Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 30);
        painter.rect_filled(screen, CornerRadius::ZERO, tint);
        painter.rect_stroke(
            screen.shrink(10.0),
            CornerRadius::same(16),
            Stroke::new(2.0, p.accent),
            StrokeKind::Inside,
        );
        painter.text(
            screen.center(),
            Align2::CENTER_CENTER,
            "Soltá el archivo para abrirlo",
            FontId::new(22.0, FontFamily::Name(fonts::FAM_BOLD.into())),
            p.text_strong,
        );
        ctx.request_repaint();
    }

    fn show_dialog(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };

        match dialog {
            Dialog::Unsaved { tab, action } => {
                let mut decision: Option<Decision> = None;
                let name = self
                    .tabs
                    .iter()
                    .find(|t| t.id == tab)
                    .map(Tab::file_name)
                    .unwrap_or_else(|| "Sin título".to_owned());
                let modal = egui::Modal::new(egui::Id::unique("pg_unsaved")).show(ctx, |ui| {
                    ui.set_width(440.0);
                    ui.label(
                        RichText::new("Cambios sin guardar")
                            .size(19.0)
                            .family(FontFamily::Name(fonts::FAM_BOLD.into()))
                            .color(p.text_strong),
                    );
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!(
                            "«{name}» tiene cambios que todavía no se guardaron en disco."
                        ))
                        .size(13.5)
                        .color(p.text_muted),
                    );
                    ui.add_space(20.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(ui, p, "Descartar cambios", true, ButtonKind::Danger)
                            .clicked()
                        {
                            decision = Some(Decision::Discard);
                        }
                        ui.add_space(4.0);
                        if widgets::button(ui, p, "Guardar", true, ButtonKind::Primary).clicked() {
                            decision = Some(Decision::Save);
                        }
                        ui.add_space(4.0);
                        if widgets::button(ui, p, "Cancelar", true, ButtonKind::Ghost).clicked() {
                            decision = Some(Decision::Cancel);
                        }
                    });
                });

                if decision.is_none() && modal.should_close() {
                    decision = Some(Decision::Cancel);
                }

                match decision {
                    None => {
                        // El diálogo sigue abierto.
                        self.dialog = Some(Dialog::Unsaved { tab, action });
                    }
                    Some(Decision::Cancel) => {}
                    Some(Decision::Discard) => match action {
                        PendingAction::CloseTab(id) => self.close_tab_now(id),
                        PendingAction::CloseWindow { mut discarded } => {
                            discarded.push(tab);
                            self.perform(ctx, PendingAction::CloseWindow { discarded });
                        }
                    },
                    Some(Decision::Save) => {
                        if self.save(ctx, tab) {
                            self.perform(ctx, action);
                        }
                    }
                }
            }

            Dialog::Error { title, message } => {
                let mut accept = false;
                let modal = egui::Modal::new(egui::Id::unique("pg_error")).show(ctx, |ui| {
                    ui.set_width(430.0);
                    ui.label(
                        RichText::new(&title)
                            .size(18.0)
                            .family(FontFamily::Name(fonts::FAM_BOLD.into()))
                            .color(p.text_strong),
                    );
                    ui.add_space(8.0);
                    ui.label(RichText::new(&message).size(13.5).color(p.text_muted));
                    ui.add_space(20.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(ui, p, "Aceptar", true, ButtonKind::Primary).clicked() {
                            accept = true;
                        }
                    });
                });

                if !accept && !modal.should_close() {
                    self.dialog = Some(Dialog::Error { title, message });
                }
            }
        }
    }

    /// El título de la ventana refleja la pestaña activa (y su estado sin guardar).
    fn update_title(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get(self.active) else {
            if self.last_title != "Pergamino" {
                ctx.send_viewport_cmd(ViewportCommand::Title("Pergamino".to_owned()));
                self.last_title = "Pergamino".to_owned();
            }
            return;
        };
        let title = if tab.is_dirty() {
            format!("● {} — Pergamino", self.active_file_name())
        } else {
            format!("{} — Pergamino", self.active_file_name())
        };
        if self.last_title != title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }
}

impl eframe::App for PergaminoApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);

        // 1) Cierre de ventana: interceptar si hay una pestaña con cambios sin
        //    guardar (se pregunta por cada una) o si hay un diálogo abierto.
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            if self.dialog.is_some() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            } else if let Some(id) = self.any_dirty_tab(&[]) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.dialog = Some(Dialog::Unsaved {
                    tab: id,
                    action: PendingAction::CloseWindow {
                        discarded: Vec::new(),
                    },
                });
            }
        }

        // 2) Atajos de teclado (antes de que el editor consuma las teclas).
        if self.dialog.is_none() {
            self.handle_shortcuts(&ctx);
        }

        // 3) Archivos soltados sobre la ventana (cada uno en su pestaña).
        if self.dialog.is_none() {
            let dropped: Vec<PathBuf> = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .map(|f| f.path().to_path_buf())
                    .filter(|p| !p.as_os_str().is_empty())
                    .collect()
            });
            for path in dropped {
                self.open_path(&ctx, &path);
            }
        }

        // 4) Caducidad de los mensajes temporales.
        if self.toast_msg.is_some() && now > self.toast_until {
            self.toast_msg = None;
        }
        if self.toast_msg.is_some() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }

        let p = self.theme.palette();

        self.toolbar(ui, &ctx, p);
        self.tab_bar(ui, p);
        self.search_bar(ui, &ctx, p);
        self.status_bar(ui, p);
        self.outline_panel(ui, p);
        self.central(ui, &ctx, p);

        // 5) Superposición al arrastrar archivos sobre la ventana.
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            self.paint_drop_overlay(&ctx, p);
        }

        // 6) Diálogos modales.
        self.show_dialog(&ctx, p);

        // 7) Título de la ventana.
        self.update_title(&ctx);

        // 8) Captura de pantalla de desarrollo (`--screenshot`).
        if let Some(job) = &mut self.screenshot {
            if job.saved.load(std::sync::atomic::Ordering::Relaxed) {
                self.screenshot = None;
                self.allow_close = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            } else {
                ctx.request_repaint();
                job.frames += 1;
                if job.frames >= 10 && !job.requested {
                    job.requested = true;
                    let path = job.path.clone();
                    let saved = job.saved.clone();
                    let repaint = ctx.clone();
                    ctx.request_screenshot(move |image| {
                        if let Err(err) = save_screenshot(&path, &image) {
                            eprintln!("No se pudo guardar la captura: {err}");
                        }
                        saved.store(true, std::sync::atomic::Ordering::Relaxed);
                        repaint.request_repaint();
                    });
                }
            }
        }
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indice_activo_al_cerrar_pestanas() {
        // Cerrar una pestaña a la izquierda de la activa corre el índice.
        assert_eq!(active_after_close(2, 0, 4), 1);
        // Cerrar la activa deja la siguiente (la que ocupa su lugar).
        assert_eq!(active_after_close(1, 1, 4), 1);
        // Cerrar la última activa pasa a la anterior.
        assert_eq!(active_after_close(3, 3, 4), 2);
        // Cerrar una a la derecha no cambia la activa.
        assert_eq!(active_after_close(1, 3, 4), 1);
        // Si era la única, no queda ninguna (índice 0).
        assert_eq!(active_after_close(0, 0, 1), 0);
    }

    #[test]
    fn rotacion_de_pestanas() {
        assert_eq!(cycle_index(0, 3, 1), 1);
        assert_eq!(cycle_index(2, 3, 1), 0);
        assert_eq!(cycle_index(0, 3, -1), 2);
        assert_eq!(cycle_index(0, 1, 1), 0);
        assert_eq!(cycle_index(0, 0, 1), 0);
    }

    #[test]
    fn el_esquema_se_recalcula_solo_cuando_cambia_el_texto() {
        let mut t = Tab::untitled(1);
        t.text = "# A\n\n## B\n".into();
        t.ensure_outline();
        assert_eq!(t.outline.len(), 2);
        assert!(t.render_dirty, "hay que regenerar el texto con anclas");

        t.render_dirty = false;
        t.ensure_outline();
        assert!(!t.render_dirty, "el mismo texto no se vuelve a procesar");

        t.text.push_str("\n### C\n");
        t.ensure_outline();
        assert_eq!(t.outline.len(), 3);
        assert!(t.render_dirty);
    }

    #[test]
    fn indice_de_caracter_desde_byte() {
        let text = "# Corazón\n\n## Más\n";
        assert_eq!(byte_to_char_index(text, 0), 0);
        // Después de "# " hay 2 caracteres (el '#' y el espacio).
        assert_eq!(byte_to_char_index(text, 2), 2);
        // "Corazón" ocupa 7 bytes en UTF-8 (la ó ocupa 2): el salto byte→char
        // no es el mismo.
        let after_corazon = text.find('\n').unwrap();
        assert_eq!(byte_to_char_index(text, after_corazon), 9);
        // Un byte en medio de un carácter se redondea hacia abajo:
        // "# Coraz" son 7 caracteres y la 'ó' (2 bytes) empieza en el byte 7.
        let o_byte = text.find('ó').unwrap();
        assert_eq!(o_byte, 7);
        assert_eq!(byte_to_char_index(text, o_byte + 1), 7);
        // Fuera del texto: el final.
        assert_eq!(byte_to_char_index(text, 9999), text.chars().count());
    }

    #[test]
    fn estado_de_una_pestana() {
        let mut t = Tab::untitled(7);
        assert!(!t.is_dirty());
        assert!(t.is_pristine_untitled());
        assert_eq!(t.file_name(), "Sin título");
        t.text.push_str("# Hola");
        assert!(t.is_dirty());
        assert!(!t.is_pristine_untitled());
        t.saved = t.text.clone();
        assert!(!t.is_dirty());

        let loaded = file_io::LoadedFile {
            text: "hola\n".into(),
            crlf: true,
        };
        let t = Tab::from_loaded(8, PathBuf::from(r"C:\docs\nota.md"), loaded);
        assert_eq!(t.file_name(), "nota.md");
        assert_eq!(t.mode, ViewMode::Edit);
        assert!(t.crlf);
        assert!(!t.is_dirty());
        assert!(!t.is_pristine_untitled());
        assert!(t.focus_editor && t.scroll_to_top);
    }

    #[test]
    fn coincidencia_en_codigo_en_linea_se_mapea_al_texto_real() {
        // El motor de la Vista Amigable devuelve, para coincidencias dentro de
        // código en línea, un rango corrido un byte; el ajuste debe llevar el
        // reemplazo a la palabra exacta del Markdown original.
        let mut tab = Tab::from_loaded(
            1,
            PathBuf::from("ejemplo.md"),
            file_io::LoadedFile {
                text: include_str!("../docs/ejemplo.md").into(),
                crlf: false,
            },
        );
        tab.ensure_outline();
        let rendered = outline::render_text(&tab.text, &tab.outline);
        let body = friendly::strip_frontmatter(&rendered);
        let mut cache = CommonMarkCache::default();
        let id = egui::Id::unique("prueba-busqueda");
        *cache.search_query_mut(&id) = "texto".into();
        cache.update_search_matches(&id, body);
        let ranges = cache.search_ranges(&id).to_vec();
        assert_eq!(ranges.len(), 2, "dos apariciones visibles de «texto»");

        tab.search.query = "texto".into();
        tab.search.sync_matches(&tab.text);
        let raw_matches = tab.search.matches.clone();
        for r in ranges {
            let mapped = outline::body_range_to_source(&tab.text, &tab.outline, body, r.clone())
                .expect("el rango renderizado debe ser traducible");
            let snapped = snap_to_raw_match(mapped.clone(), &raw_matches);
            assert_eq!(
                &tab.text[snapped.clone()],
                "texto",
                "rango {r:?} mapeado a {mapped:?}"
            );
            assert_eq!(snapped.end - snapped.start, "texto".len());
        }
    }
}
