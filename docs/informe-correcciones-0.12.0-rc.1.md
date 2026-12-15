# Correcciones de la auditoría independiente · Tanatl 0.12.0-rc.1

- **Autor:** Claude Code en IdeapadS81.
- **Fecha:** 2026-12-07.
- **Base:** `976f3ea`, auditada en `tanatl-20261207-auditoria-claude-976f3ea` (DVG).
- **Rama:** `fix/auditoria-consolidacion`. Los cambios están en el árbol de trabajo **sin commit**.
- **Pendiente:** Codex revisa y hace el commit. No hubo push, publicación, etiquetas nuevas ni cambios de infraestructura.
- **Cierre:** el encargo «Cierre de correcciones y endurecimiento final» (misma fecha) completó H10, la vinculación de H7 a cada conexión, H9 entre la simulación y la ejecución, las fases locales de H5 y el límite de H14. La versión sigue en `0.12.0-rc.1`.

Cada corrección siguió el mismo orden:

1. Reproducir el problema.
2. Escribir una prueba que falle con la base.
3. Corregir hasta que apruebe.
4. Repetir las regresiones.

Si una prueba no se ejecutó, se indica.

## Resumen

| Id | Gravedad | Estado | Pruebas nuevas o adaptadas |
| --- | --- | --- | --- |
| H1 | Alto | Corregido | 3 |
| H2 | Alto | Rama corregida; parche para el main público preparado y **no publicado** | 1 (18 programas trampa) |
| H3 | Alto | Corregido en local; falta la primera ejecución en GitHub | 2 |
| H4 | Alto | Corregido | 3 |
| H5 | Medio | Corregido, incluidas las fases locales de Git; además, corregido el pull, que fallaba siempre | 4 |
| H6 | Medio | Corregido (heurístico, sin garantía absoluta) | 5 |
| H7 | Medio | Corregido, con verificación de cada conexión (reduce el riesgo; no es autenticación fuerte) | 11 |
| H8 | Medio | Corregido | — |
| H9 | Medio | Corregido, con reconfirmación y ejecuciones no terminadas | 8 + 1 de interfaz |
| H10 | Medio | Corregido: sin manejadores en línea y `script-src-attr 'none'` | 1 módulo de comprobación + smoke |
| H11 | Bajo | Corregido | 1 |
| H12, H13, H15 | Bajo | Pendientes, documentados abajo | — |
| H14 | Bajo | Límite seguro y fuga de atributos corregida; mejora estructural documentada | 1 |
| H16 | Bajo | Corregido | 1 |
| H17 | Bajo | Corregido en la fase 1 (H3) | — |
| H18–H20 | Informativo | Documentados; H20 en parte (escape unificado) | — |

## Verificación final en IdeapadS81

Rust 1.100.1 (Arch), `-j 2` y `MemoryMax=8G`. Los registros del cierre están en `target/claude-fix/logs/final-*.log`; los de la fase anterior (`core-fase2.log` y `tauri-fase2.log`), en el mismo directorio.

**Núcleo**

| Comprobación | Resultado |
| --- | --- |
| `cargo fmt --check` | Sin avisos |
| `cargo clippy --all-targets -D warnings` | Sin avisos |
| `cargo test` | **257 aprobadas**, 10 ignoradas, 0 fallidas (217 en `976f3ea` y 248 en la fase anterior) |

Dos pruebas se omitieron por falta de herramientas y aparecen en el informe de omitidas (`final-omitidas.txt`): `real_office_converts_pdf` y `real_office_exports_calc`, que necesitan LibreOffice y bubblewrap, ausentes en este equipo.

**Tauri**

| Comprobación | Resultado |
| --- | --- |
| `fmt` | Sin avisos |
| `clippy --all-targets -D warnings` | Sin avisos |
| Pruebas | 9 aprobadas |
| `npm run build` (optimizada) | Correcta: `Tanatl 0.12.0-rc.1 (976f3eaa97e4-modificado, núcleo 0.7.0, release)` |
| `npm run build:debug` | Correcta: `… debug` |

**Frontend**

`node scripts/check-frontend.mjs` aprueba, incluidas `check-delegation.mjs` y la nueva `check-cloud-sync.mjs`.

**Pruebas de seguridad, regresión y recuperación de este cierre**

En cada caso se retiró la protección y se comprobó que la prueba falla:

| Hallazgo | Prueba | Sin la corrección |
| --- | --- | --- |
| H7 | Oyente sustituido tras identificar | El impostor recibe la petición (`h7-conexion-antes.log`) |
| H9 | Reanudar tras `kill -9` | Se ejecuta sin preguntar (`h9-sin-finished.log`) |
| H9 | Interfaz | Envía `true` en lugar del token |
| H5 | Límites, dos fases y huella del pull | Falla cada punto (`h5-regresion-*.log`) |
| H14 | Atributos | 120 MB frente a 2,6 MB (`h14-regresion.log`) |
| H10 | Mutaciones del comprobador | 9 de 9 detectadas |

**Pruebas ignoradas que no se ejecutaron**

Tienen motivo declarado:

- Ollama real y benchmark de embeddings.
- Fixture de red privada para embeddings.
- PDF en bubblewrap.
- Cuentas Google reales.
- Fixture `NextcloudFixture`.

