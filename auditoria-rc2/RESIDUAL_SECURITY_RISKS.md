# Riesgos de seguridad residuales de RC2

Riesgos que permanecen en `0.12.0-rc.2` (`d418228`, compilación `8263a3b`) después de las correcciones.

La columna «¿Bloquea estable?» se refiere a la publicación estable. Ninguno bloquea la validación física controlada.

| ID | Área | Riesgo | Prob. | Impacto | Mitigación presente | Acción recomendada | ¿Bloquea estable? |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R-01 | Extractor | No hay filtro seccomp. Dentro del sandbox, un libarchive comprometido conserva toda la superficie de syscalls del kernel. Además, bubblewrap necesita espacios de nombres de usuario sin privilegios: habilitarlos aumenta la superficie del kernel en todo el sistema. | Baja (exige un RCE en libarchive) | Medio | Espacios de nombres separados, `--cap-drop ALL`, `--disable-userns`, sin red, raíz de sólo lectura, `RLIMIT_AS` 1,5 GiB, `--die-with-parent`, plazo de 600 s en el padre | Documentar. Opcional: `--seccomp` con lista mínima | No |
| R-02 | Extractor | Para carpetas multientrada, la salida del trabajador no se revalida antes de publicarse (RC2-05). Un trabajador comprometido podría publicar enlaces simbólicos, FIFOs o archivos setuid propios dentro de la carpeta del usuario. | Baja | Medio-bajo (setuid propio no eleva privilegios; un enlace puede engañar después al usuario) | El lector legítimo rechaza esos tipos. La limpieza no sigue enlaces (`staging.rs:67-81`). La publicación usa `RENAME_NOREPLACE`. | Recorrido `O_NOFOLLOW` del staging antes de `renameat2` (corrección menor) | No |
| R-03 | Extractor | `/usr/lib` completo es legible dentro del sandbox | Baja | Bajo (no contiene datos del usuario) | No hay HOME, `/etc/passwd`, `/proc` ni `/tmp` | Aceptar | No |
| R-04 | Extractor / paquete | Disponibilidad de bwrap: `Depends: bubblewrap` sin versión. bwrap 0.9.0 sin retroporte, contenedores, Flatpak o políticas que bloquean userns dejan la extracción integrada inutilizable (RC2-04). | Media en distribuciones antiguas | Funcional (falla cerrado) | Mensaje `FAILED`; sin respaldo inseguro (verificado) | Documentar y precisar el mensaje | No |
| R-05 | SSHFS | Cliente <3.7.7 (Debian 13 trae 3.7.3): en Tanatl sólo lectura | Alta en Debian 13 | Funcional | Montaje `ro` verificado en mountinfo y aviso `mountWarning` | Documentado en el README. Validar 3.7.7 en DVG OS/Arch. | No |
| R-06 | SSHFS | Con 3.7.7, `RENAME_NOREPLACE` se traduce en `SSH_FXP_RENAME` (`sshfs.c`, `sshfs_rename`), y la garantía de no reemplazar depende del servidor. Según la referencia de OpenSSH, es atómica para archivos regulares en sistemas con enlaces duros, pero es comprobación-y-acción en directorios y en sistemas sin enlaces (FAT/exFAT, algunos NAS). Otros servidores SFTP pueden sobrescribir. | Baja (requiere un escritor concurrente o un servidor no OpenSSH) | Alto si ocurre: sobrescritura | Comprobaciones previas de Tanatl, staging y no retirar el origen si falla | Prueba física en el NAS real. Documentar «servidores OpenSSH». (Análisis de código; no ejecutado.) | No, salvo que el NAS objetivo no sea OpenSSH |
| R-07 | Red / GVfs | Un montaje de GVfs que completa tras cancelar o eliminar el perfil queda activo como montaje del sistema | Media | Bajo (el usuario lo ve en Red; GVfs gestiona las credenciales) | Mensaje explícito; no se desmontan recursos compartidos | Aceptar y documentar | No |
| R-08 | Credenciales | Bajar a RC1 deja huérfano el secreto `id-generación` y la contraseña aparece como ausente (RC2-07) | Baja | Bajo (secreto local residual en el llavero del propio usuario) | Aviso en `RELEASE_CHECKLIST.md:5` | Aclarar el procedimiento de vuelta atrás | No |
| R-09 | Credenciales | Con Secret Service bloqueado o colgado, las claves candidatas permanecen en el diario y `netServers` puede tardar varios segundos (RC2-08) | Media | Bajo | Límite de 1024 candidatas; 2 borrados por pasada; nunca borra una clave activa | Ninguna | No |
| R-10 | Configuración | Un `network-removal.json` dañado bloquea Red y, desde RC2, también Conexiones (RC2-03) | Baja (requiere corrupción manual o del disco) | Funcional | Mensaje con el procedimiento; los datos se conservan | Documentar | No |
| R-11 | Dependencias | RUSTSEC-2024-0429 (`glib` 0.18.5, `VariantStrIter` unsound). No hay llamadas en el código propio ni en ningún crate resuelto (verificado en el registro). Clippy prohíbe `array_iter_str` (verificado inyectando una llamada). | Muy baja | Alto (UB) si se invocara | `clippy.toml` en CI (`-D warnings`) | Migrar a glib ≥0.20 cuando Tauri/GTK lo permitan | **No** |
| R-12 | Dependencias | Crates sin mantenimiento: chrono, proc-macro-error, rustybuzz y ttf-parser; zbus_names, zvariant y zvariant_derive en Tauri. Bibliotecas del sistema no auditadas: WebKitGTK, GStreamer, libarchive, Poppler, FFmpeg, LibreOffice. | — | — | 0 vulnerabilidades en `cargo audit` y `npm audit` (no equivale a «sin riesgo») | Revisar en cada versión | No |
| R-13 | Procedencia | Trazabilidad sin autenticación. No hay firma; un ELF del mismo commit con hash recalculado se acepta (verificado). No hay reproducibilidad bit a bit (4 ELF distintos del mismo commit). | — | Medio frente a un atacante con acceso al canal de entrega | Huella de fuentes, commit incrustado, SHA-256, `SHA256SUMS` | Firmar `SHA256SUMS` (GPG/minisign) antes de distribuir a terceros | No para uso propio; sí recomendable para terceros |
| R-14 | Multimedia | Sin decodificador H.264 (`gstreamer1.0-libav`), no está verificado qué ve el usuario en el visor de vídeo (RC2-09) | Media | Bajo (sin impacto de seguridad) | El manejador `error` muestra un mensaje si WebKit lo emite | Verificación física | No |

## Conclusión

Ningún riesgo residual exige otra ronda de desarrollo.

Se cierran con documentación, validación física y correcciones menores:
- R-02: recorrido `O_NOFOLLOW` del staging.
- R-06: prueba física en el NAS.
- R-13: firma, si habrá distribución a terceros.

La exposición a RUSTSEC-2024-0429 queda **eliminada en las rutas actuales**, no sólo reducida. Queda un riesgo latente por dependencias futuras, cubierto por Clippy para el código propio.
