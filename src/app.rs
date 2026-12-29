//! Estado y lógica de la aplicación Pergamino.

use std::path::{Path, PathBuf};
use std::time::Duration;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Key, KeyboardShortcut,
    Layout, Margin, Modifiers, RichText, Sense, Stroke, StrokeKind, ViewportCommand,
};
use egui_commonmark::CommonMarkCache;

use crate::editor;
use crate::file_io;
use crate::fonts;
use crate::friendly;
use crate::highlight::Highlighter;
use crate::settings::Settings;
use crate::theme::{self, Palette, ThemeKind};
use crate::widgets::{self, ButtonKind};

/// Modo de visualización del documento.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    /// Edición en modo nativo, con los marks visibles y resaltados.
    Edit,
    /// "Vista Amigable": el documento renderizado, listo para leer.
    Read,
}

/// Acción que quedó esperando la decisión del usuario sobre cambios sin guardar.
#[derive(Clone, PartialEq, Eq)]
enum PendingAction {
    OpenDialog,
    OpenPath(PathBuf),
    NewDocument,
    CloseWindow,
}

enum Dialog {
    Unsaved { action: PendingAction },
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

pub struct PergaminoApp {
    // --- Documento ---
    text: String,
    /// Copia del texto tal como se guardó (o se cargó) por última vez.
    saved: String,
    path: Option<PathBuf>,
    /// El archivo original usa CRLF; se respeta al guardar.
    crlf: bool,
    /// `true` cuando hay un documento "abierto" (aunque esté vacío).
    document_open: bool,
    mode: ViewMode,

    // --- Apariencia ---
    theme: ThemeKind,
    settings: Settings,

    // --- Recursos de renderizado ---
    cache: CommonMarkCache,
    highlighter: Highlighter,

    // --- Estado efímero de la interfaz ---
    dialog: Option<Dialog>,
    allow_close: bool,
    focus_editor: bool,
    scroll_to_top: bool,
    toast_msg: Option<String>,
    toast_until: f64,
    last_title: String,
}

impl PergaminoApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_file: Option<PathBuf>) -> Self {
        theme::install(&cc.egui_ctx);

        let settings = Settings::load();
        let theme = settings.theme();
        cc.egui_ctx.set_theme(theme.to_egui());

        let mut app = Self {
            text: String::new(),
            saved: String::new(),
            path: None,
            crlf: false,
            document_open: false,
            mode: ViewMode::Edit,
            theme,
            settings,
            cache: CommonMarkCache::default(),
            highlighter: Highlighter::default(),
            dialog: None,
            allow_close: false,
            focus_editor: false,
            scroll_to_top: false,
            toast_msg: None,
            toast_until: 0.0,
            last_title: String::new(),
        };