**Smoke de interfaz:** ver la sección «Interfaz real».

## Hallazgos

### H1 · El arranque de red bloqueaba el diario de transferencias

- **Archivos:** `transfers.rs`, `lib.rs`, `network_servers.rs` y `src-tauri/src/main.rs`.
- **Corrección:**
  - `--mount-network-at-login` usa `ExplorerCore::for_network_login`, con un `TransferManager::detached`. No toma el cerrojo del diario ni arranca el trabajador.
  - El gestor completo recupera el diario de forma perezosa (`regain`) cuando otra instancia lo libera.
  - Los reintentos de montaje tienen un plazo total de 15 minutos (`login_wait`).
- **Pruebas:**
  - `a_second_window_regains_the_journal_once_the_first_releases_it`
  - `the_network_login_helper_never_takes_the_transfer_journal`
  - `login_retries_never_wait_past_the_deadline`

  Las tres fallaron con la base.
- **Riesgo residual:** mientras otra instancia tiene el diario, las transferencias de la segunda se rechazan con un mensaje claro y no se encolan.

### H2 · Git ejecutaba programas del repositorio sin autorización

- **Rama:**
  - Se conserva el endurecimiento de `812235f`.
  - Prueba `untrusted_inspection_never_runs_repository_programs`: 18 trampas, entre ellas hooks, `core.hooksPath`, fsmonitor, filtros `clean`/`smudge`/`process`, `textconv`, `diff.external`, pager, gpg, `sshCommand`, `credential.helper`, editores y `alternateRefsCommand`.
  - Recorre `panel`, `short_status` y `detail` (visual, commit, staged y commitDiff), con una modificación del mismo tamaño para obligar a Git a leer el contenido.
- **Main público:**
  - Worktree desacoplado en `target/claude-fix/main-seguridad` (HEAD `da1078d`).
  - Parche en `target/claude-fix/main-seguridad-git-da1078d.patch`.
  - La reproducción falla con `da1078d` y aprueba con el parche. Verificado con 216 pruebas, Clippy y frontend.
  - **No se publicó.** Requiere la autorización explícita de David.

### H3 · CI sin Poppler y pruebas omitidas en silencio

- **Archivos:** `.github/workflows/verify.yml`, `test_support.rs` y las pruebas de PDF, conversión, automatización y medios.
- **Corrección:**
  - Instala `poppler-utils`.
  - `TANATL_REQUIRE_TOOLS=pdfinfo,pdftoppm` convierte una herramienta ausente en un fallo.
  - `TANATL_SKIP_REPORT` lista las pruebas omitidas en el resumen del trabajo.
  - El toolchain queda fijado en 1.100.1, con caché de Cargo y de `cargo-audit` (cubre también H17).
- **Pruebas:**
  - `required_tools_fail_instead_of_being_omitted`
  - `missing_poppler_is_reported_to_the_user`: ejecuta un hijo sin PATH y exige el mensaje «Instala Poppler».
- **Pendiente:** la primera ejecución real en GitHub, que requiere autorización. `actionlint` no está instalado en IdeapadS81.

### H4 · El testigo de recuperación quedaba tras `ItemCompleted`

- **Archivos:** `transfers.rs`, `transfers/journal.rs` y `transfers/recovery_tests.rs`.
- **Corrección:** cada elemento registra `witness_released` de forma durable.
  - El trabajador, no el arranque, libera los testigos pendientes de los diarios restaurados.
  - Antes de cada `unlink` comprueba montaje, inodo, tipo y nacimiento: el destino publicado debe ser el mismo objeto que el testigo.
  - `rmdir` nunca borra contenido ajeno.
  - La liberación es idempotente y tiene puntos de caída `WitnessUnlinked` y `WitnessReleased`.
  - Si no puede liberar con seguridad, lo avisa en `metadataWarnings` y conserva todo.
- **Pruebas:**
  - Caída tras completar (regla y organización).
  - Caída durante la propia liberación, en dos puntos.
  - Archivo ajeno o destino sustituido: no se borra nada.

### H5 · Una espera de red bloqueaba el trabajo interactivo

- **Archivos:** `performance/mod.rs` y `src-tauri/src/main.rs`.
- **Corrección:**
  - Hay una clase de admisión `Network` con su propio presupuesto (`network_waits < budget.network`), que no ocupa CPU ni almacenamiento.
  - `analyzeFiles` usa `acquire_network` para Tailscale, montajes y `fetch`/`pull`/`push`/`clone`.
  - En perfiles con 2 o más plazas, el trabajo no interactivo deja una libre para el interactivo.
  - El perfil Ligero sigue en 1/1/1, sin sobreasignación.
- **Pruebas** (también con `taskset -c 0,1`):
  - `a_slow_remote_operation_never_blocks_interactive_reads` (la base se colgaba más de 600 s)
  - `separate_budgets_respect_the_light_profile_limits`
  - `profiles_with_two_slots_keep_one_for_interactive_work`
