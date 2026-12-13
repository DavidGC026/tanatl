# Validación de 0.12.0-rc.2

## Dictamen

**Apta como candidata local para pruebas de campo. La publicación estable queda pendiente.** Las comprobaciones en entornos aislados avalan las correcciones del núcleo. Los límites de cobertura y las intermitencias observadas se detallan más abajo.

Rama local `astra/hardening-rc2`, base `079fd071b69b20801255041473d8cc36ac333d5c` y compilación final `8263a3b8356f20dd19bdf425e9a2f39b77dd14e6`. Tras esa compilación sólo cambiaron la definición de CI, la prueba gráfica de depuración y la documentación. La entrega incluye la [matriz de hallazgos](RC2_AUDIT_RESOLUTION.md), el [procedimiento de construcción](BUILD_PROVENANCE.md), la [lista de pruebas físicas](PHYSICAL_TEST_CHECKLIST.md) y las evidencias en `mediciones/`. Sin envío a GitHub, fusión, despliegue ni publicación de una release.

## Pruebas sobre la revisión de compilación

Linux x86-64 con Rust 1.100.1, Cargo 1.100.1, CLI Tauri 2.12.4, Node 24.22.3 y npm 11.19.1. Los ejecutables de pruebas corrieron en User Mode Linux con directorios temporales y usuario sin privilegios. WebKitGTK, D-Bus, Xvfb, OpenSSH, FUSE, Samba, GVfs y Secret Service son procesos nativos en máquinas desechables. Los datos y cuentas son sintéticos. La inyección de errores es simulada. No se accedió a un NAS del propietario.

| Prueba | Resultado |
| --- | --- |
| `cargo fmt --check`, `cargo check --locked` y `cargo clippy --locked --all-targets -- -D warnings` | Salida 0 por separado en `crates/explorer-core` y `src-tauri`. |
| `npm test` | 254 aprobadas en el núcleo, 0 fallidas y 13 omitidas de forma predeterminada, frente a 247 aprobadas en RC1. Pasaron los cinco grupos de validación frontend. |
| `node scripts/check-assets.mjs` | 26 SVG verificados, incluidas las familias y alternativas ante nombres no confiables. |
| `cargo test --locked --manifest-path src-tauri/Cargo.toml` | 11 aprobadas y una omitida por defecto. Cinco ejecuciones adicionales consecutivas de `native_change_open_and_schedule_copy_once_and_stop_on_disable` correctas. |
| Automatización y presión | La prueba opcional de dos reglas simultáneas terminó en 96,70 s en una VM de 1.536 MiB. Presión inducida con 600 MiB en tmpfs y CPU ocupada. MemAvailable pasó de 875.084 a 1.490.768 KiB. Se reanudaron una sola vez. |
| `cargo audit` y `npm audit --audit-level=high` | 225 y 526 dependencias Cargo revisadas. Sin vulnerabilidades clasificadas. 5 y 8 advertencias respectivamente, incluida RUSTSEC-2024-0429. npm informó cero vulnerabilidades. [Alcance y mitigaciones](SECURITY_REVIEW.md). |
| Smoke gráfico de depuración en Xvfb | 212 comprobaciones correctas con 12.000 entradas. Incluye conversión, cierre, recuperación, extracción integrada y conservación de archivos. |
| Dos ventanas, decisión de cancelar y reinicio | Correcto. La segunda ventana retiró SMB, una cuenta SSHFS y accesos heredados. La otra cuenta SSHFS permaneció tras el reinicio. Se comprobó también la cancelación previa del diálogo. |
| Smoke ampliado en red | Dos ejecuciones consecutivas de 277 comprobaciones cada una en la revisión final, con 1.000 entradas, Samba, SSHFS 3.7.7 y llavero de prueba. |
| Servicios y montaje | SSHFS 3.7.3 y 3.7.7, Samba, tres sesiones independientes con SFTP y WebDAV TLS. NFSv3 montado por el sistema, lectura y escritura y desmontaje normal rechazado por ocupado. El flujo NFS completo desde el gestor GVfs queda pendiente. |
| Llavero y almacenamiento | Secret Service privado con secreto presente, ausente y bloqueado. Fallo inyectado después de guardar una credencial real de prueba y conservación de la anterior. Volumen lleno real y recuperación después de liberar espacio. Baja interrumpida en las seis etapas de `network_servers/removal.rs`. |
| Extracción | ZIP, TAR, TAR.GZ, modos, límites, cancelación, archivos dañados, rutas, enlaces, sustitución del temporal y fallos de escritura. Prueba de denegaciones de bubblewrap. El proceso optimizado leyó desde SSHFS, escribió dos bytes en `nested/qa.sh` con modo 0755 y descontó una entrada y dos nodos. |
| Producción y paquetes | Compilación optimizada en 3 min 12 s con caché. Pasaron siete controles de procedencia. Debian 13 amd64 desechable instaló RC1, actualizó a RC2, comprobó dependencias, versión y autoinicio y retiró el paquete conservando los datos de prueba. La copia extraída coincide con el ELF y el recibo. |

