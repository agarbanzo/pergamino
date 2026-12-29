//! Ícono de Pergamino: un **pergamino** con el mark de título de Markdown (`#`)
//! sobre un azulejo violeta redondeado.
//!
//! Se dibuja por código con funciones de distancia (SDF) y supermuestreo, así
//! que no hay archivos de imagen que mantener a mano: la misma función genera
//! el ícono de la ventana y el `.ico` multirresolución que se embebe en el
//! ejecutable y usa el instalador.
//!
//! Para regenerar el archivo (solo al cambiar el diseño):
//!
//! ```text
//! cargo build --release
//! .\target\release\pergamino.exe --export-icon assets\pergamino.ico
//! ```

use std::fs;
use std::io;
use std::path::Path;

/// Tamaños (en píxeles) que se incluyen en el `.ico` de Windows.
pub const ICO_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

/// Factor de supermuestreo por lado (se promedian `SS × SS` muestras por píxel).
const SS: u32 = 4;

/// Escala del pergamino dentro del azulejo.
const SCROLL_ZOOM: f32 = 1.1;

// ---------------------------------------------------------------------------
// Color
// ---------------------------------------------------------------------------

fn rgb(r: u8, g: u8, b: u8) -> [f32; 3] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

// ---------------------------------------------------------------------------
// Funciones de distancia con signo (coordenadas normalizadas 0..1)
// ---------------------------------------------------------------------------

/// Rectángulo redondeado: centro, semilados, radio y rotación alrededor del centro.
#[derive(Clone, Copy)]
struct RoundRect {
    cx: f32,
    cy: f32,
    hw: f32,
    hh: f32,
    r: f32,
    angle: f32,
}

