# Hallazgos de la auditoría independiente de RC1

- **Alcance:** `269df56..079fd07` (48 commits). Build RC1 en `a66260d`, versión `0.12.0-rc.1`.
- **Fecha:** 2026-12-13.
- **Entorno:** contenedor Ubuntu 24.04, rustc 1.97.0 y Node 22.23.5. Worktrees desechables y fixtures temporales. No se usaron servidores ni archivos del propietario.

## Clasificación

- **P0:** pérdida o corrupción de datos, o compromiso de credenciales. Bloquea todo.
- **P1:** bloquea una función principal en una plataforma objetivo, o es un riesgo de seguridad relevante.
- **P2:** defecto real con impacto limitado, o regresión funcional.
- **P3:** mejora, deuda o riesgo menor.

## Estado de cada hallazgo

- **Confirmado (dinámico):** reproducido con una prueba aislada.
- **Confirmado (estático):** se deriva sin ambigüedad del código, pero no se ejecutó.
- **Hipótesis:** plausible y sin verificar.

## Resumen

| ID | Prioridad | Estado | Origen | Título |
| --- | --- | --- | --- | --- |
| AUD-01 | **P1** | Confirmado (fuente upstream) | Preexistente (0.2.0) | Toda escritura en SSHFS < 3.7.7 falla con EINVAL; Debian 13 trae 3.7.3 |
| AUD-02 | **P2** | Confirmado (dinámico) | Regresión `8a5880e` | La extracción integrada deja archivos en 0600 y carpetas en 0700, y pierde el bit de ejecución |
| AUD-03 | **P2** | Confirmado (estático) | `93f3633` / `1cf10be` | Una conexión en curso puede dejar un montaje nuevo de un perfil ya eliminado |
| AUD-04 | **P2** | Confirmado (estático) | `4364431` | El trabajador de libarchive aísla recursos pero no es un sandbox, y el CI ordinario no lo prueba |
| AUD-05 | **P2** | Confirmado (estático) | `62ef451` | `deb.sh`/`stage.sh` empaquetan cualquier binario existente sin verificar versión ni commit |
| AUD-06 | P3 | Confirmado (estático) | `62ef451` | PKGBUILD descarga dependencias en `build()` y no fuerza el lockfile |
| AUD-07 | P3 | Confirmado (estático) | `92d25d4` | Smoke nativo, build de producción y `cargo audit` sólo corren con `workflow_dispatch` |
| AUD-08 | P3 | Confirmado (dinámico) | Preexistente | `netServerSave` guarda el secreto en el llavero antes de validar el límite: queda huérfano |
| AUD-09 | P3 | Confirmado (estático) | Preexistente, mitigado en parte | `netUnmount` sólo consulta transferencias, no tareas de herramientas como la extracción |
| AUD-10 | P3 | Confirmado (estático) | `93f3633` | Un diario de red dañado bloquea toda la Red sin vía de recuperación en la interfaz |
| AUD-11 | P3 | Hipótesis | `93f3633` | La recuperación pendiente al arrancar puede retrasar el inicio hasta 15 s (llavero) |
| AUD-12 | P3 | Confirmado (estático) | `0a98297` | Las automatizaciones pueden esperar indefinidamente bajo carga interactiva sostenida |
| AUD-13 | P3 | Confirmado | Documentación | `FINAL_REPORT.md` dice que `main` quedó intacta; hoy `origin/main == 079fd07` |
| AUD-14 | P3 | Confirmado (dinámico) | `62ef451` | El ejecutable entra en pánico sin pantalla y no tiene `--version`, así que no se puede verificar la versión del paquete |

No se encontró ningún P0.

---

## AUD-01 · P1 · SSHFS anterior a 3.7.7 rechaza toda publicación sin reemplazo

**Archivos:**
- `crates/explorer-core/src/file_operations.rs:514,961,1123,1244,1284`
- `files.rs:484,548`
- `history.rs:29`
- `actions.rs:392`
- `partial_copy.rs:183`
- `conversion.rs:459`
- `transfers/edits.rs:143`
- `transfers/layout.rs:216`

**Commit:** no lo introduce Astra. `RENAME_NOREPLACE` existe desde 0.2.0. Astra lo documentó en `README.md:160` y `docs/stabilization-v0.12/NETWORK_CONNECTIONS_FIX.md:33`.

