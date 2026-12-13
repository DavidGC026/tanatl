# Auditoría de estabilización

Base exacta de main al comenzar, `269df5639dfe4c90c6da6f9f7c2f8efa18811533`. Rama local `astra/stabilization-v0.12`. Se conservó la interfaz de Claude ya incorporada en esa revisión. La referencia inicial fue 230 pruebas del núcleo, 9 omitidas, 8 de Tauri, validación web y compilación de depuración correctas. El [plan](IMPLEMENTATION_PLAN.md) se registró antes de modificar el código.

| Prioridad | Hallazgo y medida | Evidencia |
| --- | --- | --- |
| P0 red | La detección y el registro persistente se mezclaban. Se separaron, con eliminación por cuenta y recarga entre ventanas. | [Flujos y límites](NETWORK_CONNECTIONS_FIX.md) |
| P0 archivos | Una ruta reutilizada de papelera podía representar un elemento distinto del confirmado. Se valida identidad de ficha y contenido y se vuelven a revisar lotes de deshacer. | `actions.rs`, `history.rs`, pruebas de papelera y deshacer |
| P1 automatización e índice | Se reprodujeron aplazamientos y lecturas antiguas. Se conservaron los observadores vigentes y se revalidan marcas recientes de directorios. | [Causas](ROOT_CAUSE_ANALYSIS.md) |
| P1 comprimidos | Se sustituyó la extracción externa alternativa por lectura controlada, con límites y publicación sin reemplazo. | [Seguridad](SECURITY_REVIEW.md) |
| P1 recursos | Disminuyó el número de páginas IPC simuladas. La memoria nativa sigue lejos de la meta. | [Mediciones](PERFORMANCE_REPORT.md) |
| P2 y P3 | Se aisló Electron, actualizaron bloqueos de Rust y ampliaron comprobaciones. La validación de escritorio sigue incompleta. | [Arquitectura](ARCHITECTURE_REVIEW.md), [UX](UX_AUDIT.md) |

## Integridad de archivos

Se revisaron captura y verificación de origen y destino, publicación y retiro del original en `file_operations.rs`, reanudación y diario en `partial_copy.rs` y `transfers.rs`, colisiones y restauración en `history.rs` y `actions.rs`. No se redujeron las comprobaciones de metadatos, contenido o destino para acelerar copias.

Las pruebas del núcleo cubren cambio del origen, temporal alterado, cancelación previa a publicación, enlaces simbólicos, enlaces duros seleccionados, conflicto modificado, recuperación tras salida del proceso y movimiento entre volúmenes. En otro espacio de montajes se confirmó el rechazo tras sustituir el montaje con bind. La papelera rechaza una selección que ya no coincide y conserva entradas inaccesibles con aviso. La identidad de la ficha incluye ruta, dispositivo, inodo, ctime y longitud de ficha y objeto. No equivale a una huella del árbol completo.

Quedan límites entre comprobación y operación final de las API de papelera y ante cortes físicos durante sincronización. No se verificaron pérdida real de red en un NAS, volúmenes desconectados físicamente, conservación de ACL entre sistemas heterogéneos ni recuperación tras corte de energía. La suite verde de operaciones locales no demuestra esos escenarios.
