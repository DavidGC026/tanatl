# Tanatl 0.12.0-rc.2: auditoría diferencial independiente

Fecha: 14 de diciembre de 2026. Auditor independiente (fase 5). La auditoría no modificó el código de producción. Todas las pruebas se hicieron en worktrees y clones desechables del contenedor de auditoría.

## 1. Alcance y referencias

| Elemento | Valor |
| --- | --- |
| Base RC1 | `079fd071b69b20801255041473d8cc36ac333d5c` |
| Compilación declarada de RC2 | `8263a3b8356f20dd19bdf425e9a2f39b77dd14e6` |
| Punta auditada (rama `astra/hardening-rc2`, hoy `origin/main`) | `d418228` |
| Versión | `0.12.0-rc.2` |
| Diferencia | 19 commits, 49 archivos, +1716/−154 |
| Cambios entre `8263a3b` y `d418228` | Solo `.github/workflows/ci.yml`, documentación y `tests/smoke.js` (`1b970ba`). No hay código de producción. Verificado con `git diff --stat 8263a3b d418228`. |

**Método.**
- Se revisaron los diffs `079fd07..d418228` del código de producción, el empaquetado y el CI.
- Se ejecutaron pruebas propias en el entorno disponible.
- Se contrastaron las afirmaciones de Astra (`docs/stabilization-v0.12/RC2_VALIDATION.md`, `RC2_AUDIT_RESOLUTION.md`, `NATIVE_SMOKE_REPORT.md`, `BUILD_PROVENANCE.md`).
- Lo que solo se leyó en informes se marca como **no ejecutado**.

## 2. Entorno de la auditoría

- Contenedor Ubuntu 24.04 x86-64, kernel 6.18, procesos como **root**.
- Rust 1.97.0, Node 22.23.5 / npm 10.9.9, Python 3.13.
- WebKitGTK 2.52.6, GStreamer 1.24.2.
- bubblewrap `0.9.0-1ubuntu0.3`, que trae retroportados `--bind-fd`/`--ro-bind-fd`.
- sshfs 3.7.3 (cliente FUSE real) y rclone 1.60.1.
- LibreOffice 24.2. Aborta con señal 6 dentro de su sandbox en este contenedor; ocurre igual con RC1.

Limitaciones del entorno:
- Sin acceso a NAS, servidores ni credenciales reales.
- No hay escritorio de DVG OS, Arch ni Debian 13.
- No hay Secret Service real.
- No se pudo compilar SSHFS 3.7.7: la acción fue denegada en esta sesión y no se reintentó.
- Al ejecutar como root, la prueba del sandbox no cubre por sí sola el caso de usuario sin privilegios. Ese caso se contrasta con el log del CI, que corre como usuario `runner`.

## 3. Pruebas ejecutadas por el auditor