**Evidencia:** fuente de `libfuse/sshfs`, clonada en un directorio aislado.
- `sshfs-3.7.3` (2022-05-26), `sshfs-3.7.5` y `sshfs-3.7.6` (2026-05-30): `sshfs_rename` hace `if(flags != 0) return -EINVAL;`.
- El soporte llega en el commit `f50180c` («accept RENAME_NOREPLACE in rename», 2026-10-23). La primera etiqueta que lo contiene es `sshfs-3.7.7` (2026-11-11), según `git tag --contains f50180c`.

**Reproducción:** en Debian 13 (sshfs 3.7.3), copiar, mover, renombrar, deshacer, extraer o convertir hacia un montaje SSHFS. El `renameat2` final devuelve EINVAL y la operación falla.

**Impacto:**
- No hay pérdida de datos: falla en cerrado y conserva el original. Lo comprobé en el flujo de publicación: `file_operations.rs:509-519` propaga el error.
- La escritura SSHFS queda inutilizable en la distribución objetivo (Debian 13) y en cualquier distribución estable con 3.7.3–3.7.6.
- Ni el DEB (`Suggests: sshfs`) ni el PKGBUILD (`optdepends sshfs`) expresan la versión.
- El mensaje al usuario es el texto de errno («argumento inválido»), no una explicación.

**Decisión de la auditoría: sí, hace falta una versión mínima.**
1. Declarar **SSHFS ≥ 3.7.7**, o una compilación de distribución con `f50180c` portado, como requisito para escribir.
2. Detectar la versión al montar (`sshfs --version`) y, en clientes anteriores, ofrecer navegación y lectura con un aviso en español, en vez del errno.
3. Traducir EINVAL de `renameat2(…, RENAME_NOREPLACE)` sobre `fuse.sshfs` a un mensaje específico.
4. **No** volver a `rename(2)` sin bandera ni a «comprobar y renombrar»: sería una sobrescritura insegura y queda descartado.
5. Alternativa que sólo se debe valorar con pruebas propias: en archivos regulares, `link(2)` + `unlink(2)`. Pasa por la extensión `hardlink@openssh.com` de sshfs, falla atómicamente con EEXIST y no reemplaza. No sirve para carpetas.

**Matiz (hipótesis, no verificada aquí):** incluso con 3.7.7, sin `follow_symlinks` la garantía depende de la búsqueda del kernel y de la semántica de `SSH_FXP_RENAME` del servidor. En OpenSSH, los no regulares se renombran con stat + rename, que no es atómico.

**Confianza:** alta.

---

## AUD-02 · P2 · La extracción integrada cambia los permisos del contenido

**Archivos:**
- `crates/explorer-core/src/actions/extract.rs:113-119`: archivos con `openat(..., 0o600)`.
- `extract.rs:123`: carpetas con `mkdirat(..., 0o700)`.
- No hay ningún `fchmod` posterior.

**Commit:** `8a5880e`, mantenido en `4364431`. Es una regresión: en `269df56` se usaban `bsdtar`/`zip::extract`, que respetan el modo del archivo.

**Evidencia (prueba aislada en un worktree aparte, sin integrar):** ZIP con `dir/script.sh` en 0755 y `other.txt` en 0644, extraído con `extract_all`:

```
AUDIT modes script=600 txt=600 dir=700 top=755
```

**Impacto:**
- Los scripts pierden el bit de ejecución.
- Los archivos extraídos en carpetas compartidas (Samba del usuario, carpetas de grupo) quedan ilegibles para otros.
- Es inconsistente: la carpeta contenedora queda en 0755 y su interior en 0700/0600.
- No es una vulnerabilidad (es más restrictivo), pero cambia el comportamiento que conocen los usuarios de Ark.

**Corrección mínima:**
1. Leer `archive_entry_perm` y aplicar `fchmod` tras `sync_all`, usando `perm & 0o777 & !umask` y sin setuid, setgid ni sticky.
2. En carpetas, aplicarlo al final, en orden inverso, para no perder escritura durante la extracción.
3. Mantener 0700 durante el staging.

**Confianza:** alta.

---

## AUD-03 · P2 · Montaje creado después de eliminar el perfil

**Archivos:**
- `crates/explorer-core/src/network_servers.rs`:
  - `333-340`: comprueba la época bajo `registry_lock`.
  - `345` y `350`: monta **sin** el candado.
  - `519` y `538-540`: vuelve a comprobar la época y devuelve `Err` sin desmontar.
  - `670` y `685`: el bucle de inicio de sesión sigue el mismo patrón.
- `crates/explorer-core/src/connections.rs:312` (suelta el candado), `331` (monta), `353-363` (detecta el cambio y devuelve `Err`).

