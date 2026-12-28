#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Pergamino — lector y editor de Markdown nativo para Windows.
//!
//! Interfaz en Rust puro con egui/eframe (sin WebView, sin Chromium):
//! un único ejecutable que abre `.md`, los edita en modo nativo con los marks
//! resaltados y los muestra renderizados en la "Vista Amigable".

mod app;
mod editor;
mod file_io;
mod fonts;
mod friendly;
mod highlight;
mod settings;
mod theme;
mod widgets;

use std::path::PathBuf;

use eframe::egui;

fn main() -> eframe::Result {
    // Permitir abrir un archivo desde la línea de comandos: `pergamino nota.md`
    let initial_file = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .find(|p| p.is_file());

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Pergamino")
            .with_app_id("pergamino")
            .with_inner_size([1180.0, 780.0])
            .with_min_inner_size([700.0, 460.0])
            .with_icon(app_icon()),
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        "Pergamino",
        options,
        Box::new(move |cc| Ok(Box::new(app::PergaminoApp::new(cc, initial_file)))),
    )
}

// ---------------------------------------------------------------------------
// Ícono de la ventana, dibujado por código (sin archivos externos)
// ---------------------------------------------------------------------------

/// Distancia firmada a un rectángulo redondeado (negativa = adentro).
fn sd_round_rect(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - (hw - r);
    let qy = (py - cy).abs() - (hh - r);
    let ax = qx.max(0.0);
    let ay = qy.max(0.0);
    (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - r
}

fn lerp_u8(a: u8, b: u8, t: f32) -> f32 {
    a as f32 + (b as f32 - a as f32) * t
}

fn blend(dst: &mut [f32; 3], src: [u8; 3], alpha: f32) {
    if alpha <= 0.0 {
        return;
    }
    for i in 0..3 {
        dst[i] = dst[i] * (1.0 - alpha) + src[i] as f32 * alpha;
    }
}

fn app_icon() -> egui::IconData {
    const S: usize = 64;
    let mut rgba = vec![0u8; S * S * 4];

    for y in 0..S {
        for x in 0..S {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;

            // Cuadrado violeta redondeado con degradé diagonal (#7c3aed → #a882ff)
            let outer = sd_round_rect(fx, fy, 32.0, 32.0, 30.0, 30.0, 13.5);
            let outer_a = (0.5 - outer).clamp(0.0, 1.0);
            if outer_a <= 0.0 {
                continue;
            }

            let t = ((fx + fy) / (2.0 * S as f32)).clamp(0.0, 1.0);
            let mut c = [
                lerp_u8(0x7c, 0xa8, t),
                lerp_u8(0x3a, 0x82, t),
                lerp_u8(0xed, 0xff, t),
            ];

            // Página
            let page = sd_round_rect(fx, fy, 32.0, 31.5, 14.0, 21.0, 4.5);
            blend(&mut c, [0xfa, 0xf8, 0xff], (0.5 - page).clamp(0.0, 1.0));

            // Renglones (alineados a la izquierda en x = 23)
            let lines: [(f32, f32); 4] = [(21.0, 9.0), (29.0, 6.0), (37.0, 9.0), (45.0, 4.5)];
            for (cy, hw) in lines {
                let cx = 23.0 + hw;
                let d = sd_round_rect(fx, fy, cx, cy, hw, 1.5, 1.5);
                blend(&mut c, [0x7c, 0x5c, 0xe0], (0.5 - d).clamp(0.0, 1.0));
            }

            let i = (y * S + x) * 4;
            rgba[i] = c[0].round().clamp(0.0, 255.0) as u8;
            rgba[i + 1] = c[1].round().clamp(0.0, 255.0) as u8;
            rgba[i + 2] = c[2].round().clamp(0.0, 255.0) as u8;
            rgba[i + 3] = (outer_a * 255.0).round() as u8;
        }
    }

    egui::IconData {
        rgba,
        width: S as u32,
        height: S as u32,
    }
}