- **Fases locales de Git (cierre):** archivo `git.rs`.
  - **El problema:** las operaciones remotas solo tenían una plaza de red. Git usaba sus valores por defecto: un hilo por núcleo en `index-pack` y `pack-objects`, 96 MiB de caché de deltas por hilo y, si la configuración global lo pedía, `checkout.workers` paralelo. Todo eso quedaba fuera del presupuesto, también en Ligero.
  - **Límites:** cada invocación remota recibe `-c` con valores del presupuesto efectivo:
    - `pack.threads` e `index.threads` = CPU del perfil menos una, con mínimo 1. Ligero, o cualquier perfil bajo presión, usa 1.
    - `checkout.workers=1`.
    - `core.deltaBaseCacheLimit` y `pack.windowMemory` (por hilo) y `pack.deltaCacheSize` (total): 32 MiB con un hilo, 64 MiB con más. Los valores por defecto de Git son 96 MiB por hilo, sin límite y 256 MiB.
    - `fetch.parallel=1`.
    - Prioridad `nice 5` (`pre_exec` con `setpriority`).
  - **Clonación en dos fases:** `clone --no-checkout` con la plaza de red; después, `checkout` con una plaza **local** de almacenamiento, como cualquier análisis. Un repositorio vacío, o con HEAD remoto sin rama, no extrae nada, igual que `git clone`. Si se cancela mientras espera la plaza, nada se escribe y el mensaje explica que hay que borrar la carpeta y volver a clonar.
  - **Pull:** el `merge --ff-only` que reescribe el árbol también espera una plaza local. `fetch` y `push` no escriben el árbol de trabajo.
  - **Defecto previo encontrado y corregido:** el pull fallaba siempre con «Cambió el repositorio durante fetch» si la rama seguida tenía commits nuevos. La huella `review` incluía `# branch.ab`, y el propio fetch actualiza `origin/rama` y con ello esa cuenta (comprobado con `git status --porcelain=v2` antes y después). Ahora la huella excluye solo esa línea; sigue cubriendo HEAD, rama, upstream, índice y árbol.
  - **Prueba:** `remote_operations_keep_their_local_work_within_the_profile`. Usa un repositorio desnudo con deltas, alcanzado por un «ssh» local (`GIT_SSH_COMMAND`) y sin red. En Ligero comprueba:
    - La clonación descarga y luego espera la plaza local sin escribir archivos. La cancelación en esa espera no escribe nada.
    - El pull espera la plaza local antes de reescribir. El push llega al servidor.
    - Con `GIT_TRACE2_CONFIG_PARAMS`, cada `index-pack`, `checkout`, `merge` y `pack-objects` locales ven `pack.threads=1`, `checkout.workers=1`, `core.deltaBaseCacheLimit=32m` y `pack.windowMemory=32m`.
    - El proceso hijo corre con `nice` +5 respecto al explorador.
  - **Prueba de regresión:** quitar los límites, la clonación en dos fases o la corrección de la huella hace fallar la prueba en el punto correspondiente (`h5-regresion-*.log`).
- **Riesgos residuales:**
  - Los hilos de `index-pack` mientras se descarga no ocupan una plaza de CPU. Por diseño, la plaza de red no bloquea miniaturas ni vistas previas. Están acotados (1 hilo en Ligero), no contabilizados.
  - `nice` no reduce la E/S. No se usa `ionice` porque la clase inactiva podría bloquear la extracción indefinidamente en un disco ocupado.
  - En Ligero, una extracción larga ocupa la única plaza local, como cualquier otro análisis en ese perfil.
  - La reserva reduce un poco la concurrencia no interactiva en los perfiles Equilibrado y Máximo.

### H6 · El filtro de secretos dejaba pasar formatos comunes

- **Archivos:** `intelligence/privacy.rs` (nuevo), `intelligence.rs`, `intelligence/documents.rs`, `lib.rs`, `frontend/intelligence.js` y `bridge.js`.
- **Corrección, filtro de contenido:** se comprueba antes de guardar en SQLite y antes de enviar al proveedor de embeddings. Cubre:
  - Asignaciones en variables de entorno, shell, Docker, JSON, YAML, TOML, INI y código.
  - Contraseñas con prefijo y cabeceras `Authorization`.
  - URL con credenciales y cadenas de conexión.
  - Opciones de línea de órdenes (`--password=`, `curl -u`, `mysql -p`, `sshpass`).
  - Claves PEM, OpenSSH, PGP y PuTTY.
  - Tokens con formato conocido.
  - Exportaciones de gestores de contraseñas, `.netrc` y hashes.
- **Corrección, filtro de nombres:**
  - Ocultos (`.env`, `.ssh`, `.git`…).
  - Fragmentos como `token`, `secret`, `vault` o `tfstate`.
  - Prefijos `id_rsa`…
  - Extensiones de claves y almacenes (`pem`, `kdbx`, `p12`…).
- **Índices anteriores:** los índices de texto y semánticos guardan `user_version = FILTER_VERSION` (2).
  - Uno anterior se purga antes de usarse: `DELETE` con `secure_delete`, `VACUUM` y borrado de archivos.
  - Una búsqueda pide reconstruirlo; una construcción empieza desde cero.
  - «Eliminar índice» usa la misma purga, también con archivos dañados.
- **Interfaz:** la sección «Qué no se indexa» muestra los criterios y advierte que la detección es heurística.
- **Pruebas:**
  - 40 formatos positivos y 27 negativos. El filtro anterior dejaba pasar **38 de 40**.
  - Nombres sensibles.
  - `secrets_in_documents_never_reach_the_text_index`, que revisa los bytes del archivo SQLite.
  - `indexes_written_with_the_previous_filter_are_purged_before_use`