**Commit:** `1cf10be` y `93f3633`.

**Evidencia:**
- La ventana entre la comprobación y el montaje no está protegida.
- La prueba `remove_during_ssh_handshake` (`sshfs.rs`, añadida en `4f48309`) sólo cubre un saludo que **falla** (cierra el socket). No cubre un montaje que termina bien después de la eliminación.
- La contraseña se obtiene antes (`open`, líneas 318-331) y puede venir del llavero antes de que `finish` lo limpie.

**Reproducción propuesta (no ejecutada: requiere un fixture SSH/GVfs):**
1. Usar un servidor SSH de prueba que retrase la respuesta de autenticación.
2. Llamar a `netServerOpen`.
3. Ejecutar `netServerRemove` mientras espera.
4. Liberar el servidor.
5. Resultado esperado hoy: `Err("Cambió el perfil…")` y, aun así, `netListMounted` incluye el montaje.

**Impacto:**
- Una conexión que el usuario acaba de eliminar aparece como montaje en «Este equipo», con credenciales leídas antes de la eliminación.
- No reaparece el perfil ni se pierden datos.
- La ventana es estrecha, pero el autoinicio (`login`) la recorre sin intervención del usuario.

**Corrección:** si la época cambió y el montaje no existía antes de la llamada (comparar con `list_mounted`/`mounted_snapshot` previos), desmontarlo bajo `network_lifecycle` y con la admisión de transferencias. Si no se puede, avisar explícitamente. No hace falta retener el candado durante la E/S remota.

**Confianza:** media-alta. La lógica es inequívoca; falta la reproducción dinámica.

---

## AUD-04 · P2 · El trabajador de libarchive no es un sandbox y el CI ordinario no lo prueba

**Archivos:**
- `crates/explorer-core/src/actions/extract/worker.rs:10-14`: `ISOLATE` sólo se activa al llamar `archive_worker`.
- `worker.rs:38-43`: únicamente `RLIMIT_AS` de 1,5 GiB.
- `worker.rs:58-64`: `/proc/self/exe --tanatl-internal-extract`.
- `actions/extract.rs:149-154`.
- `src-tauri/src/main.rs:626`.

**Commit:** `4364431`.

**Evidencia:**
- El hijo corre con los mismos privilegios y acceso al sistema de archivos que Tanatl. No hay seccomp, Landlock, espacios de nombres ni `no_new_privs`.
- Si `libarchive` tuviera un fallo de memoria, el código ejecutado podría escribir en todo el `$HOME`.
- `cargo test` del núcleo nunca recorre esta ruta, porque `ISOLATE` es false en las pruebas.
- Sólo la cubre el smoke nativo con el fixture `.archive-qa` (`scripts/smoke.py:115`, `tests/smoke.js:1514-1529`), que sólo corre con `workflow_dispatch` (`.github/workflows/ci.yml:86-108`).

**Impacto:**
- El aislamiento es de **recursos** (memoria, tiempo, cancelación, finalización del grupo de procesos), no de seguridad.
- Llamarlo «aislado» puede sobrestimar la protección.
- Una regresión en el protocolo padre-hijo (JSON de contabilidad, cwd) pasaría el CI de cada push.

**Recomendación (endurecimiento, no migración):**
- Documentarlo como aislamiento de recursos.
- Valorar Landlock (sólo escritura bajo el staging) y `no_new_privs` en el hijo.
- Añadir una prueba del núcleo que ejecute el trabajador real, por ejemplo con un binario de prueba que llame a `archive_worker()`, en el CI ordinario.

**Confianza:** alta.

---

## AUD-05 · P2 · El DEB puede etiquetar como RC1 un binario arbitrario

**Archivos:**
- `packaging/stage.sh:7-12`: toma `src-tauri/target/release/tanatl` tal como esté y sólo busca marcas QA.
- `packaging/deb.sh:9-11,20-31`: la versión sale de `package.json` del árbol actual, no del binario.

**Commit:** `62ef451`, ajustado en `c910c09` y `88d6cc2`.

**Evidencia:**
- `deb.sh` no compila.
- El binario no contiene la cadena de versión (`grep -ac 0.12.0-rc.1` = 0 en mi build).
- Ejecutarlo sin pantalla entra en pánico (AUD-14), así que tampoco se puede consultar.

