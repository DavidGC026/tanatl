# Matriz de regresión

Fecha de la sesión, 13 de diciembre de 2026. Debian 13 x86-64, Node 24, Cargo 1.100.1 y WebKitGTK 2.52.6. El anfitrión usa overlay y carece de parte de procfs. Se compilaron binarios en el anfitrión y se ejecutaron los tests Rust con un runner User-Mode Linux de 2 GiB y tmpfs, sin acceso al NAS. En esta máquina se seleccionó con `CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER=/workspace/runner.sh`. Es un auxiliar de este entorno, no una dependencia del proyecto.

| Comprobación | Base 269df56 | Rama |
| --- | --- | --- |
| `npm test` | 230 aprobadas, 9 omitidas y frontend correcto | 237 aprobadas, 9 omitidas y frontend correcto |
| `cargo test --locked --manifest-path src-tauri/Cargo.toml` | 8 aprobadas | 9 aprobadas |
| `cargo fmt --check`, `cargo check --locked`, `cargo clippy --locked --all-targets -- -D warnings` | Sin serie comparativa | Correctos en ambos directorios Rust |
| `npm run build:debug` | Correcto | Correcto |
| `npm run build` | Sin serie comparativa | Correcto, binario sin paquete |
| `python3 -B scripts/smoke-network.py` | No existía | Correcto dos veces con Tauri, WebKitGTK y Xvfb |
| `npm run test:smoke` | Sin referencia completa en este invitado | No superado, límite de 90 s |

En una ejecución de diagnóstico con más margen para observar el proceso, se registraron 165 comprobaciones antes de agotar la espera del sondeo del codificador de vídeo. Se mantuvo el timeout original del proyecto. El invitado sin dispositivos físicos emitió advertencias GIO, PipeWire y ALSA. No está probada la causa del fallo gráfico. Hubo fallos intermedios en índice y una espera en la automatización de música, descritos en [Causas](ROOT_CAUSE_ANALYSIS.md).

## Casos de red

| Escenario | Nivel y resultado |
| --- | --- |
| SMB, SSHFS, duplicados, otro usuario, dominio y puerto, reapertura, edición obsoleta | Rust con persistencia temporal en `network_servers.rs`, aprobado. El servidor offline.invalid no se contacta. |
| SFTP, NFS y WebDAV TLS | Rust en `connections.rs`, eliminación de duplicados y rechazo de edición retirada, aprobado. Solo datos de perfil. |
| Con y sin contraseña, olvido, llavero inaccesible | Contraseña de sesión y ausencia de secretos en JSON verificadas. Error de limpieza inyectado, aviso y eliminación aprobados. Pendiente distinguir servicio bloqueado, ausente y credencial ausente con Secret Service real. |
| Inicio automático y contraseña | Configuración de autostart y ausencia de perfiles al volver a iniciar, aprobadas. Sin inicio gráfico de sesión real. |
| Fallos de configuración | JSON inválido y directorio 0500 bajo usuario sin privilegios, aprobados. Se conservan los perfiles. |
| Cancelación, dos ventanas y reinicio | Prueba nativa con perfiles sin montar, IPC real, sesión final y reapertura. Prueba adicional de menú contextual en Chromium y transporte simulado. Aprobadas. |
| Montaje detectado, desconexión, trabajo activo | Instantáneas simuladas en `check-network-management.mjs`, cola real en `transfers.rs` y prueba de detección sin guardado en `check-frontend.mjs`. Falta una transferencia remota durante la eliminación. |
| Reconexión durante eliminación | Se reproducen respuestas y escrituras obsoletas. Queda la carrera con un proceso real de montaje bloqueado en la red. |

## Integraciones especiales

Cuatro de las nueve omitidas se ejecutaron aparte y pasaron también con el bloqueo de dependencias actualizado.

- `replacing_mount_with_bind_of_same_directory_requires_review` dentro de un espacio de montajes privado.
- `pdf_text_is_read_in_the_isolated_reader` con Poppler y bubblewrap.
- `semantic_models_never_share_vectors_and_removal_erases_processed_data` con el servidor simulado de `scripts/test-local-embeddings.py` en loopback.
- `bisync_with_disposable_webdav_account` con rclone y un servidor WebDAV local desechable. Es sincronización, no la prueba de montaje de escritorio.

Faltan dos casos de acceso a la nube por navegador, descubrimiento SMB, autenticación y montaje Samba y la integración SSHFS. No ejecutar con cuentas o rutas personales.

## Repetición

Usar los comandos de [TESTING.md](../../TESTING.md). Para la comprobación gráfica específica después de compilar en depuración se usó un invitado nuevo de 4 GiB con D-Bus y Xvfb. Las pruebas Python con Playwright requieren Chromium y son opcionales para el desarrollo.

```sh
dbus-run-session -- xvfb-run -a -s "-screen 0 1440x960x24" python3 -B scripts/smoke-network.py
python3 -B scripts/test-network-windows.py
node scripts/check-assets.mjs
cargo test --locked --manifest-path src-tauri/Cargo.toml automation_watch
```

La CI de `.github/workflows/ci.yml` conserva validación de frontend, formato, Clippy y pruebas por crate. La ejecución manual añade RustSec, smoke de red, smoke general, compilación optimizada y un artefacto de siete días condicionado al éxito. El flujo remoto no se ejecutó.