| Prueba | Resultado | Contraste con Astra |
| --- | --- | --- |
| `cargo test --locked` en `crates/explorer-core` (`d418228`) | **252 aprobadas, 2 fallidas, 13 omitidas.** Las 2 fallidas son `conversion::verification::real_office_*` (LibreOffice 24.2 aborta con señal 6). Fallan igual en `079fd07` dentro de este contenedor y `conversion/` no cambió en RC2. | Astra declara 254. El job «Núcleo» del CI en `d418228` dio 254 aprobadas, 13 omitidas (log de GitHub Actions). |
| `sandbox_denies_home_writes_and_host_network` (`--ignored`) | Aprobada como root. En el CI (ubuntu-26.04, usuario sin privilegios) también aprobó (log del job «Núcleo»). | Coincide. |
| `cargo fmt --check` (ambos crates) | Salida 0 | Coincide |
| `cargo clippy --locked --all-targets -- -D warnings` (ambos crates) | Salida 0 | Coincide |
| `cargo test --locked` en `src-tauri` | **11 aprobadas, 1 omitida** (`concurrent_rules_resume_once_after_pressure`, que requiere VM con presión real). | Coincide |
| `native_change_open_and_schedule_copy_once_and_stop_on_disable` ×5 | **5/5** (≈9,2 s cada una) | Coincide. La prueba de presión de dos reglas **no se ejecutó**. |
| `node scripts/check-frontend.mjs` | Salida 0, cinco grupos verificados | Coincide |
| `cargo audit` (BD de avisos del 11-12-2026) | 0 vulnerabilidades. Núcleo con 5 advertencias permitidas; Tauri con 8. Incluye RUSTSEC-2024-0429 (unsound). | Coincide |
| `npm audit --audit-level=high` | 0 vulnerabilidades | Coincide |
| Compilación optimizada con `packaging/production.py build` | Correcta en worktree (6 min 58 s, sin caché) y en clon (3 min 5 s con caché). Ver §8. | Coincide en lo funcional. El SHA-256 del ELF difiere, como se espera sin reproducibilidad bit a bit. |
| `tanatl --version` sin `DISPLAY` | RC2: `Tanatl 0.12.0-rc.2 (8263a3b8356f20dd19bdf425e9a2f39b77dd14e6)`, salida 0. RC1 recompilado (`079fd07`): **panic** de tao en `event_loop.rs`. | Confirma la corrección de AUD-14 |
| `packaging/test-production.py <binario RC1>` en clon | **7/7 OK** | Coincide |
| `packaging/test-production.py` en worktree (procedimiento documentado) | **FALLA**: «Rechazo incorrecto en sin-manifiesto. … Fuentes de Arch alteradas». | No lo menciona. Ver RC2-02. |
| Pruebas propias de sustitución (§8.3) | Rechazados: un byte alterado en medio del ELF, binario RC1 en el árbol real y manifiesto ajeno. Aceptado: otro binario del mismo commit con hash recalculado (es trazabilidad, no autenticación). | Coincide con los límites que declara la propia documentación |
| `packaging/arch/prepare.sh` desde clon | PKGBUILD `fd76a82a…` y tarball `92b84652…`, **idénticos byte a byte** a los declarados en `RC2_VALIDATION.md:60-63`. Huella de fuentes `2b406d70…`, idéntica a `BUILD_PROVENANCE.md:45`. | Coincide |
| `packaging/deb.sh` | Depends correcto. ELF y recibo del DEB idénticos al manifiesto (`cmp`). Sin cadenas del arnés QA. | Coincide |
| DEB: instalar RC1 → actualizar a RC2 → `--version` → retirar | Correcto en Ubuntu 24.04 con apt | Astra lo hizo en Debian 13; aquí es otra distribución. **Debian 13 no se probó.** |
| Smoke nativo en Xvfb (`npm run test:smoke`, `d418228`, depuración) | Sin decodificador H.264: **falla en la comprobación 51**, «Timed out: video metadata and frame dimensions», idéntico al CI. Con `gstreamer1.0-libav`, sin rclone y sin LibreOffice: **206 comprobaciones OK**. | Astra declara 212. Las 6 de diferencia son las secciones de nube y LibreOffice, que se omitieron por ser del entorno. |
| Sonda propia de vídeo (copia aislada de `tests/smoke.js`), 3 recorridos completos × 50 aperturas | **150/150** aperturas con 96×64 y 3 s. **0** lecturas iniciales de 0×0. Dimensiones en ≤184 ms. Cada recorrido completó 212 comprobaciones (206 + 6 de la sonda). | Astra observó 21/50 lecturas prematuras en su VM UML; aquí no se reprodujo |
| `scripts/smoke-network.py` | Correcto (create + reopen) | Coincide. El recorrido ampliado de 277 **no se ejecutó** (necesita Samba, SSHFS 3.7.7 y llavero). |
| `scripts/test-network-recovery.py` con `TANATL_TEST_OLD_SSHFS=1` | `isolated_sshfs_trust_auth_enumeration_and_roundtrip` **aprobada** con SSHFS 3.7.3 real. La prueba de WebDAV falló por rclone 1.60 («Actualiza rclone»); `cloud.rs` no cambió en RC2. | Coincide en SSHFS 3.7.3. **3.7.7 no ejecutado.** |
| Arnés propio de extracción con el trabajador real (`archive_worker` + `/usr/bin/bwrap`) | Ver §4 | — |
| Arnés propio de diario de red dañado | Ver RC2-03 | — |

