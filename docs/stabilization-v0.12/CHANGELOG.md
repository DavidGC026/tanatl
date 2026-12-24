# Cambios en preparación para 0.12 y 0.13

## Candidata 0.13.0-rc.1 (2026-12-24)

- **Terminal persistente:** la terminal local y las de SSH corren dentro de `tmux` cuando está instalado. Vuelven al reabrir Tanatl y se comparten con el celular.
- **Conectar celular:** código QR de un solo uso, confirmación con un número en los dos equipos, llave propia por celular y lista para quitar accesos.
- **Compartir el escritorio:** servicio de usuario `tanatl-escritorio.service` con `wayvnc` en un socket privado. `tanatl --desktop-link` lo une a la conexión SSH.
- Dependencia nueva: `qrcodegen`. El paquete de Arch requiere `tmux` y `wayvnc`; el de Debian requiere `tmux` y recomienda `wayvnc`.

## Integración, candidata 0.12.0-rc.3 (2026-12-15)

Une a `main` el trabajo paralelo de la rama `fix/auditoria-consolidacion` (base `da1078d`): la consolidación 0.11.0 (`812235f`, `976f3ea`) y las correcciones de la auditoría independiente H1–H20 ([informe](../informe-correcciones-0.12.0-rc.1.md)). También incorpora las auditorías independientes de RC1 y RC2 (`auditoria-rc1/`, `auditoria-rc2/`).

- H10 en la interfaz nueva: la barra de comandos, los menús, la barra lateral, «Este equipo» y los menús contextuales usan acciones delegadas (`data-on-*`). Las entradas de menú nombran una acción de `menuActions` y llevan sus argumentos como datos. La CSP vuelve a `script-src-attr 'none'`, y `check-delegation.mjs` también comprueba que cada acción de menú exista.
- H5 con la cola de `main`: las esperas de red (`Kind::Network`) no ocupan CPU ni almacenamiento, tampoco en la reserva de las reglas automáticas.
- CI: `ci.yml` exige Poppler (`TANATL_REQUIRE_TOOLS`) y publica las pruebas omitidas. `verify.yml` se retiró porque duplicaba los trabajos y le faltaban las dependencias actuales.
- Verificado en IdeapadS81: núcleo con 304 pruebas aprobadas (14 ignoradas, 2 omitidas por falta de LibreOffice), Tauri con 12, `check-frontend`, smoke nativo con 229 comprobaciones y `smoke-network`.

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