- **Riesgos residuales:**
  - Un secreto en un formato desconocido o partido en varias líneas puede indexarse.
  - En SSD o sistemas de archivos con copia en escritura pueden quedar bloques antiguos fuera del control de SQLite.
  - Cambio de comportamiento: ya no se aceptan raíces de índice dentro de carpetas ocultas.

### H7 · El tráfico por loopback no probaba que el servicio fuera Ollama

- **Archivos:** `intelligence/identity.rs` (nuevo), `intelligence/semantic.rs`, `intelligence.rs`, `lib.rs`, `frontend/intelligence.js` y `bridge.js`.
- **Corrección:** antes de cada petición, también entre lotes, se lee `/proc/net/tcp{,6}`. Sin privilegios, se identifica quién escucha en 127.0.0.1:11434, `0.0.0.0`, `::` o `::ffff:127.0.0.1`.
- **Se acepta sin preguntar:**
  - Un proceso del propio usuario cuyos descriptores contienen el socket y cuyo ejecutable se llama `ollama`, pertenece a root y no es modificable por grupo u otros (tampoco su carpeta). Por ejemplo, un paquete del sistema.
  - La cuenta de sistema `ollama` dentro de `system.slice/ollama.service`.

  Coincidir en UID no basta.
- **Se pide consentimiento:**
  - Túneles SSH, proxys o binarios en el home.
  - `docker-proxy` de root, otras cuentas o procesos ocultos.

  La interfaz muestra quién escucha y el consentimiento vale para una tarea y para ese socket exacto. Si cambia el inodo o el proceso, caduca.
- **Pruebas:** 7 con `/proc` simulado (usuario, túnel, binario modificable o reemplazado, socket compartido, servicio, root, otras cuentas, direcciones) y 1 con `/proc` real.
- **Reproducción de extremo a extremo:** `an_unidentified_loopback_listener_receives_no_request`.
  - Con la base, el servicio falso recibió 1 petición (`h7-antes.log`).
  - Ahora no recibe ninguna.
- **No ejecutado:** `semantic_models_never_share_vectors_and_removal_erases_processed_data`, adaptado para dar consentimiento al fixture. Necesita el espacio de red privado de `scripts/test-local-embeddings.py`.
- **Vinculación a la conexión (cierre):**
  - **El problema:** se identificaba al proceso que escuchaba y después se conectaba. Entre ambos pasos, el oyente podía cambiar: otro programa podía tomar el puerto con `SO_REUSEADDR` tras la salida de Ollama. Coincidir en nombre, UID o loopback no prueba quién atiende **esa** conexión.
  - **Ahora:**
    - `semantic.rs` habla HTTP/1.1 por su propio `TcpStream` en lugar de `curl`.
    - Tras conectar y **antes de escribir nada**, `identity::bind` busca en `/proc/net/tcp{,6}` el extremo aceptado de esa conexión: estado `01`, local `127.0.0.1:11434` y remoto con el puerto local propio.
    - Exige que lo tenga un proceso ya identificado, o la cuenta consentida si es de otra cuenta.
    - Espera hasta 1 s a que el servidor llame a `accept()`. Si no puede confirmarlo, no envía nada y lo dice: «No se envió ningún fragmento».
    - La respuesta se lee con límite de 2 MiB, plazos de 200 ms con sondeo de cancelación y 60 s en total. Se rechazan redirecciones, `Content-Length` incoherente y `chunked` truncado.
  - **Pruebas nuevas:**
    - `each_connection_must_be_served_by_the_identified_program`: sustitución por `ssh`, socket compartido, otra cuenta, conexión no aceptada y no encontrada.
    - `the_service_and_accepted_listeners_stay_bound_to_their_owner`: servicio por tcp6 mapeado y túnel consentido.
    - `a_listener_replaced_after_identification_receives_no_fragment`: un servidor real, identificado y consentido, atiende una petición; después un impostor (python3 con `SO_REUSEADDR`) toma el puerto. La petición de embeddings falla antes de escribir y el impostor recibe **0 bytes**.
    - Sin `bind`, la última prueba falla (`h7-conexion-antes.log`); con `bind`, aprueba (`h7-conexion.log`).
  - **Qué no es:** reduce el riesgo, **no es autenticación fuerte**. Root, o el propio usuario si controla el proceso de Ollama, pueden atender la conexión con código propio. Un proceso que comparte el socket aceptado (por herencia) se acepta si es el identificado.
- **Riesgos residuales:**
  - Código malicioso del mismo usuario puede lanzar el `ollama` del sistema con su propio entorno. Ese código ya puede leer los archivos directamente.
  - Con `hidepid` en `/proc`, el servicio del sistema no se identifica y se pide consentimiento.

### H8 · Versión y trazabilidad

- **Estado:** `0.12.0-rc.1` en `package.json`, `package-lock.json`, `src-tauri/Cargo.toml` y `tauri.conf.json`. El núcleo pasa a `0.7.0`.
- **Commit incrustado:**
  - `build.rs` lo lee de `TANATL_COMMIT` o de `git rev-parse`, con el sufijo `-modificado` si el árbol tiene cambios.
  - Lo muestran `tanatl --version`, Ajustes y `appInfo`.