## 4. Extractor aislado (bubblewrap)

**Implementación revisada.**
- `crates/explorer-core/src/actions/extract.rs:184`: `if !cfg!(test) || ISOLATE` → en producción **siempre** usa el trabajador aislado. No existe una vía de respaldo sin aislamiento.
- `crates/explorer-core/src/actions/extract/worker.rs:57-104`:
  - `/usr/bin/bwrap` con ruta fija.
  - `--unshare-all --unshare-user --disable-userns --die-with-parent --cap-drop ALL`, más `env_clear`.
  - `--ro-bind` de `/usr/lib`, `/usr/lib64`, `/lib`, `/lib64` y `/etc/ld.so.cache`.
  - `--ro-bind-fd` del ejecutable y `--bind-fd` del staging en `/out`.
  - `--remount-ro /`.
- El trabajador comprueba que su directorio de trabajo es `/out`, que no hay `/proc` y que el directorio está vacío. Aplica `RLIMIT_AS` de 1,5 GiB (`worker.rs:38-41`) y recibe el archivo por stdin.

Resultados dinámicos (arnés propio contra el código RC2, trabajador y bwrap reales):

| Requisito | Evidencia | Estado |
| --- | --- | --- |
| Sin HOME, credenciales ni red | Sonda manual con los mismos argumentos: la raíz sólo contiene `/etc/ld.so.cache`, `/lib`, `/lib64`, `/usr`, `/out` y `/worker`. No hay `/home`, `/root`, `/proc`, `/etc/passwd`, `/tmp`, `/run`, `/dev` ni `/sys`. HOME no está definida. Una conexión a un oyente en `127.0.0.1:47123` falló. | Cumple |
| Escritura sólo en el temporal autorizado | `/` y `/usr/lib` sólo lectura; `/out` escribible | Cumple |
| Límites | 80 MiB en tmpfs de 100 MiB → «Se supera el límite de extracción o el espacio disponible», sin residuos. Las entradas, nodos y tiempo están en el código y en las pruebas unitarias aprobadas. | Cumple (cuota y espacio comprobados dinámicamente) |
| Cancelación y terminación | `big.zip` de 600 MiB cancelado a 30/80/150/200/400 ms → «Operación cancelada», nada publicado, sin staging residual. Sin procesos residuales a los 2 s. | Cumple |
| Limpieza segura | `actions/staging.rs:67-81`: abre con `O_DIRECTORY\|O_NOFOLLOW`, usa `d_type` sin seguir enlaces y sólo hace chmod a directorios. `remove_dir_all` no sigue enlaces. | Cumple (revisión) |
| Publicación sin sobrescritura | Se rechazaron completos `traversal.zip`, `absolute.zip`, `symlink.zip`, `hardlink.tar` y `dev.tar`. Sin publicaciones parciales. | Cumple |
| Permisos | umask 022 → script 755, setuid eliminado (755), 666→644, 444 conservado, directorios 755. umask 077 → 700/600/400/700. | Cumple |
| Sin bwrap | `/usr/bin/bwrap` retirado → mensaje `FAILED` más «No such file or directory», nada publicado | Falla cerrado |
| Espacios de nombres bloqueados | bwrap anidado con `--disable-userns` → falla cerrado, nada publicado | Falla cerrado |

Pendientes y residuales:
- Sin seccomp.
- `/usr/lib` completo es legible dentro del sandbox.
- El padre no revalida el árbol de salida de un trabajador comprometido antes de publicarlo (RC2-05).
- La dependencia `bubblewrap` no tiene versión (RC2-04).