        if let Some(path) = initial_file {
            app.open_path(&cc.egui_ctx, &path);
        }
        app
    }

    // -----------------------------------------------------------------------
    // Estado del documento
    // -----------------------------------------------------------------------

    fn is_dirty(&self) -> bool {
        self.text != self.saved
    }

    fn file_name(&self) -> String {
        self.path
            .as_deref()
            .map(file_io::display_name)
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

    fn open_path(&mut self, ctx: &egui::Context, path: &Path) {
        // Normalizar a ruta absoluta (sin el prefijo `\\?\` de `canonicalize`)
        // para que la barra de estado y los recientes sean estables.
        let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let path = abs.as_path();

        match file_io::read_markdown(path) {
            Ok(loaded) => {
                self.text = loaded.text.clone();
                self.saved = loaded.text;
                self.crlf = loaded.crlf;
                self.path = Some(path.to_path_buf());
                self.document_open = true;
                self.highlighter.invalidate();
                self.scroll_to_top = true;
                self.focus_editor = true;
                self.settings.touch_recent(path);
                let msg = format!("Abierto: {}", file_io::display_name(path));
                self.set_toast(ctx, msg);
            }
            Err(err) => {
                self.settings.remove_recent(path);
                self.show_error("No se pudo abrir el archivo", err);
            }
        }
    }

    fn request_open_path(&mut self, ctx: &egui::Context, path: PathBuf) {
        if self.is_dirty() {
            self.dialog = Some(Dialog::Unsaved {
                action: PendingAction::OpenPath(path),
            });
        } else {
            self.open_path(ctx, &path);
        }
    }

    fn request_open_dialog(&mut self, ctx: &egui::Context) {
        if self.is_dirty() {
            self.dialog = Some(Dialog::Unsaved {
                action: PendingAction::OpenDialog,
            });
        } else {
            self.open_dialog(ctx);
        }
    }

    fn open_dialog(&mut self, ctx: &egui::Context) {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Abrir archivo Markdown")
            .add_filter("Markdown", &["md", "markdown", "mdown", "mkd"])
            .add_filter("Texto", &["txt"]);
        if let Some(dir) = self.path.as_deref().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            self.open_path(ctx, &path);
        }
    }

    fn request_new(&mut self) {
        if self.is_dirty() {
            self.dialog = Some(Dialog::Unsaved {
                action: PendingAction::NewDocument,
            });
        } else {
            self.new_document();
        }
    }

    fn new_document(&mut self) {
        self.text.clear();
        self.saved.clear();
        self.path = None;
        self.crlf = false;
        self.document_open = true;
        self.mode = ViewMode::Edit;
        self.highlighter.invalidate();
        self.scroll_to_top = true;
        self.focus_editor = true;
    }

    /// Guarda en la ruta actual o, si el documento es nuevo, abre "Guardar como".
    /// Devuelve `true` si se escribió en disco.
    fn save(&mut self, ctx: &egui::Context) -> bool {
        match self.path.clone() {
            Some(path) => self.write_to(ctx, &path),
            None => self.save_as(ctx),
        }
    }

    fn save_as(&mut self, ctx: &egui::Context) -> bool {
        let suggested = self
            .path
            .as_deref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "sin-titulo.md".to_owned());

        let mut dialog = rfd::FileDialog::new()
            .set_title("Guardar como")
            .add_filter("Markdown", &["md", "markdown"])
            .add_filter("Texto", &["txt"])
            .set_file_name(&suggested);
        if let Some(dir) = self.path.as_deref().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(dir);
        }

        match dialog.save_file() {
            Some(path) => {
                let path = file_io::ensure_markdown_extension(path);
                self.write_to(ctx, &path)
            }
            None => false,
        }
    }

    fn write_to(&mut self, ctx: &egui::Context, path: &Path) -> bool {
        match file_io::write_markdown(path, &self.text, self.crlf) {
            Ok(()) => {
                self.path = Some(path.to_path_buf());
                self.saved = self.text.clone();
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

    fn perform(&mut self, ctx: &egui::Context, action: PendingAction) {
        match action {
            PendingAction::OpenDialog => self.open_dialog(ctx),
            PendingAction::OpenPath(path) => self.open_path(ctx, &path),
            PendingAction::NewDocument => self.new_document(),
            PendingAction::CloseWindow => {
                self.allow_close = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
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
        self.highlighter.invalidate();
    }

    fn toggle_mode(&mut self) {
        self.mode = match self.mode {
            ViewMode::Edit => ViewMode::Read,
            ViewMode::Read => ViewMode::Edit,
        };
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

        let (save_as, save, open, new, toggle) = ctx.input_mut(|i| {
            let save_as = i.consume_shortcut(&KeyboardShortcut::new(ctrl_shift, Key::S));
            let save = i.consume_shortcut(&KeyboardShortcut::new(ctrl, Key::S));
            let open = i.consume_shortcut(&KeyboardShortcut::new(ctrl, Key::O));
            let new = i.consume_shortcut(&KeyboardShortcut::new(ctrl, Key::N));
            let toggle = i.consume_shortcut(&KeyboardShortcut::new(ctrl, Key::E));
            (save_as, save, open, new, toggle)
        });

        if save_as {
            if self.document_open {
                self.save_as(ctx);
            }
        } else if save && self.document_open {
            self.save(ctx);
        }

        if open {
            self.request_open_dialog(ctx);
        }
        if new {
            self.request_new();
        }
        if toggle && self.document_open {
            self.toggle_mode();
        }
    }

    // -----------------------------------------------------------------------
    // Interfaz
    // -----------------------------------------------------------------------

    fn toolbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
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
                        .on_hover_text("Abrir un archivo Markdown  ·  Ctrl+O")
                        .clicked()
                    {
                        self.request_open_dialog(ctx);
                    }

                    let can_save = self.document_open && self.is_dirty();
                    if widgets::button(ui, p, "Guardar", can_save, ButtonKind::Ghost)
                        .on_hover_text("Guardar los cambios  ·  Ctrl+S")
                        .clicked()
                    {
                        self.save(ctx);
                    }

                    if widgets::button(ui, p, "Guardar como", self.document_open, ButtonKind::Ghost)
                        .on_hover_text("Guardar en otro archivo  ·  Ctrl+Shift+S")
                        .clicked()
                    {
                        self.save_as(ctx);
                    }

                    // Zona derecha: tema y selector de modo
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(ui, p, self.theme.switch_label(), true, ButtonKind::Ghost)
                            .on_hover_text("Cambiar entre tema oscuro y claro")
                            .clicked()
                        {
                            self.toggle_theme(ctx);
                        }

                        if self.document_open {
                            ui.add_space(8.0);
                            let items = [
                                ("Editar", "Modo nativo: los marks a la vista  ·  Ctrl+E"),
                                (
                                    "Vista Amigable",
                                    "El documento renderizado, listo para leer  ·  Ctrl+E",
                                ),
                            ];
                            let selected = match self.mode {
                                ViewMode::Edit => 0,
                                ViewMode::Read => 1,
                            };
                            if let Some(i) = widgets::segmented(ui, p, &items, selected) {
                                let wanted = if i == 0 {
                                    ViewMode::Edit
                                } else {
                                    ViewMode::Read
                                };
                                if wanted != self.mode {
                                    self.toggle_mode();
                                }
                            }
                        }
                    });
                });
            });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui, p: &Palette) {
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
                        if self.document_open && self.is_dirty() {
                            widgets::dot_label(ui, p.warn, "Sin guardar", 11.5);
                            ui.add_space(10.0);
                        }
                        if self.document_open {
                            let words = self.text.split_whitespace().count();
                            let chars = self.text.chars().count();
                            ui.label(
                                RichText::new(format!("{words} palabras · {chars} caracteres"))
                                    .size(11.5)
                                    .color(p.text_muted),
                            );
                            ui.add_space(8.0);
                        }

                        // Izquierda: mensaje temporal o ruta del archivo
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            if let Some(msg) = &self.toast_msg {
                                ui.label(
                                    RichText::new(msg)
                                        .size(11.5)
                                        .family(FontFamily::Name(fonts::FAM_BOLD.into()))
                                        .color(p.accent),
                                );
                            } else if let Some(path) = &self.path {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(path.display().to_string())
                                            .size(11.5)
                                            .color(p.text_muted),
                                    )
                                    .truncate(),
                                );
                            } else if self.document_open {
                                ui.label(
                                    RichText::new("Sin título — todavía no se guardó en disco")
                                        .size(11.5)
                                        .color(p.text_muted),
                                );
                            }
                        });
                    });
                });
            });
    }

    fn central(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        let to_top = self.scroll_to_top;
        self.scroll_to_top = false;

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(p.bg))
            .show(ui, |ui| {
                if !self.document_open {
                    self.welcome(ui, ctx, p);
                } else {
                    match self.mode {
                        ViewMode::Edit => self.editor_view(ui, p, to_top),
                        ViewMode::Read => self.read_view(ui, p, to_top),
                    }
                }
            });
    }

    fn editor_view(&mut self, ui: &mut egui::Ui, p: &Palette, to_top: bool) {
        let avail_h = ui.available_height();
        let mut area = egui::ScrollArea::vertical()
            .id_salt("pg_editor_scroll")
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
                    let resp = editor::show(
                        ui,
                        &mut self.text,
                        &mut self.highlighter,
                        p,
                        self.theme.tag(),
                        avail_h - 80.0,
                    );
                    if std::mem::take(&mut self.focus_editor) {
                        resp.request_focus();
                    }
                });
            });
            ui.add_space(140.0);
        });
    }

    fn read_view(&mut self, ui: &mut egui::Ui, p: &Palette, to_top: bool) {
        let mut area = egui::ScrollArea::vertical()
            .id_salt("pg_read_scroll")
            .auto_shrink([false, false]);
        if to_top {
            area = area.vertical_scroll_offset(0.0);
        }

        area.show(ui, |ui| {
            friendly::show(ui, &self.text, &mut self.cache, p);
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
                WelcomeAction::OpenDialog => self.request_open_dialog(ctx),
                WelcomeAction::New => self.request_new(),
                WelcomeAction::OpenPath(path) => self.request_open_path(ctx, path),
            }
        }
    }

    fn paint_drop_overlay(&self, ctx: &egui::Context, p: &Palette) {
        let screen = ctx.content_rect();
        let layer_id = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("pg_drop"));
        let painter = ctx.layer_painter(layer_id);

        let tint = Color32::from_rgba_unmultiplied(
            p.accent.r(),
            p.accent.g(),
            p.accent.b(),
            30,
        );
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
            Dialog::Unsaved { action } => {
                let mut decision: Option<Decision> = None;
                let name = self.file_name();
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
                        self.dialog = Some(Dialog::Unsaved { action });
                    }
                    Some(Decision::Cancel) => {}
                    Some(Decision::Discard) => self.perform(ctx, action),
                    Some(Decision::Save) => {
                        if self.save(ctx) {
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

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = if !self.document_open {
            "Pergamino".to_owned()
        } else if self.is_dirty() {
            format!("● {} — Pergamino", self.file_name())
        } else {
            format!("{} — Pergamino", self.file_name())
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

        // 1) Cierre de ventana: interceptar si hay cambios sin guardar o si hay
        //    un diálogo abierto (para que la X no se saltee la confirmación).
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            if self.dialog.is_some() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            } else if self.is_dirty() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.dialog = Some(Dialog::Unsaved {
                    action: PendingAction::CloseWindow,
                });
            }
        }

        // 2) Atajos de teclado (antes de que el editor consuma las teclas).
        if self.dialog.is_none() {
            self.handle_shortcuts(&ctx);
        }

        // 3) Archivos soltados sobre la ventana.
        if self.dialog.is_none() {
            let dropped: Vec<PathBuf> = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .map(|f| f.path().to_path_buf())
                    .filter(|p| !p.as_os_str().is_empty())
                    .collect()
            });
            if let Some(path) = dropped.into_iter().next() {
                self.request_open_path(&ctx, path);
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
        self.status_bar(ui, p);
        self.central(ui, &ctx, p);

        // 5) Superposición al arrastrar archivos sobre la ventana.
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            self.paint_drop_overlay(&ctx, p);
        }

        // 6) Diálogos modales.
        self.show_dialog(&ctx, p);

        // 7) Título de la ventana.
        self.update_title(&ctx);
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }
}
