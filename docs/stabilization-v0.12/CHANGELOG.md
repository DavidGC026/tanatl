# Cambios en preparación para 0.12

Cambios locales desde 269df56. La versión publicada permanece en 0.11.0.

- Red distingue eliminar, desconectar, olvidar contraseña, quitar un reciente y desanclar. Se separan perfiles de montajes y se sincronizan las ventanas. Se avisa si el llavero no confirma la limpieza. Véase [Red](NETWORK_CONNECTIONS_FIX.md).
- Papelera comprueba la identidad de cada elemento y protege entradas inaccesibles. Deshacer revalida la selección. El índice vuelve a revisar carpetas con marcas de tiempo recientes.
- Las reglas automáticas sin cambios conservan observadores y eventos pendientes. La prueba nativa separa la admisión por memoria de la recepción de eventos.
- El extractor sin Ark usa libarchive, limita la salida y se puede cancelar desde Tareas. La creación de archivos sigue usando Ark.
- Se agrupan lecturas de listados grandes en SSD y NVMe y se evitan redibujos de red sin cambios. [Resultados](PERFORMANCE_REPORT.md).
- Se actualizaron dependencias afectadas por avisos de RustSec. Se archivó la referencia de Electron y se amplió la CI manual. Véanse [Seguridad](SECURITY_REVIEW.md) y [Pruebas](REGRESSION_TESTS.md).
