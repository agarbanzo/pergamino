# Pergamino 📜

**Lector y editor de Markdown para Windows:** aplicación de escritorio nativa,
escrita en Rust puro y compilada a un único `.exe`. Sin WebView, sin Chromium,
sin Electron.

![Rust](https://img.shields.io/badge/Rust-1.88%2B-b7410e?logo=rust&logoColor=white)
![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-0078d4?logo=windows&logoColor=white)

## ✨ Qué hace

- **Modo Editar (nativo):** escribís el Markdown tal cual, con los *marks*
  visibles (`#`, `**`, `>`, `` ` ``, `[ ]`, etc.) pero resaltados y atenuados:
  los títulos se ven grandes y coloreados, las negritas usan una tipografía
  negrita real, el código va en monoespaciada, los enlaces en color, y así.
- **Vista Amigable:** el documento renderizado como una página de lectura
  (títulos, tablas, listas, citas, bloques de código con resaltado de sintaxis,
  imágenes locales, alertas de GitHub). Estilo inspirado en Obsidian: columna
  de lectura centrada, serif para el cuerpo, tema oscuro y tema claro.
- **Pestañas:** varios documentos abiertos en la misma ventana. Cada pestaña
  conserva su archivo, su modo (Editar / Vista Amigable), su estado «sin
  guardar» y su posición de scroll. Se abren con `Ctrl+O`, `Ctrl+N`, desde
  «Recientes», arrastrando archivos o por línea de comandos
  (`pergamino nota.md otro.md`); se cierran con `Ctrl+W` o con la «×» de la
  pestaña (pidiendo confirmación si hay cambios sin guardar).
- **Archivos:** abrir (diálogo nativo de Windows), guardar, guardar como,
  nuevo, arrastrar y soltar `.md` sobre la ventana, abrir desde la línea de
  comandos (`pergamino archivo.md`).
- **Cuidado del texto:** respeta el formato de fin de línea del archivo
  (CRLF de Windows o LF) y la codificación UTF-8 (incluye BOM).
- **Tema oscuro y claro** con el acento violeta de Obsidian.
- **Recientes:** lista de últimos archivos en la pantalla de bienvenida.
- **Sin cambios perdidos:** indicador «Sin guardar» por pestaña (y en el
  título de la ventana) y confirmación al cerrar una pestaña o la ventana.
- **Ícono propio:** un pergamino con el mark `#` de Markdown, embebido en el
  `.exe` (con metadatos de versión) y en el instalador.
- **Esquema lateral:** panel con la jerarquía de títulos del documento activo
  (H1–H6, cada pestaña tiene el suyo). Un clic en un título salta a esa
  sección: en Editar mueve el cursor, en Vista Amigable desplaza el documento.
  Se muestra u oculta con el botón **Esquema** de la barra o `Ctrl+Shift+O`, se
  puede redimensionar y recuerda su estado. Si el documento no tiene títulos,
  muestra un aviso en lugar de un panel vacío.
- **Exportar a HTML:** genera un único `.html` autocontenido (CSS embebido,
  imágenes locales incrustadas como `data:` URIs y resaltado de código con
  syntect) con el estilo de lectura y los colores del tema activo: títulos,
  serif, citas y alertas, tablas, listas de tareas. Se lanza con el botón
  **Exportar HTML** de la barra o `Ctrl+Shift+E` y usa el diálogo nativo
  «Guardar como» (el frontmatter YAML no se incluye).
- **Buscar y reemplazar:** barra de búsqueda (`Ctrl+F`) con contador de
  coincidencias, anterior/siguiente (`Enter` / `Shift+Enter` o `↑` / `↓`),
  opciones de **mayúsculas** (`Aa`) y **palabras completas**, y resaltado en el
  documento en ambos modos (en Editar sobre el Markdown y en Vista Amigable
  sobre el texto renderizado). Con `Ctrl+H` se añade la fila de reemplazo:
  **Reemplazar** la coincidencia actual o **Todos**; `Esc` cierra la barra y
  devuelve el foco al editor.

## ⌨️ Atajos

| Atajo | Acción |
|---|---|
| `Ctrl+O` | Abrir archivo (en una pestaña nueva) |
| `Ctrl+S` | Guardar |
| `Ctrl+Shift+S` | Guardar como |
| `Ctrl+N` | Nuevo documento (pestaña nueva) |
| `Ctrl+W` | Cerrar la pestaña activa |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Pestaña siguiente / anterior |
| `Ctrl+E` | Alternar Editar ↔ Vista Amigable (en la pestaña activa) |
| `Ctrl+Shift+O` | Mostrar u ocultar el esquema de títulos |
| `Ctrl+Shift+E` | Exportar el documento a HTML |
| `Ctrl+F` | Buscar en el documento |
| `Ctrl+H` | Buscar y reemplazar |
| `Enter` / `Shift+Enter` (en la búsqueda) | Coincidencia siguiente / anterior |
| `Esc` | Cerrar la barra de búsqueda |

## 🛠️ Cómo compilar

Requisitos:

1. **Rust** (toolchain `x86_64-pc-windows-msvc`): se instala con
   [rustup](https://rustup.rs/) o `winget install Rustlang.Rustup`.
2. **Visual Studio Build Tools** con el workload
   *Desarrollo para escritorio con C++* (aporta el linker `link.exe` y el
   Windows SDK). En Visual Studio Community, se agrega desde el
   *Visual Studio Installer*.

```powershell
# compilar en modo release
cargo build --release

# el ejecutable queda en:
#   target\release\pergamino.exe

# o directamente
cargo run --release -- docs\ejemplo.md
```

Para desarrollo:

```powershell
cargo run -- docs\ejemplo.md   # compila en debug
cargo test                     # tests (resaltador, pestañas, ícono, E/S…)
cargo clippy                   # lints

# herramientas de desarrollo incluidas en el ejecutable:
cargo run -- --export-icon assets\pergamino.ico
cargo run -- --screenshot captura.png docs\ejemplo.md   # captura la ventana a PNG
```

## 📦 Instalador

El instalador se genera con [Inno Setup 6](https://jrsoftware.org/isinfo.php)
(`winget install JRSoftware.InnoSetup`). El script compila el release y
empaqueta todo en un único `.exe`:

```powershell
pwsh scripts\build-installer.ps1            # compila + genera el instalador
pwsh scripts\build-installer.ps1 -SkipBuild # solo empaqueta el release ya compilado
# resultado: dist\Pergamino-Setup-<versión>.exe
```

La versión se lee de `Cargo.toml`, así que no hay que duplicarla en ningún
otro lado. El instalador (`installer\pergamino.iss`):

- Instala **solo para el usuario actual** en `%LOCALAPPDATA%\Programs\Pergamino`
  sin pedir administrador (si se ejecuta como administrador, el asistente
  ofrece instalar para todos los usuarios).
- Crea el acceso directo en el menú Inicio y, opcionalmente, en el escritorio.
- Opcionalmente registra Pergamino en el menú **«Abrir con»** de los archivos
  `.md` (sin cambiar la asociación predeterminada).
- Mantiene un `AppId` fijo: cada instalador nuevo **actualiza** la instalación
  anterior conservando la carpeta elegida.
- Se desinstala desde *Configuración → Aplicaciones* (los ajustes del usuario
  en `%APPDATA%\pergamino\settings.json` se conservan).

### Releases automáticas

El workflow [`.github/workflows/instalador.yml`](.github/workflows/instalador.yml)
regenera el instalador en cada push a `main` y lo deja como artefacto
descargable. Para publicar una versión nueva:

1. Subir la versión en `Cargo.toml` (por ejemplo `0.2.0`).
2. Ejecutar cualquier comando de cargo (`cargo build`) para que `Cargo.lock`
   quede al día, y hacer commit de ambos archivos.
3. Crear y empujar el tag: `git tag v0.2.0; git push origin v0.2.0`.

El workflow comprueba que el tag coincida con `Cargo.toml`, corre los tests,
genera `Pergamino-Setup-0.2.0.exe` y crea la release de GitHub con el
instalador adjunto (si la release ya existe, reemplaza el archivo). El
ejecutable lleva embebidos el ícono y los metadatos de versión, así que el
Explorador y *Propiedades del archivo* muestran la versión correcta.

## 🧱 Arquitectura

```
src/
├── main.rs       # arranque, ventana y CLI (--export-icon, --screenshot)
├── app.rs        # estado de la app, pestañas, barras, pantallas, diálogos, atajos
├── theme.rs      # paletas (oscuro/claro), estilos de egui
├── fonts.rs      # tipografías del sistema (Segoe UI, Georgia, Consolas)
├── highlight.rs  # resaltado Markdown del editor (LayoutJob por tramos)
├── editor.rs     # modo nativo (TextEdit + layouter)
├── friendly.rs   # Vista Amigable (egui_commonmark)
├── outline.rs    # esquema de títulos: extracción y anclas para saltar a cada uno
├── export.rs     # exportación a HTML autocontenido (CSS, syntect, imágenes data:)
├── search.rs     # buscar/reemplazar: coincidencias, mayúsculas, palabras completas
├── widgets.rs    # botones, segmentado, filas y logo dibujados a mano
├── icon.rs       # ícono dibujado por código (SDF) + exportación a .ico
├── file_io.rs    # lectura/escritura, BOM, CRLF, extensiones
└── settings.rs   # %APPDATA%\pergamino\settings.json (tema, recientes, esquema)

build.rs          # embebe el ícono y los metadatos de versión (winresource)

assets/
├── pergamino.ico # ícono multirresolución (16–256 px), generado por código
└── pergamino.png # vista previa de 256 px

installer/
└── pergamino.iss # instalador de Inno Setup (versión leída de Cargo.toml)

scripts/
└── build-installer.ps1  # compila el release y llama a ISCC

.github/workflows/
└── instalador.yml       # CI: artefacto en main y release en tags v*
```

**Stack:**

| Crate | Para qué |
|---|---|
| [`eframe`](https://crates.io/crates/eframe) / [`egui`](https://crates.io/crates/egui) 0.38 | Ventana (winit) y UI inmediata sobre GPU (wgpu). Renderizado directo, sin web. |
| [`egui_commonmark`](https://crates.io/crates/egui_commonmark) 0.27 | Renderizado de CommonMark + extensiones GFM (tablas, tachado, tareas, alertas), con sintect/color de código. |
| [`rfd`](https://crates.io/crates/rfd) 0.18 | Diálogos nativos de abrir/guardar de Windows. |
| `serde` + `serde_json` | Preferencias persistentes. |
| `image` (0.25) | Decodificación de imágenes locales (PNG, JPEG, GIF, WebP). |

### Decisiones de diseño

- **¿Por qué egui y no Tauri/Electron/Iced?** Tauri usa WebView2 (Chromium) y
  Electron es Chromium: descartados por requisito. egui renderiza sobre GPU sin
  motor web y ya existe un renderizador de Markdown maduro para él
  (`egui_commonmark`). Iced/Slint habrían exigido escribir el renderizador de
  Markdown desde cero.
- **Resaltado del editor:** se construye un `LayoutJob` por líneas recorriendo
  el texto con un analizador propio (frontmatter YAML, cercas de código,
  títulos ATX, citas, listas/tareas, tablas, énfasis, código en línea, enlaces
  e imágenes). El texto **nunca se transforma**: solo se le asignan formatos.
  Hay tests que verifican que las secciones cubren el texto byte a byte.
- **Tipografía:** egui no sintetiza negritas; `fonts.rs` registra familias
  propias (`pg-bold`, `pg-italic`, `pg-serif`, `pg-serif-bold`, …) apuntando a
  las variantes reales de Segoe UI, Georgia y Consolas, con vuelta atrás a las
  fuentes empaquetadas de egui si faltara algún archivo.
- **Ícono:** un pergamino con el mark de título de Markdown (`#`) sobre un
  azulejo violeta, dibujado por código con funciones de distancia (SDF) y
  supermuestreo (`icon.rs`). La misma función genera el ícono de la ventana y
  el `.ico` multirresolución que `build.rs` embebe en el ejecutable y que usa el
  instalador. Para regenerarlo después de cambiar el diseño:
  `pergamino.exe --export-icon assets\pergamino.ico`.

## 🗺️ Hoja de ruta

- [x] Esquema lateral (outline) con los títulos del documento
- [x] Pestañas con varios documentos abiertos
- [x] Buscar y reemplazar
- [x] Exportar a HTML
- [x] Ícono propio embebido en el `.exe` y metadatos de versión
- [x] Instalador (Inno Setup) y GitHub Actions que lo regeneran en cada versión

## 📄 Licencia

Por definir.