Detalle en [RESIDUAL_SECURITY_RISKS.md](RESIDUAL_SECURITY_RISKS.md).

## 5. Compatibilidad SSHFS

**Implementación revisada.**
- `sshfs/compat.rs:6-19` analiza `SSHFS version X.Y.Z` y exige ≥3.7.7; una prerrelease se rechaza.
- `compat.rs:21` ejecuta `sshfs --version` con un plazo de 2 s.
- `sshfs.rs:497-500`: un cliente antiguo o desconocido se monta con `-o ro`. Después se verifica la marca `ro` en mountinfo.
- `compat.rs:53` traduce EINVAL/EOPNOTSUPP/EROFS en `fuse.sshfs` a un mensaje en español.

Detección:
- No depende sólo de la versión declarada. Aunque un cliente se declare ≥3.7.7, cada publicación sigue usando `RENAME_NOREPLACE`. Un cliente sin soporte devuelve EINVAL y la operación falla cerrada sin sobrescribir.
- Un cliente parcheado por la distribución que declare <3.7.7 queda en sólo lectura. Es una postura conservadora.

**Ejecutado con SSHFS 3.7.3 real** (FUSE en espacio de nombres privado, servidor SFTP desechable de rclone):
- Montaje en sólo lectura.
- `moveTo` rechazado con el **origen intacto**.
- Eliminación durante el handshake sin recrear el perfil.
- Montajes propios retirados; montajes ocupados o reutilizados conservados.

Restricción desde otras herramientas:
- El kernel bloquea con EROFS cualquier escritura en montajes de solo lectura creados por Tanatl. Eso cubre transferencias, automatizaciones y herramientas.
- Sin embargo, `publication_error` sólo envuelve 4 puntos (`file_operations.rs:519,969`, `files.rs:498,552`). En los demás (extracción `actions.rs place`, historial, copia parcial, conversión, `transfers/edits.rs`, `transfers/layout.rs`) el usuario ve el errno crudo (RC2-06).

**No ejecutado:**
- Escritura con 3.7.7: la compilación de 3.7.7 fue denegada en esta sesión.
- NAS real.

Revisión del código upstream de `sshfs.c` 3.7.7 (`sshfs_rename`): con `RENAME_NOREPLACE` envía un `SSH_FXP_RENAME` simple. Por eso la atomicidad de «no reemplazar» depende del servidor. Según la implementación de referencia de OpenSSH, es atómica para archivos regulares en sistemas con enlaces duros y es comprobación-y-acción en directorios o sistemas sin enlaces. Este punto es análisis, no ejecución; ver RESIDUAL R-06.

## 6. Conexiones y credenciales

**Perfiles obsoletos.**
- `network_servers.rs:344-358`: el cierre `valid()` toma el cerrojo del registro y comprueba época, identidad, llavero, generación, política y parada.
- Se ejecuta antes del montaje y después de GVfs. SSHFS lo consulta durante la conexión (`sshfs::controlled`).
- La retirada del perfil cancela las peticiones registradas: `removal.rs` llama a `core.activity.cancel`; `connections.rs` también.

**Montajes compartidos.**
- `sshfs.rs:306-308` `retire()` sólo desmonta si el montaje es propio (nonce aleatorio en la fuente), está libre (`mount_busy`), sigue montado y tras desmontar no queda nada. El desmontaje no es forzado.
- GVfs no desmonta un montaje que llega tarde. Por diseño puede ser compartido; se informa al usuario.

**Herramientas activas (AUD-09).**
- `mount_activity.rs` registra referencias débiles a las rutas de herramientas. `src-tauri/src/main.rs` las registra para herramientas, conversiones, extracción y búsqueda.
- `netUnmount` responde `busy` (`lib.rs`). La prueba `cancel_only_requested_profile_and_hold_mount_until_tools_finish` aprobó.