**Impacto:** si `target/release` es de otro commit, de otra rama o de un build de depuración renombrado, el DEB se publica con la versión equivocada sin ningún aviso. La huella SHA-256 de `RELEASE_CHECKLIST.md` sólo identifica el binario de Astra, no lo liga al commit.

**Corrección:**
- Compilar dentro del script, o
- escribir en el build un archivo con commit, versión y SHA-256 y exigir que coincida, o
- incrustar la versión y el commit en el ELF (`--version` sin GTK).

**Confianza:** alta.

---

## AUD-06 · P3 · PKGBUILD no es hermético

**Archivo:** `packaging/arch/PKGBUILD:19-29`.

**Evidencia:**
- `build()` ejecuta `npm ci` y `npm run build` (`tauri build`), que descargan crates sin un `prepare()` con `cargo fetch --locked`.
- No hay `--frozen`/`--locked` en la compilación; `check()` sí usa `--locked`.
- `check()` ejecuta las pruebas de `src-tauri`, que pueden necesitar bus de sesión o pantalla (hipótesis).
- La propia documentación admite que no se compiló en Arch real (`makepkg --repackage --nodeps`, dependencias asumidas).

**Impacto:** reproducibilidad. En mi build de `a66260d`, `npm ci` + `npm run build` no modificaron ningún lockfile (`git status` limpio), pero nada lo impone.

**Corrección:**
- Mover las descargas a `prepare()` (`npm ci`, `cargo fetch --locked`).
- Compilar con `CARGO_NET_OFFLINE=true` o `--frozen`.
- Validar en un chroot Arch real.

**Confianza:** alta.

---

## AUD-07 · P3 · Comprobaciones críticas sólo bajo demanda

**Archivo:** `.github/workflows/ci.yml:86-123`.

**Evidencia:** los pasos de smoke nativo, build de producción, verificación de arnés y `cargo audit` llevan `if: github.event_name == 'workflow_dispatch'`.

**Impacto:** en cada push no se comprueban el trabajador de extracción (AUD-04), la ausencia del arnés QA en el binario de producción ni los avisos nuevos de RustSec. `cargo audit` sin `--deny warnings` tampoco falla por avisos `unsound`.

**Corrección:** ejecutar `cargo audit` (barato) en cada push y el smoke nativo al menos en `main` o de forma programada.

---

## AUD-08 · P3 · Secreto huérfano en el llavero (preexistente)

**Archivo:** `crates/explorer-core/src/network_servers.rs:433` (`wallet("store")`), antes de `update()` y del límite de 128 (línea 451).

**Commit:** ya estaba en `269df56` (líneas 364/382).

**Evidencia (prueba aislada con un `secret-tool` falso en el PATH):**

```
AUDIT error="Se alcanzó el límite de equipos guardados." secret-tool calls="store\n" profiles=128
```

**Impacto:** si falla el guardado (límite, ENOSPC o permisos), la contraseña queda en Secret Service sin perfil asociado y sin aviso. Hubo consentimiento para guardarla, así que no es una filtración, pero sí una credencial que nadie administra.

**Corrección:** validar el límite antes de tocar el llavero y, si `update` falla, ejecutar `clear_wallet` sólo cuando el perfil no existía antes.

---

## AUD-09 · P3 · Desmontaje durante tareas que no son transferencias

**Archivo:** `crates/explorer-core/src/lib.rs:275-297`. Sólo consulta `transfers.uses_path`.

**Commit:** preexistente. Mitigado en parte: la extracción ya es una tarea rastreada y cancelable (`src-tauri/src/main.rs:314-327`).

**Impacto:**
- Desmontar SMB/SSHFS mientras se extrae, se calcula un hash o se convierte hacia ese montaje hace fallar la tarea.
- Hipótesis: puede quedar `.tanatl-extraer-*` en el recurso remoto, porque `Drop` (`staging.rs:64-80`) ya no lo alcanza.

**Corrección:** incluir las rutas de las tareas activas en la admisión de `netUnmount`.

---

## AUD-10 · P3 · Un diario de red dañado bloquea la Red sin salida

**Archivo:** `crates/explorer-core/src/network_servers/removal.rs:28-44`.

**Evidencia:** la prueba `stale_requests_cannot_modify_a_recreated_account` escribe `{` en el diario y comprueba que `netServers` falla.

**Impacto:** es seguro (no adivina el estado), pero el usuario no tiene ningún camino en la interfaz para recuperar la Red. Hace falta un procedimiento documentado o una acción explícita de «revisar diario».

---

## AUD-11 · P3 · Hipótesis: la recuperación al arrancar puede bloquear el inicio

