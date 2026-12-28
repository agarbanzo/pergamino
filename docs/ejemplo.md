---
title: Ejemplo de Pergamino
autor: agarbanzo
tags: [markdown, demo, rust]
---

# Pergamino 📜

Bienvenido al documento de ejemplo. Está pensado para probar los dos modos de la
aplicación: **Editar** (los *marks* a la vista) y **Vista Amigable** (el documento
renderizado). Presioná `Ctrl+E` para alternar entre ambos.

> [!TIP]
> Arrastrá cualquier archivo `.md` sobre la ventana para abrirlo, o usá `Ctrl+O`.

## Qué tiene que saber un Markdown

Markdown es texto plano con marcas. Algunas de las más usadas:

- **Negrita** con `**dobles asteriscos**`
- *Cursiva* con `*un asterisco*`
- ~~Tachado~~ con `~~dos tildes~~`
- `código en línea` con comillas invertidas
- [Un enlace](https://commonmark.org/help/) con `[texto](url)`

### Listas ordenadas

1. Abrí el archivo.
2. Leelo en la Vista Amigable.
3. Editalo en modo nativo.
4. Guardá con `Ctrl+S`.

### Lista de tareas

- [x] Abrir un archivo Markdown
- [x] Verlo renderizado
- [ ] Escribir mi próximo documento
- [ ] Compartirlo

## Tablas

| Atajo | Acción | Notas |
|:------|:-------|:------|
| `Ctrl+O` | Abrir archivo | Diálogo nativo de Windows |
| `Ctrl+S` | Guardar | Mantiene el formato de saltos de línea |
| `Ctrl+Shift+S` | Guardar como | Pide ruta nueva |
| `Ctrl+N` | Nuevo documento | — |
| `Ctrl+E` | Cambiar de vista | Editar ↔ Vista Amigable |

## Código

Un bloque de código con resaltado de sintaxis en la Vista Amigable:

```rust
use std::fs;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let contenido = fs::read_to_string("nota.md")?;
    println!("El archivo tiene {} líneas", contenido.lines().count());
    Ok(())
}
```

Y un poco de JavaScript para variar:

```javascript
const saludo = (nombre) => `Hola, ${nombre} 👋`;
console.log(saludo("Pergamino"));
```

## Citas y anidados

> «Escribir es la mejor forma de pensar dos veces.»
>
> > — Alguien, en algún lugar

## Separadores

---

## Caracteres especiales

Acentos, ñ, diéresis y emoji: canción, pingüino, currículum, 🚀, 日本語.

La palabra *_énfasis combinado_* y el código `let x = a * b * c;` van bien.
También hay enlaces automáticos como <https://github.com/agarbanzo> y
correos como <hola@ejemplo.com>.

---

*Fin del ejemplo. ¡Ahora te toca escribir a vos!*