impl RoundRect {
    const fn new(cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> Self {
        Self {
            cx,
            cy,
            hw,
            hh,
            r,
            angle: 0.0,
        }
    }

    fn rotated(mut self, angle: f32) -> Self {
        self.angle = angle;
        self
    }

    /// Distancia con signo al rectángulo (negativa = adentro).
    fn sdf(&self, px: f32, py: f32) -> f32 {
        let (s, c) = self.angle.sin_cos();
        let dx = px - self.cx;
        let dy = py - self.cy;
        let lx = dx * c + dy * s;
        let ly = -dx * s + dy * c;
        let qx = lx.abs() - (self.hw - self.r);
        let qy = ly.abs() - (self.hh - self.r);
        let ax = qx.max(0.0);
        let ay = qy.max(0.0);
        (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - self.r
    }
}

fn sd_circle(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r
}

// ---------------------------------------------------------------------------
// Geometría del dibujo
// ---------------------------------------------------------------------------

/// Azulejo: cuadrado redondeado que ocupa todo el lienzo.
const TILE: RoundRect = RoundRect::new(0.5, 0.5, 0.5, 0.5, 0.225);
/// Hoja de papel entre los dos rollos.
const SHEET: RoundRect = RoundRect::new(0.5, 0.51, 0.235, 0.30, 0.02);
const TOP_ROLL: RoundRect = RoundRect::new(0.5, 0.255, 0.315, 0.075, 0.075);
const BOTTOM_ROLL: RoundRect = RoundRect::new(0.5, 0.765, 0.315, 0.075, 0.075);

/// Silueta completa del pergamino.
fn scroll_sdf(u: f32, v: f32) -> f32 {
    SHEET
        .sdf(u, v)
        .min(TOP_ROLL.sdf(u, v))
        .min(BOTTOM_ROLL.sdf(u, v))
}

/// Cinta de marcador que cuelga del rollo superior (con muesca en V abajo).
fn ribbon_sdf(u: f32, v: f32) -> f32 {
    let rect = RoundRect::new(0.6325, 0.39, 0.034, 0.085, 0.006).sdf(u, v);
    // Triángulo de la muesca: (0.5985, 0.475), (0.6665, 0.475), (0.6325, 0.435).
    let notch = (v - 0.435) - (u - 0.6325).abs() * 1.18;
    rect.max(notch * 0.647)
}

// ---------------------------------------------------------------------------
// Lienzo con composición "sobre" (source-over) y antialiasing analítico
// ---------------------------------------------------------------------------

struct Canvas {
    w: u32,
    h: u32,
    px: Vec<[f32; 4]>, // RGBA recto, 0..1
}

impl Canvas {
    fn new(w: u32, h: u32) -> Self {
        Self {
            w,
            h,
            px: vec![[0.0; 4]; (w * h) as usize],
        }
    }

    fn blend(&mut self, x: u32, y: u32, color: [f32; 3], alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        let i = (y * self.w + x) as usize;
        let dst = self.px[i];
        let out_a = alpha + dst[3] * (1.0 - alpha);
        if out_a <= 0.0 {
            return;
        }
        let k = dst[3] * (1.0 - alpha);
        self.px[i] = [
            (color[0] * alpha + dst[0] * k) / out_a,
            (color[1] * alpha + dst[1] * k) / out_a,
            (color[2] * alpha + dst[2] * k) / out_a,
            out_a,
        ];
    }

    /// Pinta una forma: `sdf` da la distancia y `shade` el color y la opacidad.
    /// `zoom` escala la forma alrededor del centro del lienzo (1.0 = sin escala);
    /// las clausuras reciben coordenadas del espacio de diseño.
    fn paint(
        &mut self,
        zoom: f32,
        sdf: &dyn Fn(f32, f32) -> f32,
        shade: &dyn Fn(f32, f32) -> ([f32; 3], f32),
    ) {
        let w = self.w as f32;
        let h = self.h as f32;
        for y in 0..self.h {
            for x in 0..self.w {
                let u = ((x as f32 + 0.5) / w - 0.5) / zoom + 0.5;
                let v = ((y as f32 + 0.5) / h - 0.5) / zoom + 0.5;
                let d = sdf(u, v);
                let cov = (0.5 - d * zoom * w).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let (color, alpha) = shade(u, v);
                self.blend(x, y, color, cov * alpha);
            }
        }
    }

    /// Sombra suave: la opacidad se desvanece con la distancia a la forma y se
    /// recorta a `clip` (otra forma), para que nunca se salga de su superficie.
    fn shadow(
        &mut self,
        zoom: f32,
        sdf: &dyn Fn(f32, f32) -> f32,
        clip: &dyn Fn(f32, f32) -> f32,
        softness: f32,
        opacity: f32,
        color: [f32; 3],
    ) {
        let w = self.w as f32;
        let h = self.h as f32;
        for y in 0..self.h {
            for x in 0..self.w {
                let u = ((x as f32 + 0.5) / w - 0.5) / zoom + 0.5;
                let v = ((y as f32 + 0.5) / h - 0.5) / zoom + 0.5;
                let t = (1.0 - sdf(u, v) / softness).clamp(0.0, 1.0);
                if t <= 0.0 {
                    continue;
                }
                let clip_cov = (0.5 - clip(u, v) * zoom * w).clamp(0.0, 1.0);
                if clip_cov <= 0.0 {
                    continue;
                }
                self.blend(x, y, color, t * t * opacity * clip_cov);
            }
        }
    }

    /// Reduce el lienzo `ss × ss` a RGBA de 8 bits (promedio en espacio
    /// premultiplicado para no oscurecer los bordes semitransparentes).
    fn downsample(&self, ss: u32) -> Vec<u8> {
        let ow = self.w / ss;
        let oh = self.h / ss;
        let samples = (ss * ss) as f32;
        let mut out = Vec::with_capacity((ow * oh * 4) as usize);
        for oy in 0..oh {
            for ox in 0..ow {
                let mut acc = [0.0f32; 4];
                for sy in 0..ss {
                    for sx in 0..ss {
                        let p = self.px[((oy * ss + sy) * self.w + ox * ss + sx) as usize];
                        acc[0] += p[0] * p[3];
                        acc[1] += p[1] * p[3];
                        acc[2] += p[2] * p[3];
                        acc[3] += p[3];
                    }
                }
                let a_sum = acc[3];
                if a_sum > 0.0 {
                    acc[0] /= a_sum;
                    acc[1] /= a_sum;
                    acc[2] /= a_sum;
                }
                let a = a_sum / samples;
                for (i, v) in acc.iter().enumerate() {
                    let v = if i == 3 { a } else { *v };
                    out.push((v * 255.0).round().clamp(0.0, 255.0) as u8);
                }
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Dibujo del ícono
// ---------------------------------------------------------------------------

/// Dibuja el ícono en `size × size` píxeles y devuelve RGBA (alfa recto).
pub fn render(size: u32) -> Vec<u8> {
    let n = size * SS;
    let mut c = Canvas::new(n, n);
    let z = SCROLL_ZOOM;

    // En tamaños chicos los trazos se engrosan para que se sigan leyendo.
    let stroke = 0.015f32.max(0.6 / (size as f32 * z));

    let violet = rgb(0x5b, 0x2f, 0xd6);
    let violet_soft = rgb(0xb1, 0x9c, 0xf0);
    let paper_shadow = rgb(0x5a, 0x3a, 0x14);

    // Azulejo en coordenadas de diseño (para recortar sombras del pergamino).
    let tile = |u: f32, v: f32| TILE.sdf((u - 0.5) * z + 0.5, (v - 0.5) * z + 0.5) / z;
    let tile_world = |u: f32, v: f32| TILE.sdf(u, v);
    let sheet = |u: f32, v: f32| SHEET.sdf(u, v);

    // 1) Azulejo violeta con degradé diagonal.
    c.paint(1.0, &tile_world, &|u, v| {
        (
            mix(rgb(0xbd, 0x9d, 0xff), rgb(0x63, 0x25, 0xd4), (u + v) * 0.5),
            1.0,
        )
    });
    // Resplandor suave arriba a la izquierda, recortado al azulejo.
    c.shadow(
        1.0,
        &|u, v| sd_circle(u, v, 0.30, 0.22, 0.26),
        &tile_world,
        0.45,
        0.14,
        [1.0, 1.0, 1.0],
    );

    // 2) Sombra del pergamino sobre el azulejo.
    c.shadow(
        z,
        &|u, v| scroll_sdf(u, v - 0.03),
        &tile,
        0.08,
        0.38,
        rgb(0x2a, 0x0f, 0x5c),
    );

    // 3) Hoja de papel.
    c.paint(z, &sheet, &|_, v| {
        (
            mix(
                rgb(0xff, 0xfd, 0xf6),
                rgb(0xef, 0xe5, 0xcf),
                (v - 0.2) / 0.6,
            ),
            1.0,
        )
    });
    // Sombra que proyectan los rollos sobre la hoja.
    c.shadow(
        z,
        &|u, v| RoundRect::new(0.5, 0.31, 0.235, 0.02, 0.0).sdf(u, v),
        &sheet,
        0.055,
        0.30,
        paper_shadow,
    );
    c.shadow(
        z,
        &|u, v| RoundRect::new(0.5, 0.705, 0.235, 0.015, 0.0).sdf(u, v),
        &sheet,
        0.045,
        0.18,
        paper_shadow,
    );

    // 4) Cinta de marcador ámbar.
    c.paint(z, &ribbon_sdf, &|_, v| {
        (
            mix(
                rgb(0xff, 0xc4, 0x4d),
                rgb(0xf0, 0x96, 0x1a),
                (v - 0.3) / 0.18,
            ),
            1.0,
        )
    });

    // 5) Marks de Markdown sobre la hoja: un `#` de título y tres renglones.
    let hash = [
        RoundRect::new(0.349, 0.43, stroke, 0.078, stroke).rotated(0.22),
        RoundRect::new(0.421, 0.43, stroke, 0.078, stroke).rotated(0.22),
        RoundRect::new(0.385, 0.398, 0.08, stroke, stroke),
        RoundRect::new(0.385, 0.462, 0.08, stroke, stroke),
    ];
    c.paint(
        z,
        &|u, v| hash.iter().map(|r| r.sdf(u, v)).fold(f32::MAX, f32::min),
        &|_, _| (violet, 1.0),
    );
    for (y, x1) in [(0.545, 0.695), (0.592, 0.62), (0.639, 0.66)] {
        let hw = (x1 - 0.305) / 2.0;
        let line = RoundRect::new(0.305 + hw, y, hw, stroke, stroke);
        c.paint(z, &|u, v| line.sdf(u, v), &|_, _| (violet_soft, 1.0));
    }

    // 6) Rollos (cilindros de papel) arriba y abajo, con su tapa en un extremo.
    for (cy, cap_x) in [(0.255, 0.74), (0.765, 0.26)] {
        let roll = RoundRect::new(0.5, cy, 0.315, 0.075, 0.075);
        c.paint(z, &|u, v| roll.sdf(u, v), &|_, v| {
            let t = ((v - (cy - 0.075)) / 0.15).clamp(0.0, 1.0);
            (mix(rgb(0xff, 0xff, 0xff), rgb(0xe0, 0xd2, 0xb5), t), 1.0)
        });
        // Brillo a lo largo del rollo.
        let shine = RoundRect::new(0.5, cy - 0.043, 0.26, 0.012, 0.012);
        c.paint(z, &|u, v| shine.sdf(u, v), &|_, _| ([1.0, 1.0, 1.0], 0.55));
        // Tapa: el corte del rollo, con el hueco interior.
        for (r, color) in [
            (0.075, rgb(0xe9, 0xdc, 0xc2)),
            (0.047, rgb(0xcd, 0xbc, 0x9b)),
            (0.02, rgb(0xae, 0x9b, 0x75)),
        ] {
            c.paint(z, &|u, v| sd_circle(u, v, cap_x, cy, r), &|_, _| {
                (color, 1.0)
            });
        }
    }

    c.downsample(SS)
}

/// Ícono para la ventana de la aplicación.
pub fn window_icon() -> eframe::egui::IconData {
    let s = 64u32;
    eframe::egui::IconData {
        rgba: render(s),
        width: s,
        height: s,
    }
}

// ---------------------------------------------------------------------------
// Archivo .ico (Windows)
// ---------------------------------------------------------------------------

fn png_bytes(rgba: &[u8], size: u32) -> io::Result<Vec<u8>> {
    use image::ImageEncoder;
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(rgba, size, size, image::ExtendedColorType::Rgba8)
        .map_err(io::Error::other)?;
    Ok(png)
}

/// Cuadro clásico (DIB de 32 bits + máscara AND) para tamaños de hasta 128 px.
fn dib_frame(size: u32, rgba: &[u8]) -> Vec<u8> {
    let n = size as usize;
    let row_bytes = n.div_ceil(32) * 4; // máscara de 1 bit por píxel, alineada a 4 bytes
    let mut out = Vec::with_capacity(40 + n * n * 4 + n * row_bytes);

    // BITMAPINFOHEADER
    out.extend_from_slice(&40u32.to_le_bytes()); // biSize
    out.extend_from_slice(&(size as i32).to_le_bytes()); // biWidth
    out.extend_from_slice(&((size * 2) as i32).to_le_bytes()); // biHeight (XOR + AND)
    out.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    out.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    out.extend_from_slice(&0u32.to_le_bytes()); // biCompression = BI_RGB
    out.extend_from_slice(&((n * n * 4) as u32).to_le_bytes()); // biSizeImage
    out.extend_from_slice(&0i32.to_le_bytes()); // biXPelsPerMeter
    out.extend_from_slice(&0i32.to_le_bytes()); // biYPelsPerMeter
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant

    // Píxeles XOR: BGRA, de abajo hacia arriba.
    for y in (0..n).rev() {
        for x in 0..n {
            let i = (y * n + x) * 4;
            out.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
        }
    }
    // Máscara AND: 1 = totalmente transparente.
    for y in (0..n).rev() {
        let mut row = vec![0u8; row_bytes];
        for x in 0..n {
            if rgba[(y * n + x) * 4 + 3] == 0 {
                row[x / 8] |= 0x80 >> (x % 8);
            }
        }
        out.extend_from_slice(&row);
    }
    out
}

/// Arma el archivo `.ico` a partir de los cuadros `(tamaño, datos)`.
fn encode_ico(frames: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes()); // reservado
    out.extend_from_slice(&1u16.to_le_bytes()); // tipo 1 = ícono
    out.extend_from_slice(&(frames.len() as u16).to_le_bytes());

    let mut offset = 6 + 16 * frames.len() as u32;
    for (size, data) in frames {
        let dim = if *size >= 256 { 0u8 } else { *size as u8 };
        out.extend_from_slice(&[dim, dim, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes()); // planos
        out.extend_from_slice(&32u16.to_le_bytes()); // bits por píxel
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in frames {
        out.extend_from_slice(data);
    }
    out
}

/// Genera el `.ico` multirresolución en memoria.
pub fn ico_bytes() -> io::Result<Vec<u8>> {
    let mut frames = Vec::with_capacity(ICO_SIZES.len());
    for &s in &ICO_SIZES {
        let rgba = render(s);
        // 256 px va comprimido como PNG (obligatorio); el resto, DIB clásico.
        let data = if s >= 256 {
            png_bytes(&rgba, s)?
        } else {
            dib_frame(s, &rgba)
        };
        frames.push((s, data));
    }
    Ok(encode_ico(&frames))
}

/// Escribe el `.ico` y, junto a él, un PNG de 256 px como vista previa.
pub fn export(ico_path: &Path) -> io::Result<()> {
    if let Some(parent) = ico_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    fs::write(ico_path, ico_bytes()?)?;
    fs::write(
        ico_path.with_extension("png"),
        png_bytes(&render(256), 256)?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_devuelve_rgba_del_tamano_pedido() {
        for size in [16u32, 32, 64, 256] {
            let rgba = render(size);
            assert_eq!(rgba.len(), (size * size * 4) as usize);
            assert!(rgba.iter().any(|&b| b > 0), "el ícono no puede ser vacío");
        }
    }

    #[test]
    fn esquinas_transparentes_y_centro_opaco() {
        let s = 64u32;
        let rgba = render(s);
        let alpha = |x: u32, y: u32| rgba[((y * s + x) * 4 + 3) as usize];
        // Las esquinas del azulejo redondeado quedan fuera (ni el resplandor se sale).
        assert_eq!(alpha(0, 0), 0);
        assert_eq!(alpha(s - 1, 0), 0);
        assert_eq!(alpha(0, s - 1), 0);
        assert_eq!(alpha(s - 1, s - 1), 0);
        // El centro (hoja del pergamino) es opaco.
        assert_eq!(alpha(s / 2, s / 2), 255);
        // El azulejo, arriba del rollo, es violeta: más azul que verde.
        assert_eq!(alpha(s / 2, 4), 255);
        let i = ((4 * s + s / 2) * 4) as usize;
        assert!(rgba[i + 2] > rgba[i + 1], "el fondo debería ser violeta");
    }

    #[test]
    fn el_pergamino_es_claro_sobre_el_azulejo() {
        // La hoja (centro) es crema: los tres canales altos y parejos.
        let s = 128u32;
        let rgba = render(s);
        let i = ((s / 2 * s + s / 2) * 4) as usize;
        let (r, g, b) = (rgba[i], rgba[i + 1], rgba[i + 2]);
        assert!(r > 200 && g > 190 && b > 160, "hoja={r},{g},{b}");
        assert!(r >= b, "la hoja es cálida (más rojo que azul)");
    }

    #[test]
    fn ico_tiene_los_tamanos_y_formatos_esperados() {
        let ico = ico_bytes().unwrap();
        assert_eq!(u16::from_le_bytes([ico[0], ico[1]]), 0, "reservado");
        assert_eq!(u16::from_le_bytes([ico[2], ico[3]]), 1, "tipo ícono");
        assert_eq!(
            u16::from_le_bytes([ico[4], ico[5]]) as usize,
            ICO_SIZES.len(),
            "cantidad de cuadros"
        );

        for (i, &expected) in ICO_SIZES.iter().enumerate() {
            let e = 6 + i * 16;
            let dim = if expected >= 256 { 0 } else { expected as u8 };
            assert_eq!(ico[e], dim, "ancho del cuadro {i}");
            assert_eq!(ico[e + 1], dim, "alto del cuadro {i}");
            let len =
                u32::from_le_bytes([ico[e + 8], ico[e + 9], ico[e + 10], ico[e + 11]]) as usize;
            let off =
                u32::from_le_bytes([ico[e + 12], ico[e + 13], ico[e + 14], ico[e + 15]]) as usize;
            assert!(off + len <= ico.len(), "el cuadro {i} se sale del archivo");
            let data = &ico[off..off + len];
            if expected >= 256 {
                assert_eq!(&data[..8], b"\x89PNG\r\n\x1a\n", "256 px debe ser PNG");
            } else {
                assert_eq!(
                    u32::from_le_bytes([data[0], data[1], data[2], data[3]]),
                    40,
                    "los cuadros chicos son DIB (BITMAPINFOHEADER)"
                );
                let w = i32::from_le_bytes([data[4], data[5], data[6], data[7]]);
                let h = i32::from_le_bytes([data[8], data[9], data[10], data[11]]);
                assert_eq!(w, expected as i32);
                assert_eq!(h, expected as i32 * 2, "altura XOR + AND");
            }
        }
    }
}