**Transacción de credenciales (`network_servers/secrets.rs`).**
- Cada perfil tiene una `generation` de 32 hex; la clave del llavero es `id-generation`.
- El diario `network-secrets.json` sólo guarda identificadores candidatos, nunca contraseñas. La prueba lo verifica con `private-input`.
- El punto de confirmación es guardar la lista de servidores.
- `settle()` nunca borra una clave activa (`secrets.rs:59-71`). Limita los borrados a 2 por pasada y detiene la pasada al primer fallo. Antes de descartar, sincroniza el directorio.
- `retry()` sólo borra si Secret Service confirma que el elemento existe y está desbloqueado (`wallet_state`). Un llavero bloqueado o inaccesible se conserva para un reintento posterior.
- `netServerSave` comprueba el límite de 128 perfiles antes de tocar el llavero.
- La recuperación de arranque ya no llama a D-Bus (`removal.rs`, `clear = |_| Err("pendiente")`).

Escenarios analizados:

| Escenario | Resultado |
| --- | --- |
| Fallo de `store` (respuesta perdida) | La clave nueva queda en el diario y se limpia después; la anterior sigue activa |
| Fallo de escritura del perfil | Se conserva la clave anterior |
| Fallo tras escribir | Queda activa la clave nueva |
| Llavero bloqueado | El diario retiene la clave |

Las pruebas `replacement_failures_and_recovery_never_clear_the_committed_key` y `full_registry_never_starts_a_secret_transaction` aprobaron.

**No se encontró pérdida de credenciales válidas ni carreras.** Todas las mutaciones ocurren bajo el flock `network-servers.lock`. No hay inversión de orden con `tool_preferences`: `connections.rs` toma `tool_preferences` y después el registro, y ninguna ruta toma el orden contrario.

Residuales:
- Bajar a RC1 descarta `generation`. Al volver a RC2, el secreto `id-gen` queda huérfano y la contraseña aparece como ausente. Está documentado parcialmente en `RELEASE_CHECKLIST.md:5` (análisis estático, no ejecutado).
- **No se ejecutó con un Secret Service real.**

## 7. GLib y dependencias (RUSTSEC-2024-0429)

- `clippy.toml` (raíz) prohíbe `glib::Variant::array_iter_str`, el único constructor público de `VariantStrIter` (`glib-0.18.5/src/variant.rs:843-855`).
- **Verificado:** una llamada inyectada en una copia desechable de `explorer-core` hizo fallar `cargo clippy -D warnings` con `disallowed_methods`.
- Se buscó en todo el registro Cargo local (todas las versiones resueltas): **ningún crate fuera de `glib` llama a `array_iter_str` ni a `VariantStrIter`.** Tampoco el código propio.

Conclusión: la mitigación **elimina** las llamadas alcanzables hoy; no había ninguna ni en RC1. Además impide nuevas llamadas propias. No cubre dependencias futuras. El código defectuoso sigue compilado en `glib` 0.18.5, pero ninguna ruta lo invoca. **No bloquea la publicación.**

Que cargo-audit reporte 0 vulnerabilidades no equivale a ausencia de riesgo:
- Quedan 4 crates sin mantenimiento en el núcleo y 7 en Tauri.
- Bibliotecas del sistema no auditadas: WebKitGTK, GStreamer, libarchive, Poppler, FFmpeg.

## 8. Empaquetado y procedencia

### 8.1 Correspondencia código ↔ binario

`packaging/production.py`:
- Exige un árbol Git limpio.
- Calcula la huella del árbol.
- Incrusta `TANATL_BUILD_COMMIT`.
- Comprueba la ausencia de marcas QA, la arquitectura ELF y `DT_NEEDED`.
- Ejecuta `--version` sin pantalla y escribe `provenance.json`.

`stage.sh` delega en `production.py stage`, que:
- Exige que el manifiesto coincida con el commit, las fuentes y los lockfiles.
- Comprueba el SHA-256 del ELF y la identidad incrustada.
- Vuelve a calcular la huella del binario ya instalado.

