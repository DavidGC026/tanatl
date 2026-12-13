# Matriz de regresión

## Fase 4

Los resultados por revisión están en [validación de RC2](RC2_VALIDATION.md). La [matriz de auditoría](RC2_AUDIT_RESOLUTION.md) identifica los ensayos de regresión por hallazgo. Para comprobar los casos nuevos de forma independiente, desde `crates/explorer-core` ejecutar los filtros con `cargo test --locked --lib`. Las pruebas de servidores y de llavero requieren los servicios desechables especificados en el código.

```sh
cargo test --locked --lib safe_modes_zip_tar_and_compressed_tar
cargo test --locked --lib secrets::tests
cargo test --locked --lib mount_activity::tests
cargo test --locked --lib gvfs_publication_can_arrive_late_or_be_cancelled
cargo test --locked --lib automation_only_uses_a_slot_left_after_all_interactive_waiters
cargo test --locked --lib sandbox_denies -- --ignored --nocapture
```

## Segunda fase desde e713ce1

| Ejecución | Resultado |
| --- | --- |
| `npm test` | Pasaron los verificadores del frontend y 247 pruebas del núcleo. Se omitieron 12 integraciones por defecto. |
| `cargo test --locked --manifest-path src-tauri/Cargo.toml` | 11 aprobadas y una de presión omitida por defecto. |
| `cargo fmt --check`, `cargo check --locked`, `cargo clippy --locked --all-targets -- -D warnings` | Aprobados en ambos crates. |
| 9 de los 12 casos especiales del núcleo | Aprobados en ejecuciones separadas en invitados desechables. Quedan descubrimiento SMB de red local y dos autorizaciones OAuth de Google. |
| Caso especial de Tauri | Dos reglas aplazadas durante presión real y completadas al liberarla en 95,20 s. Ver [la causa y las condiciones](ROOT_CAUSE_ANALYSIS.md). |
| Compilaciones debug y release | Aprobadas en x86-64. Ver [distribución](RELEASE_CHECKLIST.md). |
| Interfaz nativa | [Ejecuciones de WebKitGTK y FFmpeg](NATIVE_SMOKE_REPORT.md). |

### Cómo repetir las integraciones

Usar una máquina desechable, usuario de pruebas, secretos sintéticos y un bus D-Bus aislado. Enumerar las pruebas especiales con `cargo test --locked --manifest-path crates/explorer-core/Cargo.toml -- --ignored --list` y pasar un solo filtro antes de `-- --ignored --nocapture`. Los prerrequisitos de red se describen en [la matriz de conexiones](NETWORK_CONNECTIONS_FIX.md) y [la prueba de recuperación](NETWORK_CRASH_RECOVERY.md). Se ejecutaron SMB, SSHFS, el caso parametrizado GVfs y los dos casos de recuperación. Los cuatro casos restantes fueron el cambio de montaje bind en espacio de nombres privado, Poppler, embeddings simulados en loopback y bisync sobre el servidor WebDAV local de rclone. La autorización y la denegación OAuth quedaron fuera de estos ensayos.

Para repetir `concurrent_rules_resume_once_after_pressure` seleccionar el manifiesto de Tauri y una VM de 1.536 MiB. Reservar 600 MiB en tmpfs y ocupar una CPU. Indicar con `TANATL_QA_PRESSURE_SIGNAL` una ruta temporal inicialmente inexistente. Liberar ambas cargas al aparecer la señal. La prueba usa recursos del kernel. El ensayo de 768 MiB comprobó la espera y desactivación sin liberación de carga. Las pruebas deterministas también cubren cambios de reglas y temporizadores en `src-tauri/src/automation_watch.rs`.

## Histórico de fase 1 hasta e713ce1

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

## Repetición en a66260d

Con los manifiestos de RC1 se repitieron `npm test` (247 pruebas del núcleo en 77,34 s y frontend), las 11 pruebas ordinarias de Tauri en 11,65 s, `node scripts/check-assets.mjs` (26 SVG), los controles de los dos crates, las auditorías, los cuatro casos especiales de bind, PDF, embeddings y WebDAV y la prueba nativa de dos ventanas con reapertura. La variante de 277 comprobaciones con servidores se ejecutó sobre el código de 752608f antes del cambio de versión. El [informe nativo](NATIVE_SMOKE_REPORT.md) detalla los intentos y condiciones de cada serie.
