//! Estado y lógica de la aplicación Pergamino.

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
use crate::highlight::{Highlighter, fnv1a};
use crate::outline::{self, Heading};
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
                        theme_tag,
                        tab.id,
                        avail_h - 80.0,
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
}