- **Política:** documentada en `docs/VERSIONES.md`. Para pacman es `pkgver=0.12.0rc1`.
- No se crearon ni cambiaron etiquetas.

### H9 · La sincronización en la nube no conservaba lo reemplazado ni frenaba borrados masivos

- **Archivos:** `cloud/backups.rs` (nuevo), `cloud.rs`, `frontend/cloud-sync.js` y `bridge.js`.
- **Copias:**
  - Cada ejecución, no solo la primera, usa `--backup-dir1` en `copias/<UTC>-xxxx`. Las versiones locales reemplazadas o eliminadas quedan ahí.
  - Si no se guardó nada, la carpeta se retira.
  - Si la ejecución falla, la copia se conserva.
- **Simulación:**
  - `cloudPreview` ejecuta el mismo `bisync --dry-run` y resume, por lado, lo que se eliminaría o reemplazaría.
  - La interfaz la muestra antes de cada sincronización manual.
- **Borrado masivo:**
  - Con más de 20 eliminaciones, o si la simulación se recorta, una ejecución automática se detiene y una manual sin confirmar se rechaza.
  - El historial lo registra como `blocked`.
  - Se conserva `--max-delete 50` de rclone, que en bisync es un porcentaje.
- **Historial:** acotado a 200 entradas.
- **Retención:** 30 días por defecto, aplicada tras cada ejecución correcta. Nunca borra la copia más reciente.
- **Cambiar la retención:** al reducirla se listan las copias afectadas y se pide confirmación antes de borrarlas.
- **Límite de espacio:** solo avisa (1024 MB por defecto) y no borra.
- **Restaurar:** pasa por `Transfers.start`, con conflictos y sin sobrescritura silenciosa.
- **Eliminar una copia:** pide confirmación.
- **Prueba:** `later_syncs_keep_replaced_files_and_stop_mass_deletions`, sobre `rclone serve webdav` desechable con carpetas temporales. No se usaron cuentas reales.
  - Con la base, la versión reemplazada no era recuperable y la ejecución automática borró 25 de 60 archivos sin confirmación (`h9-antes.log`).
  - Ahora ambos casos están protegidos.
  - Además, 3 pruebas unitarias.
- **Entre la simulación y la ejecución (cierre):** archivos `cloud.rs`, `cloud/backups.rs` y `frontend/cloud-sync.js`.
  - **Confirmación ligada al plan:**
    - `cloudPreview` guarda el plan mostrado y devuelve un **token** de un solo uso.
    - `cloudRun` ya no acepta un `true`. Toda ejecución posterior a la primera vuelve a simular justo antes de ejecutarse.
    - Una ejecución manual solo continúa si cada eliminación y reemplazo, por lado y por nombre, ya estaba en el plan confirmado. Los archivos nuevos no requieren confirmación porque no se pierde nada.
    - Si algo cambió, no se ejecuta nada: devuelve `planChanged` con el plan nuevo y otro token, y la interfaz vuelve a preguntar con el motivo, hasta 3 rondas.
    - Una lista truncada solo vale si es idéntica a la aprobada.
  - **Automáticas:** se detienen si el plan es masivo o truncado, como antes.
  - **Ejecuciones que no terminaron (defecto encontrado):**
    - Tras un error crítico, rclone renombra los listados (`.lst` → `.lst-err`); tras una interrupción, quedan `.lst-new`.
    - En ese estado, `--dry-run --recover` informó un plan **vacío**, mientras la ejecución real reconstruía desde `.lst-old` y aplicaba un reemplazo y un borrado.
    - Una automática habría saltado así el umbral de borrado masivo.
    - Ahora `finished()` detecta ese estado:
      - Las automáticas se detienen **sin llamar a rclone**, con el aviso «La sincronización anterior no terminó…».
      - Las manuales piden confirmar «Reanudar sincronización». Esa confirmación lleva un token propio y explica que la simulación no puede mostrar los cambios.
  - **Después de ejecutar:**
    - El registro real se compara con su simulación. Si cambió archivos que no aparecían, el historial lo anota (`diverged`, con los nombres) y se **pausa la automática** de esa carpeta, con un aviso para revisar «Copias e historial».
  - **Antes de ejecutar:**
    - Se comprueba el espacio libre (statvfs) para las copias. Si la carpeta local está en otro sistema de archivos que las copias, se suma el tamaño de lo que se reemplazará o eliminará. Siempre se exige un margen de 64 MiB.
  - **Fallos y recuperación** (con rclone 1.76 sobre WebDAV desechable):
    - Si no se puede crear la carpeta de copias, no se ejecuta nada.
    - Si rclone no puede mover una versión a la copia, aborta sin tocar nada («not deleting files as there were IO errors»). El mensaje ya no dice «vuelve a vincularlas» sino «se detuvo sin terminar… vuelve a sincronizar manualmente», porque `--recover` suele poder reanudar.
    - Solo si faltan los listados («cannot find prior») se pide volver a vincular. La primera sincronización tras vincular de nuevo conserva en copias las versiones locales reemplazadas.
  - **Interrupciones:**
    - `rclone` muerto con `kill -9` deja su lock hasta 5 minutos. Ahora, con la concesión del par, se retira un lock cuyo PID ya no es rclone; uno vivo o ilegible se conserva.
    - El `.partial` que deja una descarga interrumpida se sincronizaba después como archivo nuevo (comprobado). Ahora se excluye `*.<8 hex>.partial`, el patrón exacto de rclone; un `.partial` legítimo con otro formato se sigue sincronizando.
  - **Pruebas nuevas:**
    - `approved_plans_are_rechecked_and_runs_fail_safely`, sobre `rclone serve webdav` desechable, recorre:
      - borrados y reemplazos nuevos tras aprobar;
      - token caducado;
      - falta de espacio;
      - carpeta de copias no creable;
      - copia no escribible;
      - cambio entre la última simulación y la ejecución (divergencia y pausa);
      - `kill -9` en plena descarga y reanudación sin `.partial`;
      - automática detenida tras un fallo;
      - reanudación confirmada;
      - pérdida de listados y revinculación.
    - Unitarias: `only_deletions_and_replacements_the_user_saw_are_approved`, `backups_need_room_for_what_they_copy` y `only_locks_of_finished_rclone_runs_are_released`.
    - Interfaz: `scripts/check-cloud-sync.mjs` (token, reconfirmación, rechazo, reanudación y carpetas que no dejan de cambiar).
    - Sin la detección de ejecuciones no terminadas, la prueba falla porque la reanudación tras `kill -9` se ejecuta sin preguntar. La interfaz falla si envía `true` en lugar del token.
    - Tres repeticiones seguidas estables (`h9-estable-*.log`).
