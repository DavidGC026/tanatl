# Matriz de resolución de hallazgos de RC1 en RC2

Base `079fd07` → punta `d418228` (compilación `8263a3b`).

Clasificaciones usadas:
- **Resuelto y comprobado**
- **Resuelto parcialmente**
- **No resuelto**
- **No verificable en el entorno disponible**

Columnas de evidencia:
- «Ejecutado»: lo que corrió el auditor.
- «Revisado»: sólo lectura de código o informes.
- «CI»: logs de GitHub Actions observados, no ejecutados por el auditor.

| ID | Sev. RC1 | Hallazgo | Commits | Clasificación | Evidencia | Pendiente físico |
| --- | --- | --- | --- | --- | --- | --- |
| AUD-01 | P1 | SSHFS < 3.7.7 devuelve EINVAL al publicar con `RENAME_NOREPLACE` | `1666585`, `b3d4ddd` | **Resuelto y comprobado** (vía de cliente antiguo) | Ejecutado: `isolated_sshfs_trust_auth_enumeration_and_roundtrip` con SSHFS 3.7.3 real y `TANATL_TEST_OLD_SSHFS=1`; montaje `ro`; `moveTo` rechazado con el origen intacto. Revisado: `sshfs/compat.rs:6-53`, `sshfs.rs:497-500`. La publicación sigue exigiendo NOREPLACE aunque la versión declarada mienta. | Escritura real con SSHFS ≥3.7.7 contra el NAS de David (no ejecutable aquí) |
| AUD-02 | P2 (Astra: P1) | Extracción dejaba modos 0600/0700 | `38cb37e` | **Resuelto y comprobado** | Ejecutado: arnés con trabajador real. umask 022 → 755/644/444, directorios 755, setuid eliminado. umask 077 → 700/600/400. `safe_modes_zip_tar_and_compressed_tar` aprobada. | ACL predeterminadas y mapeo de NAS/SMB |
| AUD-03 | P2 | Montaje tras la eliminación del perfil | `b3d4ddd`, `8263a3b` | **Resuelto parcialmente** | Ejecutado: SSHFS con perfil eliminado durante el handshake; no se recrea el perfil y se retira el montaje propio. Ejecutado (unitaria): `gvfs_publication_can_arrive_late_or_be_cancelled`. Revisado: un montaje de GVfs que completa tarde **no se desmonta** (puede ser compartido) y se avisa en Red. Es aceptable por diseño, pero no cierra el caso al 100 %. | Flujo GVfs/SMB real con cancelación tardía |
| AUD-04 | P2 (Astra: P1) | El trabajador de libarchive no era un sandbox | `3235eb5` | **Resuelto y comprobado** | Ejecutado: sonda de espacio de nombres (sin HOME ni red; sólo `/out` escribible). Sin bwrap y con userns bloqueado falla cerrado. Cancelación, cuota y rechazo de rutas y enlaces comprobados. `sandbox_denies_home_writes_and_host_network` aprobada (root aquí; usuario sin privilegios en CI). En producción no hay respaldo sin aislar (`extract.rs:184`). | Residuales P3: sin seccomp, salida no revalidada (RC2-05) |
| AUD-05 | P2 | El DEB empaquetaba cualquier binario | `2c7fa6e`, `7a5c227` | **Resuelto y comprobado** | Ejecutado: `test-production.py` 7/7 con binario RC1 real (en clon). Pruebas propias: byte alterado, RC1 en el árbol real y manifiesto ajeno → rechazados. ELF y recibo del DEB idénticos al manifiesto. Límite aceptado: otro ELF del mismo commit con hash recalculado se acepta (no hay firma). | — |
| AUD-06 | P3 | PKGBUILD sin procedencia | `2c7fa6e`, `45edc86` | **No verificable en el entorno disponible** (parte de fuentes comprobada) | Ejecutado: `prepare.sh` desde clon reproduce **byte a byte** PKGBUILD `fd76a82a…` y tarball `92b84652…`. En el tarball extraído la huella sin `.git` es `2b406d70…`. No hay Arch: `makepkg --verifysource` y `makepkg -s` no ejecutados. Nuevo: desde un worktree el PKGBUILD resultante falla siempre (RC2-02). | `makepkg -s` en Arch/DVG OS limpio |
| AUD-07 | P3 | CI sólo por `workflow_dispatch` | `3235eb5`, `7a5c227`, `7716df6` | **Resuelto parcialmente** | CI: ahora corre en push, en ubuntu-26.04 (bwrap ≥0.10). El job «Núcleo» pasa con el sandbox. **Pero el run 49181066685 de `d418228` falla** en «App (Tauri)» por falta de decodificador H.264. Los pasos `production.py`, `test-production.py` y `prepare.sh` nunca se ejecutaron en CI (RC2-01). Reproducido localmente. | Run verde tras añadir `gstreamer1.0-libav` |
| AUD-08 | P3 (Astra: P2) | Secreto huérfano en el llavero | `01f4a97` | **Resuelto y comprobado** (lógica transaccional) | Ejecutado: `replacement_failures_and_recovery_never_clear_the_committed_key`, con fallos inyectados `store`/`write`/`after`/`locked`/`success` y recuperación repetida, y `full_registry_never_starts_a_secret_transaction`. Revisado: `secrets.rs` (nunca borra una clave activa, diario sin contraseñas, `retry` sólo con llavero desbloqueado). Con Secret Service **real** no se ejecutó. | Llavero de escritorio real: presente, ausente y bloqueado |
| AUD-09 | P3 | `netUnmount` ignoraba tareas de herramientas | `b3d4ddd` (+ `mount_activity.rs`) | **Resuelto y comprobado** | Ejecutado: `cancel_only_requested_profile_and_hold_mount_until_tools_finish`. Revisado: `main.rs` registra rutas de herramientas, conversiones, extracción y búsqueda; `lib.rs` responde `busy`; el desmontaje no es forzado. | — |
| AUD-10 | P3 | Diario dañado bloquea Red | `01f4a97` (mensaje), `NETWORK_CRASH_RECOVERY.md` | **Resuelto parcialmente** | Ejecutado (arnés propio): con `network-removal.json` dañado, `netServers`, `loadCfg networks` y ahora también `connectionList` devuelven el mensaje accionable. Sigue bloqueando por diseño, para conservar los datos. **El alcance creció** respecto a RC1 (RC2-03). | Ensayo del procedimiento manual |
| AUD-11 | P3 | Retraso de la recuperación al arrancar | `01f4a97` | **Resuelto y comprobado** | Revisado: `registry_lock` ya no llama a D-Bus al recuperar (`clear = |_| Err("pendiente")`); el borrado se reintenta en `netServers`. Ejecutado: pruebas de etapas de `removal.rs` dentro de las 252. El tiempo de arranque no se midió aparte. | — |
| AUD-12 | P3 | Las automatizaciones podían esperar indefinidamente | `566bd12`, `80be356` | **Resuelto y comprobado** | Ejecutado: `automation_only_uses_a_slot_left_after_all_interactive_waiters` y 5/5 de `native_change_open_and_schedule_copy_once_and_stop_on_disable`. La prueba bajo presión real (`--ignored`) **no se ejecutó**. | Presión real en el equipo de David |
| AUD-13 | P3 | La documentación decía que `main` seguía sin tocar | `87d2bc2` | **Resuelto y comprobado** | Revisado: `AUDIT_REPORT.md` registra que `origin/main` = `079fd07` tras el envío autorizado. Coincide con el historial. | — |
| AUD-14 | P3 | Sin `--version` | `80be356` | **Resuelto y comprobado** | Ejecutado sin `DISPLAY`: RC2 imprime `Tanatl 0.12.0-rc.2 (8263a3b…)` con salida 0; RC1 recompilado hace **panic**. `production.py` exige que coincida. | — |

## Resumen

| Clasificación | Hallazgos |
| --- | --- |
| Resuelto y comprobado | AUD-01, 02, 04, 05, 08, 09, 11, 12, 13, 14 (10) |
| Resuelto parcialmente | AUD-03, 07, 10 (3) |
| No resuelto | — (0) |
| No verificable en el entorno disponible | AUD-06 (1; la mitad verificable sí se comprobó) |

## Afirmaciones de Astra que el auditor no pudo ejecutar

Se registran aquí y **no** cuentan como comprobadas:
- Smoke ampliado de 277 comprobaciones.
- SSHFS 3.7.7.
- Samba y GVfs SFTP/WebDAV TLS.
- NFS.
- Secret Service real.
- Volumen lleno real con recuperación.
- Ciclo DEB en Debian 13.
- Reempaquetado con pacman.
- Prueba bajo presión de dos reglas.
- Sonda de vídeo de Astra con 21/50 lecturas prematuras: no reproducida aquí; la sonda propia dio 0/150.