Diez de las trece pruebas optativas del núcleo se ejercitaron por separado. Se incluyen el sandbox, el montaje sustituido por bind, el lector PDF, los vectores con servicio local de prueba, la sincronización WebDAV desechable, Samba, SSHFS, GVfs, el volumen lleno y el llavero. Las dos pruebas de consentimiento OAuth y el descubrimiento SMB por red local quedaron fuera. Ejecutar un cliente Samba de bucle local sólo demuestra la conexión directa. La prueba opcional de Tauri requiere un controlador de presión en una VM.

## Revalidación tras restaurar el historial

Se verificaron las 44 sumas originales y se recuperó la rama hasta `8cf4e94`. Desde la copia se reprodujo la [compilación optimizada](BUILD_PROVENANCE.md). El ciclo Debian 13 volvió a instalar RC1, actualizar a RC2, comprobar dependencias y arranque sin pantalla, retirar el paquete y conservar los dos archivos de control. La entrega mantiene el ejecutable, el DEB, la receta y las fuentes de Arch originales.

Con el árbol restaurado como referencia se repitieron los controles de Rust y frontend, las auditorías, las 254 pruebas ordinarias del núcleo y las 11 de Tauri. Pasaron de nuevo las diez optativas del núcleo, el ensayo de dos reglas bajo presión en 125,83 s y cinco repeticiones consecutivas de la automatización. Se volvió a verificar la lectura con SSHFS 3.7.3, la publicación con 3.7.7, el recurso ocupado, Samba, la extracción sobre SSHFS, los perfiles SFTP y WebDAV TLS, la recuperación con volumen lleno y el llavero aislado.

En la repetición inicial pasaron las 212 comprobaciones ordinarias. El recorrido ampliado falló después de 51 al comprobar el vídeo y pasó las 277 al repetirlo sin cambios en la prueba. Una sonda separada reprodujo la [lectura prematura de dimensiones](NATIVE_SMOKE_REPORT.md) en 21 de 50 aperturas. Tras `1b970ba` se recompiló en depuración y pasaron el recorrido ordinario (212), el ampliado (277), cancelación y reapertura con dos ventanas, los cinco grupos frontend, Rustfmt, Cargo check, Clippy, las 11 pruebas de Tauri y otras cinco ejecuciones consecutivas de automatizaciones. El código de producción se mantuvo intacto.

Las evidencias adicionales están en `mediciones/revalidacion/`. Se preservan el fallo inicial en `video-incidencia.json`, el recorrido anterior al ajuste en `ampliado-previo.json`, la sonda en `video.json` y los resultados posteriores en `ordinario.json`, `ampliado.json` y `resultados.txt`. Los diagnósticos de GIO por el dispositivo vacío de hostfs volvieron a aparecer en la máquina virtual. Véase [seguridad](SECURITY_REVIEW.md).

## Incidencias y repeticiones