- **Riesgos residuales:**
  - **Del lado de la nube, la protección depende del proveedor.** Tanatl no crea copias en la cuenta: recuperar un archivo borrado o reemplazado en la nube depende de la papelera y del historial de versiones del servicio. La interfaz lo dice en cada confirmación.
  - Entre la última simulación y la ejecución quedan milisegundos sin cubrir. Si en ese intervalo cambia algo, se aplica, pero el historial lo registra y la automática se pausa. Del lado local, las versiones quedan en copias.
  - Las sincronizaciones listan dos veces (simulación y ejecución).
  - Es conservador: si el registro real supera el límite de lectura y no coincide con la simulación, cuenta como divergencia y pausa la automática.
  - No se ejecutó la prueba ignorada `bisync_with_disposable_webdav_account` con `NextcloudFixture`.

### H10 · CSP con manejadores en línea y puente completo

- **Archivos:**
  - Nuevos: `frontend/escape.js`, `frontend/delegation.js` y `scripts/check-delegation.mjs`.
  - Modificados: `explorer.html`, `photos.html`, `check-frontend.mjs` y `tests/smoke.js`.
- **Hecho:**
  - `escAttr` y `esc` están en un único módulo compartido por las dos páginas.
  - **Todos** los manejadores que interpolaban rutas, nombres o índices (en `explorer.html` y `photos.html`) pasaron a atributos `data-on-*` con argumentos `data-*` escapados con `escAttr`.
  - Para conservar el orden de los manejadores en línea, la delegación se engancha al documento y a cada panel antes que sus propios oyentes. También respeta `stopPropagation`. Así se evita, por ejemplo, una doble transferencia al soltar en una carpeta.
  - `check-delegation.mjs` comprueba el orden, `stopPropagation`, los contenedores, los errores y los nombres hostiles. `check-frontend` exige que no quede ningún `on*="…${…}"`.
- **Cierre:**
  - Los 84 manejadores estáticos (65 del explorador y 19 de Fotos) pasaron a `data-on-*` con acciones registradas.
  - La delegación cubre `click`, `dblclick`, `contextmenu`, `auxclick`, arrastre, `change`, `input` y `keydown`. Conserva el orden, `stopPropagation`, `return false` (cancela la acción por defecto) y la inercia de los controles deshabilitados. No hay `eval` ni `new Function`.
  - `network-view.js` retira la acción delegada cuando reasigna `onclick`, para no ejecutar dos veces.
  - `tauri.conf.json`: `script-src-attr 'none'`. Las demás directivas no cambian.
- **Comprobaciones automáticas:**
  - **`check-delegation.mjs`:**
    - Recorre todo `frontend/` y rechaza atributos `on*` estáticos o construidos en plantillas, `setAttribute('on…')`, `eval`, `new Function`, temporizadores con texto y `javascript:`.
    - Exige que cada acción usada esté registrada en su página y con un tipo delegado.
    - Compara la CSP directiva por directiva, sin CSP en `meta`.
  - **Smoke en la app real:**
    - Instala un `MutationObserver` que falla si aparece cualquier atributo `on*` en el DOM y un oyente de `securitypolicyviolation`.
    - Prueba que WebKitGTK bloquea un `onclick` insertado.
    - Ejercita ordenación, búsqueda, barra de direcciones, diálogo de red (Enter, clic interior y fondo), atajos en Ajustes y, en Fotos, zoom, información, doble clic a pantalla completa y flechas sin propagar.
- **IPC:**
  - Las ventanas `photos-*` ya tienen una lista cerrada de métodos (`calls_allowed`).
  - Las del explorador acceden a toda la superficie porque la usan.
  - Para estrechar el puente propongo solicitudes tipadas por comando (H20).

### H11 · El diario sin identidades no avisaba

