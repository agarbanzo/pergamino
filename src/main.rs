#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Pergamino — lector y editor de Markdown nativo para Windows.
//!
//! Interfaz en Rust puro con egui/eframe (sin WebView, sin Chromium):
//! un único ejecutable que abre `.md`, los edita en modo nativo con los marks
//! resaltados y los muestra renderizados en la "Vista Amigable".

mod app;
mod editor;
mod export;
mod file_io;
mod fonts;
mod friendly;
mod highlight;
mod icon;
mod outline;
mod search;
mod settings;
mod theme;
mod widgets;

use std::path::PathBuf;

use eframe::egui;

fn main() -> eframe::Result {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();

    // Herramienta de desarrollo: regenera el ícono (assets/pergamino.ico y un
    // PNG de vista previa) sin abrir la ventana.
    if let Some(pos) = args.iter().position(|a| a == "--export-icon") {
        let out = args
            .get(pos + 1)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("pergamino.ico"));
        return match icon::export(&out) {
            Ok(()) => Ok(()),
            Err(err) => {
                eprintln!("No se pudo exportar el ícono en {}: {err}", out.display());
                std::process::exit(1);
            }
        };
    }

    // Permitir abrir uno o varios archivos desde la línea de comandos:
    // `pergamino nota.md otro.md` (cada uno en su pestaña). También se acepta
    // `--screenshot <ruta.png>` (herramienta de desarrollo/documentación).
    let mut screenshot: Option<PathBuf> = None;
    let mut initial_files: Vec<PathBuf> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--screenshot" {
            screenshot = args.get(i + 1).map(PathBuf::from);
            i += 2;
            continue;
        }
        let path = PathBuf::from(&args[i]);
        if path.is_file() {
            initial_files.push(path);
        }
        i += 1;
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Pergamino")
            .with_app_id("pergamino")
            .with_inner_size([1180.0, 780.0])
            .with_min_inner_size([700.0, 460.0])
            .with_icon(icon::window_icon()),
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        "Pergamino",
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::PergaminoApp::new(
                cc,
                initial_files,
                screenshot,
            )))
        }),
    )
}