**Archivos:**
- `crates/explorer-core/src/lib.rs:108-112`: `registry_lock` dentro de `with_dirs`.
- `network_servers.rs:244-256`: `secret-tool clear` con plazo de 15 s.

Si quedó una eliminación pendiente con `wallet=true` y el llavero pide desbloqueo, el arranque espera hasta 15 s antes de mostrar la ventana. No se midió.

---

## AUD-12 · P3 · Espera sin límite de las automatizaciones

**Archivo:** `crates/explorer-core/src/performance/mod.rs:371-399`, función `try_automation`. Devuelve `None` si hay cualquier espera interactiva elegible.

**Impacto:** con actividad interactiva continua, una regla reintenta cada 30 s indefinidamente. No hay inanición *entre* reglas: `MAX_BURST` y `min_by_key` lo resuelven, y lo verifica la prueba `repeated_events_cannot_starve_other_rules_or_skip_backoff`. Es una decisión de diseño razonable para trabajo de fondo; conviene un plazo máximo o un aviso visible.

---

## AUD-13 · P3 · Documentación del estado de ramas desactualizada

**Archivo:** `docs/stabilization-v0.12/FINAL_REPORT.md:3`: «Se mantuvo intacta la rama principal».

**Evidencia:**
- `origin/main` apunta a `079fd07`.
- `astra/stabilization-v0.12` no existe en el remoto.
- Los 48 commits figuran con el mismo autor de git.
- David indicó que ya está en `main`.

**Impacto:** el informe de cierre ya no describe el estado real. Antes de distribuir, conviene registrar quién y cuándo integró a `main`.

---

## AUD-14 · P3 · El ejecutable no informa su versión

**Evidencia:**
- `tanatl --version` sin pantalla termina en pánico en `tao-0.37.2/src/platform_impl/linux/event_loop.rs:219`.
- No hay modo de línea de comandos que no inicialice GTK, salvo los indicadores internos.

**Impacto:** dificulta verificar paquetes (AUD-05) y diagnosticar en campo.

---

## Hipótesis descartadas (verificadas)

| Hipótesis | Resultado | Evidencia |
| --- | --- | --- |
| `saveCfg('networks')` desde una ventana obsoleta resucita accesos de un perfil eliminado | **Descartada** | `storage.rs:41-61` exige `registry_lock` y la igualdad exacta de la instantánea, incluida la época. `network_preferences` (`storage.rs:153-182`) no persiste `epoch`. Lo cubre la prueba `stale_requests_cannot_modify_a_recreated_account`. |
| Una caída entre etapas deja el diario inconsistente | **Descartada** (proceso; no corte de energía) | `finish` es idempotente: rehace la limpieza de accesos si el servidor sigue y luego lo retira. La prueba `process_death_and_write_errors_recover_every_boundary` (SIGKILL y ENOSPC simulado en las 6 etapas) pasó en mi ejecución. |
| `storage::save` no es durable | **Descartada** en diseño | Temporal en el mismo directorio, `sync_all`, `rename`, fsync del directorio y rechazo de destinos symlink (`storage.rs:185-210`). Un corte de energía real no se probó. |
| Se borraron los archivos de referencia de Electron (contra AGENTS.md) | **Descartada** | `3221b52` los movió a `docs/legacy-electron/`. |
| Las filas recicladas de Detalles (`9602d45`) usan rutas obsoletas | **Descartada** | `virtual-folders.js` lee `row.entry` en cada evento. Los atributos equivalen a la plantilla original. |
| Una regla eliminada o deshabilitada se reactiva por el marcador `waiting` | **Descartada** | `triggers.rs:180-213` sólo escribe si coinciden el id, la `revision` y `enabled == true`. Prueba `waiting_grant_survives_reopen_and_is_revoked_on_disable`. |
| Un archivo malicioso escapa del staging (`..`, absolutas, enlaces, especiales, duplicados) | **Descartada** | `extract.rs:91-141`: sólo `Normal`/`CurDir`, `NOFOLLOW` en cada componente, `O_EXCL`, rechazo de hardlinks, symlinks y especiales, y como máximo 64 componentes. La publicación usa `RENAME_NOREPLACE` (`actions.rs:380-399`). |
| Los límites sólo se comprueban con el tamaño declarado | **Descartada** | `extract.rs:226-249` descuenta bytes reales en cada bloque, rechaza el exceso sobre el tamaño declarado y comprueba el espacio libre + 32 MiB antes de cada escritura. |