- **Archivos:** `transfers.rs`, `frontend/transfers.js` y `transfers.css`.
- **Corrección:** si `Ledger::prepare` falla, la transferencia sigue y muestra un aviso (`notice`, sin marcarla como fallida): no podrá reanudarse sola y quedará en revisión.
- **Prueba:** `a_job_without_identities_says_it_cannot_resume_by_itself`.

### H16 · La confianza Git no mostraba hooks ni programas

- **Archivos:** `git/trust.rs`, `git.rs` y `frontend/git-panel.js`.
- **Corrección:**
  - `gitTrust {review:true}` enumera los hooks ejecutables (sin `.sample`, respetando `core.hooksPath`) y las claves que ejecutan programas: `filter.*`, `diff.*.command`/`textconv`, `merge.*.driver`, `credential.helper`, `core.sshCommand`, `gpg.program`, alias con `!`, pager, editores y fsmonitor. También señala `includeIf`.
  - Autorizar exige la huella exacta de esa lista. Si cambian hooks o configuración entre la revisión y la confirmación, se rechaza.
  - El diálogo explica que un `includeIf` por rama puede retirar la autorización.
- **Prueba:** `authorizing_lists_hooks_and_programs_and_binds_to_that_listing`.

### H14 · La memoria de `Snapshot` no tenía tope

- **Archivos:** `file_operations.rs`, `performance/mod.rs` y `test_support.rs`.
- **Por qué no es incremental todavía:** la verificación compara el árbol completo después de copiar. `remove_snapshot` borra solo los nombres verificados y la retirada del origen vuelve a capturarlo entero. Procesar por carpetas exige rehacer esas tres fases con un registro en disco, y no es una corrección acotada. Se añadió un **límite seguro** sin reducir lo que se verifica.
- **Defecto grave encontrado al medir:**
  - `attributes()` truncaba un búfer de 64 KiB por cada atributo extendido y lo guardaba **con su capacidad**.
  - Medido: 66 658 B por archivo con un solo atributo de 8 bytes.
  - En un sistema con SELinux, donde todos los archivos tienen `security.selinux`, 100 000 archivos ocupaban unos 6,6 GB por captura, y una transferencia mantiene hasta tres.
  - Ahora cada valor se guarda con su tamaño exacto, desde un único búfer de lectura.
- **Menos memoria:** la tabla de enlaces duros guardaba la ruta de destino de **cada** archivo. Ahora solo guarda los que tienen `nlink > 1`. Un enlace creado durante el recorrido cambia `nlink` y `ctime`, y las comprobaciones lo detectan como hasta ahora.
- **Contabilidad:** cada captura (`Walk`) suma:
  - por entrada, su nodo en el mapa del padre (con nodos de B-tree a medio llenar) y su nombre;
  - un nodo completo por carpeta no vacía y por mapa de atributos;
  - atributos, destinos de enlace y enlaces duros rastreados;
  - el listado transitorio de cada carpeta, dos veces mientras se compara.
- **Límite:**
  - Una dieciseisava parte de la memoria física o del límite del cgroup, lo menor, entre 64 MiB y 1 GiB, menos los búferes de trabajo (256 KiB).
  - Se calcula una vez por proceso. Así, un árbol que cupo en la primera captura cabe en las verificaciones posteriores; no depende de la memoria libre del momento.
  - En IdeapadS81 (`MemTotal` 15 512 668 kB) son unos 946 MiB por captura: del orden de 1,6 millones de entradas, a unos 600 B cada una.
- **Al superarlo:** la captura falla con «La carpeta tiene demasiados elementos para verificarla de una vez: su registro necesitaría más de N MB de memoria. Procesa sus subcarpetas por separado». Los llamadores lo tratan como cualquier error de captura: se limpia el staging, no se publica nada y no se retira ni se borra el original.
- **Prueba:** `snapshot_memory_is_accounted_and_large_trees_are_refused_safely`, con un asignador de pruebas que cuenta bytes y bloques por hilo.
  - Formas: carpetas con nombres largos, enlaces, un enlace duro y un atributo por archivo; 5 000 entradas planas; 200 niveles de profundidad; con copia y solo verificación.
  - Lo contabilizado cubre lo medido en todas (1,15× a 1,25×). El pico también, más los búferes de trabajo.
  - Con la mitad del límite, copiar, mover y borrar de forma permanente se rechazan con el mensaje, sin publicar nada, y el original verifica idéntico.
  - Con el búfer de atributos anterior, la prueba falla: 120 MB medidos frente a 2,6 MB contabilizados (`h14-regresion.log`).
- **Mejora estructural pendiente:**
  - Capturar y verificar por carpeta, con un registro en disco de huellas (`dev`, `ino`, `ctime`, tamaño y hash) en lugar del árbol en memoria.
  - Una transferencia mantiene hasta tres capturas simultáneas (origen, copia y nueva lectura del origen); compararlas en flujo reduciría el pico a una.

### H12, H13, H15 y H18–H20 · Pendientes y documentados

