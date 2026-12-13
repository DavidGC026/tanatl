# Avisos de seguridad de dependencias (RustSec)

## Cómo se obtuvo

- **Herramienta:** `cargo-audit`, instalado en este entorno con `cargo install cargo-audit --locked`.
- **Base de avisos:** commit `9af89d8dc6de67777f9d58b78106c8add835ea2b`, actualizada el 2026-12-11.
- **Lockfiles revisados:** los dos de `079fd07` (`crates/explorer-core/Cargo.lock` con 225 dependencias, `src-tauri/Cargo.lock` con 526).
- **Comandos:** `cargo audit --json` en cada directorio; los dos terminaron con código 0. Con `cargo tree -i` se clasificó cada dependencia como directa o transitiva.

## Resultado

- **Vulnerabilidades:** 0 en los dos lockfiles.
- **Advertencias:** 5 en el núcleo y 8 en Tauri. La cifra coincide con lo que declaró Astra en `SECURITY_REVIEW.md:13`.
- **Tipos de advertencia:** 7 avisos de crates **sin mantenimiento** (`unmaintained`) y 1 de **código no sólido** (`unsound`).
- **Ninguna es una vulnerabilidad explotable conocida.** No hay que confundir «sin mantenimiento» con «vulnerable».

| ID | Crate | Versión | Tipo | Núcleo | Tauri | Directa o transitiva | Versión corregida |
| --- | --- | --- | --- | :-: | :-: | --- | --- |
| RUSTSEC-2024-0429 (GHSA-wrw7-89jp-8q8g) | glib | 0.18.5 | **unsound** | ✔ | ✔ | Transitiva: núcleo ← `gio 0.18.4`; Tauri ← gtk/atk/cairo/webkit2gtk 0.18/2.0 | `>=0.20.0` |
| RUSTSEC-2026-0543 | chrono | 0.4.45 | unmaintained | ✔ | ✔ | **Directa** en `explorer-core`; también vía `trash 5.3.0` | Ninguna |
| RUSTSEC-2024-0370 | proc-macro-error | 1.0.4 | unmaintained | ✔ | ✔ | Transitiva, sólo en compilación (proc-macro) ← `glib-macros 0.18.5` | Ninguna |
| RUSTSEC-2026-0206 | rustybuzz | 0.20.1 | unmaintained | ✔ | ✔ | Transitiva ← `usvg 0.45.1` ← `resvg 0.45.1` (directa, característica `text`) | Ninguna (alternativa: harfrust) |
| RUSTSEC-2026-0192 | ttf-parser | 0.25.1 | unmaintained | ✔ | ✔ | Transitiva ← `fontdb 0.23` / `rustybuzz` ← `usvg` | Ninguna (alternativa: skrifa) |
| RUSTSEC-2026-0371 | zbus_names | 4.3.5 | unmaintained | | ✔ | Transitiva ← `zbus 5.19.0` ← `tauri-plugin-single-instance 2.5.5` | Se integró en `zbus 6` |
| RUSTSEC-2026-0370 | zvariant | 5.15.1 | unmaintained | | ✔ | Ídem | Se integró en `zbus 6` |
| RUSTSEC-2026-0372 | zvariant_derive | 5.15.1 | unmaintained | | ✔ | Ídem (proc-macro) | Se integró en `zbus 6` |

## GLib · RUSTSEC-2024-0429 (atención especial)

### Qué dice el aviso

- `VariantStrIter::impl_get` pasaba `&p` en vez de `&mut p` como argumento de salida a `g_variant_get_child`, que es variádica.
- Con compiladores recientes la escritura se descarta y luego `CStr::from_ptr(NULL)` provoca un desreferenciado nulo, es decir, un cierre de la aplicación.
- Funciones afectadas en `>=0.15.0,<0.20.0`: `VariantStrIter::{next, nth, last, next_back, nth_back}`.
- Sólo se llega a ellas a través de `Variant::array_iter_str()`.

### Alcance real en Tanatl

- `grep` de `array_iter_str` y `VariantStrIter` en `crates/` y `src-tauri/src`: **0 resultados**.
- El mismo `grep` sobre `~/.cargo/registry/src`: **sólo aparece dentro de `glib-0.18.5`** (`variant.rs`, `variant_iter.rs`, `lib.rs`). Ese registro contiene todas las dependencias de los dos lockfiles, porque compilé el núcleo y RC1 completo en este entorno. Ninguna dependencia del árbol llama a la API afectada.
- Tanatl sí usa GVariant (`network_servers.rs`, `wallet_ready`: `child_value(0).n_children()`), pero sin iteradores de cadenas.
- **Conclusión:** el aviso existe, pero hoy no se alcanza en Tanatl. El impacto teórico, si alguien llegara a usar la API, sería un cierre por puntero nulo, no una ejecución de código.

### Corrección

- No se puede actualizar a glib ≥ 0.20 de forma aislada. Tauri 2 en Linux depende de gtk-rs 0.18 (GTK 3, `webkit2gtk 2.0`), y glib 0.20 pertenece a otra generación de gtk-rs. Exigiría que Tauri/wry migren de pila; esta auditoría no propone esa migración.

### Mitigaciones recomendadas

1. Prohibir el método en el proyecto con `clippy.toml` → `disallowed-methods = ["glib::Variant::array_iter_str"]` en los dos crates, para que nadie lo introduzca.
2. Mantener el aviso visible, sin `ignore` en `audit.toml`. Revisarlo cuando Tauri publique una versión con gtk-rs ≥ 0.20, o cuando se publique un 0.18.x con el arreglo portado (no existe en la base consultada).

## Los demás avisos

| Crate | Uso real | Exposición | Acción recomendada |
| --- | --- | --- | --- |
| chrono | Fechas en `storage`, `trash` y otros | Baja: no hay vulnerabilidad conocida; el riesgo es que no lleguen arreglos futuros | Seguimiento. Migrar a `jiff`/`time` sólo con un motivo; `trash` seguiría trayéndolo |
| proc-macro-error | Macros de `glib-macros` durante la compilación | Nula en ejecución | Ninguna; desaparece al migrar la pila gtk-rs |
| rustybuzz / ttf-parser | Texto en SVG con `resvg` (miniaturas y vista previa) | Baja: lee las fuentes del sistema que carga `fontdb`, no datos del SVG. El SVG ya tiene límites (`media/`, AGENTS 0.2.0) | Seguimiento. Si se quiere reducir superficie, valorar quitar la característica `text`, con pérdida de texto en miniaturas |
| zbus_names / zvariant / zvariant_derive | D-Bus de `tauri-plugin-single-instance` (instancias de la misma sesión) | Baja: el mismo usuario y bus de sesión | Esperar a un `tauri-plugin-single-instance` con zbus 6 |

## Dependencias del sistema (fuera de RustSec)

`cargo audit` no cubre las bibliotecas nativas que más superficie exponen a datos no confiables:

- **libarchive 13:** extracción integrada.
- **WebKitGTK 4.1, GStreamer, Poppler y FFmpeg:** vista previa y conversión.

Su parcheo depende de la distribución. AUD-04 explica por qué el trabajador de libarchive no aporta contención de seguridad. `npm audit --audit-level=high` no forma parte de esta verificación; Astra declaró 0 resultados y yo no lo repetí.

## CI

El trabajo `rustsec` (`.github/workflows/ci.yml:110-123`) sólo corre con `workflow_dispatch` y no usa `--deny warnings` (AUD-07). Lo recomendado:
- `cargo audit` en cada push.
- Opcionalmente `--deny unsound`, con excepción documentada sólo para RUSTSEC-2024-0429 mientras Tauri no cambie de pila.