Manifiesto obtenido en clon de `8263a3b`:
- `source_sha256` `2b406d70…`, idéntico al de Astra.
- Lockfiles `cd0d9933…`, `8811c7a1…`, `9a715915…`.
- x86_64; `qa_markers: false`.
- Herramientas: rustc 1.97.0, ld 2.42, Tauri CLI 2.12.4.

### 8.2 Trazabilidad frente a reproducibilidad bit a bit

| Compilación de `8263a3b` | SHA-256 ELF |
| --- | --- |
| Astra, original | `5161ba8b…` |
| Astra, recompilación | `6faf27fc…` |
| Auditor, worktree | `d35f7724…` |
| Auditor, clon | `44ec41c1…` |

El mismo commit con la misma cadena de herramientas y distinta ruta produce un ELF distinto, porque las rutas absolutas quedan incrustadas.

- **Hay trazabilidad** de fuentes (huella, PKGBUILD y tarball idénticos byte a byte).
- **No hay reproducibilidad bit a bit.**

Esto es coherente con `BUILD_PROVENANCE.md` («Límites»).

### 8.3 Sustitución y alteración

Rechazos comprobados:
- Byte alterado en medio del ELF → «El SHA-256 del ejecutable ha cambiado».
- Bytes añadidos al final (caso del script) → mismo rechazo.
- Binario RC1 real recompilado → rechazado por SHA-256.
- RC1 con el hash del manifiesto recalculado → rechazado por «revisión incrustada».
- Manifiesto de otra revisión → rechazado.
- Fuentes distintas → rechazado.

Aceptación esperada: otro ELF **del mismo commit** con el hash del manifiesto recalculado. Las sumas no autentican al productor; no hay firma.

### 8.4 DEB y Arch

- DEB: `Depends: bubblewrap, libc6 (>= 2.39), …` (`packaging/deb.sh:27`). El contenido del paquete es mínimo y sin arnés QA.
- Instalación, actualización desde RC1 y retirada: correctas en Ubuntu 24.04.
- PKGBUILD:
  - `!strip` evita alterar el hash.
  - `prepare()` hace `npm ci` y `cargo fetch`; `build()` usa `production.py` con `CARGO_NET_OFFLINE`.
  - `makepkg` **no se ejecutó**: no hay Arch disponible.

## 9. Regresión de WebKitGTK (vídeo)

- `1b970ba` cambia **sólo el arnés** (`tests/smoke.js:412-417`). Espera, dentro del mismo `waitFor` de 150 × 50 ms, a que haya dimensiones positivas y una duración finita. Es una espera **condicional y acotada**, no un `sleep` artificial.
- El visor de producción (`frontend/quick-preview.js:196-220`) no depende de `videoWidth`: usa `<video controls>` con manejador `error`. Por tanto, la carrera descrita por Astra sería, como mucho, cosmética en producción, y la corrección en el arnés es adecuada.
- La sonda propia (150 aperturas) no reprodujo la lectura prematura en WebKitGTK 2.52.6 con gst-libav 1.24.

**Hallazgo nuevo RC2-01.** El CI de la punta `d418228` (run 49181066685) **falla** en «App (Tauri)» con exactamente ese error.
- El runner ubuntu-26.04 sólo instala `gstreamer1.0-plugins-good` (`ci.yml:99`), que no trae decodificador H.264.
- El auditor lo reprodujo de forma idéntica en este contenedor sin `gstreamer1.0-libav` (se detiene en la comprobación 51) y lo resolvió al instalar ese paquete.
- Por ello, en CI **nunca se ejecutaron** las ≈160 comprobaciones restantes del smoke, `production.py build`, `test-production.py` ni `prepare.sh`.

Queda sin verificar si, sin decodificador, el usuario ve el mensaje «El visor no pudo decodificar este video» o un reproductor vacío (RC2-09).

## 10. Hallazgos nuevos

