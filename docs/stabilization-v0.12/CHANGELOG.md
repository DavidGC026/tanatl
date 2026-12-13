# Cambios en preparación para 0.12

## Cuarta fase, candidata local 0.12.0-rc.2

- SSHFS antiguo o desconocido abre en modo de sólo lectura. Los montajes nuevos se identifican individualmente para cancelar aperturas revocadas. GVfs espera la publicación de la carpeta local.
- Los secretos se sustituyen por generaciones. La recuperación conserva las referencias activas y reintenta la limpieza desde Red.
- La extracción integrada necesita aislamiento efectivo y restaura los modos ordinarios compatibles. Se protege el desmontaje durante tareas de herramientas.
- El empaquetado coteja los manifiestos, la identidad incrustada y los hashes. Véanse [hallazgos](RC2_AUDIT_RESOLUTION.md), [validación](RC2_VALIDATION.md) y [procedencia](BUILD_PROVENANCE.md).

## Segunda fase, candidata local 0.12.0-rc.1

- La eliminación de equipos usa una intención persistente y una generación para descartar respuestas anteriores. Se corrigió la correspondencia de montajes NFS en GVfs.
- El sondeo de vídeo tiene presupuesto y estado terminal. Las reglas aplazadas por recursos muestran su motivo y vuelven a intentarlo.
- La extracción integrada se controla desde un proceso padre y aplica los límites al contenido real. La vista Detalles reutiliza las filas visibles.
- Se añadieron mediciones nativas y recetas locales de empaquetado. Las pruebas y limitaciones figuran en [la evaluación de RC1](RC1_VALIDATION.md).

## Primera fase

Cambios locales desde 269df56. La versión publicada permanece en 0.11.0.

- Red distingue eliminar, desconectar, olvidar contraseña, quitar un reciente y desanclar. Se separan perfiles de montajes y se sincronizan las ventanas. Se avisa si el llavero no confirma la limpieza. Véase [Red](NETWORK_CONNECTIONS_FIX.md).
- Papelera comprueba la identidad de cada elemento y protege entradas inaccesibles. Deshacer revalida la selección. El índice vuelve a revisar carpetas con marcas de tiempo recientes.
- Las reglas automáticas sin cambios conservan observadores y eventos pendientes. La prueba nativa separa la admisión por memoria de la recepción de eventos.
- El extractor sin Ark usa libarchive, limita la salida y se puede cancelar desde Tareas. La creación de archivos sigue usando Ark.
- Se agrupan lecturas de listados grandes en SSD y NVMe y se evitan redibujos de red sin cambios. [Resultados](PERFORMANCE_REPORT.md).
- Se actualizaron dependencias afectadas por avisos de RustSec. Se archivó la referencia de Electron y se amplió la CI manual. Véanse [Seguridad](SECURITY_REVIEW.md) y [Pruebas](REGRESSION_TESTS.md).