- El primer recorrido ampliado alcanzó 257 comprobaciones y agotó los 20 segundos del informe de la ventana secundaria. En otra ejecución previa se completaron 114 y venció el sondeo de desconexión SMB. Coincidieron con otras cargas de compilación y pruebas. No se demostró causalidad. Se conservaron los límites y ambas comprobaciones de `tests/smoke.js`. Ambos pasos pasaron dos veces en la revisión final. Se mantiene el riesgo de intermitencia bajo carga.
- Previamente WebDAV informó éxito de GIO antes de que FUSE diera una ruta. La consulta única falló. El listado inmediatamente posterior registró la carpeta. Se añadió una espera de publicación acotada y cancelable, separada del tiempo de autenticación. Tres sesiones nuevas pasaron después del cambio.
- La primera generación de PKGBUILD validó el archivo pero sustituyó también nombres de variables. La fase de instalación rechazó las fuentes. `45edc86` limitó las sustituciones a valores entrecomillados y añadió comprobaciones de los nombres exportados.
- El primer binario intermedio `bd05afb` queda descartado de la entrega. Se compiló otra vez tras corregir GVfs y la receta. La revisión seleccionada es la del manifiesto.

## Repetición y límites

Usar las instrucciones de [producción](BUILD_PROVENANCE.md) y [TESTING.md](../../TESTING.md) desde la revisión indicada. Para ejecutar el control del sistema en Linux, usar `cargo test --locked --manifest-path crates/explorer-core/Cargo.toml --lib sandbox_denies -- --ignored --nocapture`. Para repetir la variante de SSHFS anterior en el entorno desechable, anteponer el cliente 3.7.3 en PATH y definir `TANATL_TEST_OLD_SSHFS=1`. Retirar esa variable al probar 3.7.7. Los perfiles de GVfs se seleccionan con `TANATL_TEST_GVFS=sftp` o `davs` en una sesión de prueba privada.

La receta de Arch confirmó el SHA-256 mediante `makepkg --verifysource`. El archivo de fuentes coincide con el commit incrustado y con la huella de la compilación. En una raíz temporal se ejecutó `makepkg --repackage --nodeps` reutilizando ese ELF y después se instaló y retiró con pacman con dependencias supuestas. El entorno de reempaquetado copió el recibo privado como root. El usuario de compilación no podía leerlo y la verificación se detuvo. Se corrigió la propiedad de la copia de prueba y se verificó el ciclo completo, con conservación de documento y configuración. Esta simulación se hizo sobre Linux Debian con herramientas de Arch. Falta la construcción desde cero en Arch y DVG OS.

La [comparación de rendimiento](PERFORMANCE_REPORT.md) usa únicamente el mismo entorno virtual para RC1 y RC2. Las mediciones temporales del smoke se obtuvieron bajo carga y no sustituyen a una prueba de rendimiento controlada. Los cortes eléctricos, la compatibilidad de clientes modificados por distribuidores, las GPU y las sesiones reales de DVG OS requieren validación física.

## Artefactos de la entrega local

| Archivo | SHA-256 |
| --- | --- |
| `tanatl` | `5161ba8baa2fd982df67fe38924b644f82c4b2571510983658acb5867a629de5` |
| `tanatl_0.12.0~rc.2-0~qa1_amd64.deb` | `dcf93e4c306355d42c37519932a0bca5b9f8ea1efe9355bd80a54dd395ffb6d6` |
| `arch/tanatl-0.12.0rc.2.tar.gz` | `92b84652e7ef8011e3114b6fdabc9afa70b57bde4568f7c21c5ad49797cb72cf` |
| `arch/PKGBUILD` | `fd76a82ac3c7b42be03b46d5bac94db805571fe5c398a5e5a1e4894f6193b819` |

Desde la carpeta descomprimida, verificar `sha256sum -c SHA256SUMS` y después instalar en Debian 13 amd64 con `sudo apt install ./tanatl_0.12.0~rc.2-0~qa1_amd64.deb`. Consultar `tanatl --version`. Para retirar el paquete, `sudo apt remove tanatl`. En Arch o DVG OS, entrar en `arch/` y ejecutar `makepkg --verifysource` y `makepkg -s` en un entorno de pruebas limpio. No generar paquetes desde una copia con dependencias sin verificar.