| Id | Estado | Detalle |
| --- | --- | --- |
| H12 | Sin cambios | Siguen las escrituras con `fsync` bajo los cerrojos. La solución propuesta conserva la durabilidad del diario: preparar fuera del cerrojo y usar un diario por anexión con `fsync` agrupado. |
| H13 | Sin cambios | Sigue `keep_alive: 0`, la transacción única y el aborto por presión. Requiere medir con Ollama real, no disponible en IdeapadS81. |
| H14 | Corregido con límite; mejora estructural pendiente | Ver la sección H14. |
| H15 | Sin cambios | Los archivos dispersos se materializan y no se usan reflinks. Es el coste aceptado de la verificación. |
| H18 | Sin cambios | Tras un corte de energía, la recuperación pasa a revisión. No hay ensayo físico de corte. |
| H19 | Sin cambios | Siguen el monitor de recursos cada 10 s y el sondeo de red. |
| H20 | Parcial | Se eliminó la duplicación de escape y los manejadores en línea. `backend_call` sigue como cadena de `if`, siguen los `lock().unwrap()` y los archivos heredados de Electron. Propuesta: solicitudes tipadas por comando y un `Mutex` que no envenene, en una rama propia. |

## Interfaz real

Se usó `npm run build:debug` (frontend incrustado) y después `scripts/smoke.py` con `FLUENT_BINARY` y archivos temporales. No se usaron documentos personales.

| Ejecución | Resultado | Registro |
| --- | --- | --- |
| Fase anterior: smoke normal | `ok`, 208 comprobaciones | `smoke-fase2.log` |
| Fase anterior: 100 000 entradas, 2 CPU | `ok`, 208 comprobaciones | `smoke-100k-2cpu.log` |
| **Cierre: smoke normal** (12 000 entradas, 12 CPU, perfil Máximo) | `ok`, **225 comprobaciones** | `final-smoke.log`, `smoke-final/smoke.json` |
| **Cierre: 100 000 entradas**, `taskset -c 0,1` (perfil Ligero) | `ok`, **225 comprobaciones** | `final-smoke-100k-2cpu.log`, `smoke-final-100k/smoke.json` |

El smoke recorre la barra lateral, las ventanas nuevas, el panel dividido, la red, los menús contextuales, el arrastre, las transferencias y el cierre por el botón real. Todos esos elementos usan ahora la delegación. Las 17 comprobaciones nuevas cubren:

- la sonda que demuestra que WebKitGTK bloquea un `onclick` con la CSP entregada;
- la vigilancia del DOM sin atributos `on*` ni acciones sin registrar, y la ausencia de violaciones CSP;
- los controles delegados del explorador y de Fotos.

La sincronización en la nube no se ejercita en el smoke (requiere cuenta). Su interfaz se comprueba con `check-cloud-sync.mjs` y su backend con rclone y WebDAV desechables.

## Benchmarks

Condiciones iguales a las de `informe-consolidacion-0.11.0.md`: tmpfs, 100 000 entradas y dos CPU. Es una sola ejecución en otra sesión, así que las diferencias pequeñas no son significativas.

| Operación (ms) | 0.11.0 | 0.12.0-rc.1 (fase anterior) | 0.12.0-rc.1 (cierre) |
| --- | ---: | ---: | ---: |
| Primera página | 104 | 93 | 87 |
| Listado completo | 2 766 | 2 467 | 2 356 |
| Miniatura | 19 | 20 | 18 |
| Búsqueda de texto | 452 | 404 | 402 |
| Índice FTS5 / consulta | 52 / 51 | 51 / 51 | 51 / 51 |
| Huellas de imágenes | 51 | 51 | 51 |
| Copiar y verificar 8 MiB | 441 | 386 | 383 |
| Convertir una imagen | 102 | 102 | 102 |
| Mover mediante una regla | 58 | 58 | 60 |

La contabilidad de memoria de `Snapshot` (H14) no cambia de forma apreciable la copia verificada.

**Otros benchmarks**

- `benchmark-conversion.py` mide FFmpeg, que no cambió, y no se repitió.
- `benchmark-embeddings.py` necesita Ollama, que no está instalado, y no se ejecutó.
- `benchmark-windows.py` y `benchmark-folders.py`, que miden la memoria por ventana, no se repitieron.

La durabilidad del diario no se tocó. Todas las sincronizaciones en la nube posteriores a la primera añaden un listado de simulación por ejecución (H9).

## Qué no se ejecutó o queda pendiente

- **Ignoradas con motivo** (10): Ollama real y su benchmark, red privada de embeddings, PDF en bubblewrap, dos con cuentas Google reales, `NextcloudFixture`, servidor SMB anunciado, Samba aislado, SSHFS aislado y el espacio de montaje privado de recuperación.
- **Omitidas por herramientas** (2): `real_office_converts_pdf` y `real_office_exports_calc`, por falta de LibreOffice y bubblewrap.
- **No repetidos:** `benchmark-conversion.py`, `benchmark-embeddings.py` (sin Ollama), `benchmark-windows.py` y `benchmark-folders.py`.
- **CI en GitHub (H3):** sin ejecutar; requiere autorización.
- **Parche H2 del repositorio público:** preparado en `target/claude-fix/main-seguridad-git-da1078d.patch`, **sin publicar**.
- **Pendientes de diseño:** H12, H13, H15, la parte arquitectónica de H20 y la captura incremental de H14.
- No se descargaron modelos ni se instalaron herramientas. No hubo commits, push, publicaciones ni etiquetas, y la copia de `completa` no se sincronizó (requiere el commit de Codex).