| ID | Sev. | Hallazgo | Evidencia | Corrección mínima |
| --- | --- | --- | --- | --- |
| RC2-01 | **P2** | CI rojo en la punta `d418228`. El smoke nativo agota el plazo en el vídeo por falta de decodificador H.264 en ubuntu-26.04. Los pasos de producción y procedencia nunca corren en CI. | Run 49181066685 (job 151293841224). Reproducción local idéntica y prueba en positivo con `gstreamer1.0-libav`. | Añadir `gstreamer1.0-libav` a `ci.yml:99` y obtener un run verde (solo CI) |
| RC2-02 | P3 | La huella de fuentes depende del tipo de checkout. En un worktree `.git` es un archivo y `production.py:39-46` lo incluye en el hash, junto con una ruta absoluta. El procedimiento de `BUILD_PROVENANCE.md:6` (`git worktree add`) produce `9f935ebe…` en vez de `2b406d70…`. Consecuencias: `test-production.py` falla y `prepare.sh` genera un PKGBUILD que siempre se rechaza. | Ejecutado (§3) | Excluir `.git` también si es un archivo, o documentar `git clone`. Falla cerrado; no afecta a la seguridad. |
| RC2-03 | P3 | AUD-10 amplía su alcance: `connections.rs:230,359` toma ahora `registry_lock`. Con `network-removal.json` dañado fallan Red, `loadCfg networks` **y** «Conexiones» (`connectionList`); en RC1 Conexiones no dependía de ese diario. | Arnés propio `journal.rs`: `connectionList` OK antes y ERR después | Documentar en `NETWORK_CRASH_RECOVERY.md`. El mensaje ya indica el procedimiento. |
| RC2-04 | P3 | `Depends: bubblewrap` sin versión. bwrap original 0.9.0 de Ubuntu 24.04 (sin retroporte) no tiene `--bind-fd`. Donde los espacios de nombres sin privilegios están bloqueados, la extracción integrada no funciona. En ambos casos falla cerrado con un mensaje genérico. | Simulación: bwrap ausente y userns bloqueado | Documentar el requisito y distinguir en el mensaje «bwrap sin `--bind-fd`». Un `>= 0.10` excluiría el retroporte de Ubuntu (`0.9.0-1ubuntu0.3`), que sí funciona. |
| RC2-05 | P3 | Para una carpeta multientrada, el padre no revalida el árbol que deja el trabajador antes de publicarlo. Un libarchive comprometido podría dejar enlaces simbólicos, FIFOs o setuid propios en la carpeta publicada. | Revisión de `actions.rs`/`extract.rs` (`group_mode` sólo hace `fchmod` de la raíz) | Defensa en profundidad: recorrer con `O_NOFOLLOW` y rechazar tipos especiales antes de `renameat2` |
| RC2-06 | P3 | `publication_error` sólo cubre 4 puntos de publicación. Los demás muestran errno crudo en SSHFS de solo lectura. | Revisión (grep) | Envolver los puntos restantes. Falla cerrado; sólo afecta al mensaje. |
| RC2-07 | P4 | Bajar a RC1 descarta `generation` y deja huérfano el secreto `id-gen`. | Análisis estático | Ya avisado en `RELEASE_CHECKLIST.md:5`; aclarar que hay que volver a introducir la contraseña |
| RC2-08 | P4 | `netServers` ejecuta `secrets::retry` (D-Bus, 3 s por clave, hasta 2 claves) bajo el cerrojo del registro. Con el llavero colgado, Red puede tardar varios segundos. | Revisión | Aceptable; documentar |
| RC2-09 | P4 | Sin decodificador H.264, no está verificado el comportamiento visible del visor. El DEB no recomienda `gstreamer1.0-libav`. | §9 | Comprobación física y `Recommends:` opcional |


No se encontraron regresiones P0/P1 en el código de producción.

## 11. Dictámenes

Ver [FINAL_RELEASE_DECISION.md](FINAL_RELEASE_DECISION.md):

1. **Validación física controlada: APTA.**
2. **Publicación estable: NO APTA todavía.** Faltan un CI verde (RC2-01, cambio de una línea) y la lista de validación física. No hace falta otra ronda de desarrollo.
