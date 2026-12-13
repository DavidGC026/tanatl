# Seguridad

## Dependencias

`cargo-audit 0.23.0` consultó 1.641 avisos de RustSec. Se inspeccionaron ambos Cargo.lock. Antes había cuatro coincidencias de vulnerabilidad en el núcleo y cinco en la aplicación. Tras 87b677e ambas ejecuciones devolvieron 0. Son coincidencias de versiones, sin demostrar explotación en Tanatl.

| Paquete | Cambio | Avisos |
| --- | --- | --- |
| serde_json | 1.0.154 → 1.0.157 | RUSTSEC-2026-0649, 0650, 0659. Validación JSON, recursión y mensajes de error |
| url | 2.5.8 → 2.5.9 | RUSTSEC-2026-0592. Recursión en orígenes blob anidados |
| cookie | 0.18.2 → 0.18.4 | RUSTSEC-2026-0594. Repetición de nonces tras fork |

También se sustituyeron versiones retiradas de serde y pin-project-lite. Quedan **cinco advertencias en el núcleo y ocho en Tauri**. GLib 0.18.5 tiene el aviso RUSTSEC-2024-0429 de seguridad de memoria en VariantStrIter. Actualizar a 0.20 necesita coordinar GIO y GTK con Tauri. chrono, proc-macro-error, rustybuzz y ttf-parser figuran sin mantenimiento, al igual que zbus_names, zvariant y zvariant_derive en Tauri. `npm audit --audit-level=high` informó cero vulnerabilidades. Estas comprobaciones no cubren las bibliotecas del sistema.

## Controles observados y riesgos

- `src-tauri/tauri.conf.json` restringe scripts al origen local, conexión a IPC y multimedia a loopback. Permite manejadores y estilos de atributo inline. `capabilities/desktop.json` limita ventanas por etiqueta y conserva destroy. El despacho genérico `backend_call` requiere seguir revisando cada método. Las pruebas de nombres hostiles y rutas de configuración pasaron.
- `storage.rs` rechaza enlaces en archivos de configuración y usa temporal, sincronización y sustitución. La lista heredada se reduce a metadatos permitidos. `network_servers.rs` pasa la contraseña por stdin y silencia stderr del llavero. El borrado con límite de 15 s usa `local_command.rs`. Guardado y consulta aún pueden bloquear esperando el servicio. Una contraseña ya entregada al sistema no se revoca desde Tanatl.
- `sshfs.rs` y `network_keys.rs` mantienen verificación de huella y selección de identidad. No se modifican llaves compartidas al borrar perfiles. `cloud/auth.rs` exige HTTPS salvo loopback y comprueba origen. Queda por probar rechazo real de certificados, huella cambiada y llavero de escritorio.
- `git.rs` usa argumentos independientes, protocolos HTTPS/SSH, rutas literales y límites en `local_command.rs`. Se mantienen riesgos de configuración de repositorios y ejecutables externos. Las acciones personalizadas requieren revisar la confianza en el programa elegido. La autorización de automatizaciones está ligada a la revisión de regla en `automation/triggers.rs`.
- PDF con Poppler aislado y servicio de embeddings en loopback pasaron pruebas controladas. Se ejecutaron pruebas de SVG, vídeo, imágenes dañadas y cancelación. Esto no constituye una auditoría de los decodificadores ni de un modelo Ollama real.
- El extractor sin Ark limita el lote a 50.000 entradas, 8 GiB y 600 s, con 32 MiB de reserva, bloques de 128 KiB, 64 componentes y 4.096 bytes por ruta. Rechaza rutas absolutas, ascensos, enlaces y objetos especiales. Abre cada componente desde un directorio privado con NOFOLLOW, crea archivos exclusivos y publica sin reemplazo. Las pruebas en `actions.rs` y `actions/extract.rs` cubren colisiones, enlaces, cuota, cancelación, tiempo y errores. El tiempo de la vía integrada se controla ahora desde el padre y desde el lector. Ark mantiene su propio comportamiento.

## Segunda auditoría

Se consultaron 1.641 avisos con `cargo audit` en cada crate y se repitió `npm audit --audit-level=high`. Los tres comandos terminaron con código 0. Se mantienen los cinco y ocho avisos de RustSec descritos arriba. `cargo tree -i glib` sitúa el enlace GLib 0.18 en la pila de GTK 3 de Tauri. La búsqueda de llamadas a `array_iter_str` en las fuentes de Tanatl y el registro Cargo disponible solo encontró ejemplos y pruebas del propio glib. Esto reduce la exposición observada, sin descartar el problema de la dependencia. Se requiere una actualización compatible de la pila o un parche mantenido. No se añadieron excepciones a la auditoría.

El mensaje de ejecución `g_unix_is_system_device_path` también apareció al ejecutar `gio mount -l` sin Tanatl en la VM. El montaje raíz de hostfs exponía un nombre de dispositivo vacío en `/proc/self/mountinfo`. Es una observación distinta del aviso RustSec sobre iteradores. No se ocultó la salida de GLib.

El lector de `actions/extract/worker.rs` limita su espacio de direcciones a 1.536 MiB o al límite previo si fuera menor. El presupuesto compartido descuenta tanto cabeceras como nodos creados, incluidas las carpetas implícitas. Los datos se comprueban antes de escribir cada bloque y se contrasta la longitud real cuando la declarada está disponible. Si el hijo no devuelve contabilidad válida se agota el presupuesto restante. La cancelación o el vencimiento terminan el grupo mediante `local_command.rs`. Una espera ininterrumpible en el kernel, abrir el archivo, sincronizar o limpiar un volumen averiado todavía pueden alargar la devolución al usuario. La reserva se comprueba contra el espacio libre y no es una reserva exclusiva del volumen.

El ensayo `streaming_limits_and_faults_never_publish_a_prefix` inyecta falta de cuota, cancelación, vencimiento y error 28 tras el primer bloque de una entrada de 400.000 bytes. Verifica que el original siga intacto y no quede salida parcial. `actions/staging.rs` comprueba identidad antes de retirar el árbol privado. Se probaron sustituciones del temporal exterior e interior. Tras terminar abruptamente el proceso padre puede quedar un temporal no publicado. No se barren por nombre carpetas de otras ejecuciones. La atomicidad es por archivo comprimido y no deshace archivos anteriores del lote ya publicados.

### Validación del lector de producción

Se ejecutó el ELF optimizado con el argumento interno de `actions/extract/worker.rs` en una carpeta de ensayo vacía bajo tmpfs. Un ZIP con dos entradas y 600.000 bytes produjo los dos contenidos exactos. En ejecuciones independientes el hijo informó error con presupuesto de 500.000 bytes, dos nodos o una entrada, y rechazó una segunda ruta con ascenso. La prueba directa evalúa el lector. La limpieza y publicación corresponden al padre. No se infiere que la librería esté aislada de todas las llamadas del sistema.
