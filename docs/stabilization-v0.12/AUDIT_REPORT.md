# Auditoría de estabilización

Base exacta de main al comenzar, `269df5639dfe4c90c6da6f9f7c2f8efa18811533`. Rama local `astra/stabilization-v0.12`. Se conservó la interfaz de Claude ya incorporada en esa revisión. La referencia inicial fue 230 pruebas del núcleo, 9 omitidas, 8 de Tauri, validación web y compilación de depuración correctas. El [plan](IMPLEMENTATION_PLAN.md) se registró antes de modificar el código.

**Actualización de la fase 4.** La base anterior corresponde al inicio de la primera fase. Tras el envío autorizado, `git ls-remote origin refs/heads/main` devolvió `079fd071b69b20801255041473d8cc36ac333d5c` el 13 de diciembre de 2026. Esa revisión contiene la primera candidata y sus informes. [Resolución de la auditoría independiente](RC2_AUDIT_RESOLUTION.md).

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

## Revisión independiente de los 18 cambios hasta e713ce1

Se revisó el intervalo `269df56..e713ce1` antes de intervenir en la rama local. Los resultados de aquella fase son referencia histórica. La [validación actual](RC1_VALIDATION.md) distingue comprobaciones completas de escenarios que todavía requieren equipo físico.

| Cambios revisados | Hallazgo y decisión |
| --- | --- |
| 77623f3, be18c33, e713ce1 | Mantener la medición original. Separar pruebas con transporte simulado y de escritorio. Corregir las conclusiones pendientes de red y vídeo. |
| 1cf10be, 1a23cd1, 3221b52 | La separación de perfiles y montajes es correcta. Una compensación de dos escrituras no resiste la muerte del proceso. Conservar la separación e incorporar intención y generación. |
| bccc177, d9b8aab, 558d281 | Las pruebas de fallo previo y segunda ventana no alcanzaban una cuenta SSHFS realmente eliminada. Se amplió la prueba y se añadieron procesos interrumpidos, dos cuentas y archivos abiertos. |
| ea81274, 36eb064, 17e6593 | Conservar las comprobaciones de identidad y marcas de tiempo. Se volvieron a probar la papelera, la recuperación, los índices y la sustitución de montajes. No se aceleró la copia omitiendo verificaciones. |
| 791a1b9 | El ensayo con una muestra fija aislaba notify. No demostraba recuperación en producción y cada nuevo evento podía aplazar el disparo anterior. Se verificó presión real además de la política determinista. |
| 8a5880e | La cuota por bytes ya se descontaba en el bucle real. Faltaban carpetas implícitas, interrupción durante una llamada nativa y defensa frente al reemplazo del directorio temporal. |
| 21bc149, f37cf00 | Mantener la paginación adaptativa. Los repintados de Detalles sustituían filas e iconos completos incluso en documentos sin miniaturas. Se comprobó la reutilización en el DOM. |
| 92d25d4, 87b677e | Conservar los bloqueos de dependencias. Se repitieron las puertas de calidad localmente. El aviso de GLib sigue requiriendo seguimiento y esta fase no ejecutó GitHub Actions. |
