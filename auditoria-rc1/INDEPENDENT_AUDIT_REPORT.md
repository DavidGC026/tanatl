# Tanatl · Fase 3 · Auditoría independiente de RC1

| | |
| --- | --- |
| **Auditor** | Claude (Claude Code), auditor principal independiente |
| **Trabajo auditado** | Fases 1 y 2 de estabilización de GPT 6.3 Astra |
| **Rango** | `269df56..079fd07`: 48 commits, 78 archivos, +4.340/−646 |
| **RC1** | `a66260d` · `0.12.0-rc.1` |
| **Fecha** | 2026-12-13 |
| **Restricciones respetadas** | Sin cambios en el código de producción, sin push, merge ni publicación. Sólo worktrees y fixtures temporales. Sin servidores ni archivos del propietario. Ninguna prueba eliminada |

Documentos relacionados:
- [CRITICAL_FINDINGS.md](CRITICAL_FINDINGS.md): hallazgos con archivo, líneas, evidencia y corrección.
- [SECURITY_ADVISORIES.md](SECURITY_ADVISORIES.md)
- [REPRODUCIBILITY_REPORT.md](REPRODUCIBILITY_REPORT.md)
- [RELEASE_DECISION.md](RELEASE_DECISION.md)

## 1. Conclusión ejecutiva

El trabajo de Astra es **sólido en lo más delicado**:
- El diario de eliminación de Red es durable e idempotente.
- La extracción integrada tiene límites reales y publica sin reemplazo.
- La papelera verifica la identidad de las entradas.
- Deshacer revalida cada paso del lote.
- Las automatizaciones no se duplican ni se reactivan.

Las pruebas que repetí pasan:
- Núcleo: 247/0/12.
- `src-tauri`: 11/0/1, y la prueba antes inestable va 5/5.
- Clippy, formato y frontend.

Su documentación declara con honestidad la mayoría de sus límites.

**No encontré ningún P0.** Sí encontré:
- **Un P1, preexistente y ya documentado por Astra:** SSHFS < 3.7.7, es decir Debian 13, no puede publicar escrituras. Hace falta fijar una versión mínima y detectarla.
- **Cuatro P2:**
  - una regresión real de permisos en la extracción, que Astra no detectó;
  - una carrera que deja montajes de perfiles eliminados;
  - un «aislamiento» de libarchive que no es un sandbox y que el CI ordinario no prueba;
  - un empaquetado DEB que no liga el binario al commit.
- **Nueve P3.**

**Dictamen: aprobado con correcciones menores para la validación física. No apto aún para publicación estable** (ver [RELEASE_DECISION.md](RELEASE_DECISION.md)).

## 2. Método

1. **Diff y commits.** Revisé el diff completo y cada commit por área. Contrasté las afirmaciones de los 18 documentos de `docs/stabilization-v0.12/` con el código, sin dar por buena ninguna conclusión de Astra.
2. **Ejecución.** En un worktree desechable de `079fd07` ejecuté las pruebas del núcleo y de `src-tauri`, Clippy, formato, los 5 checks del frontend y `cargo audit` con la base del 2026-12-11.
3. **Compilación.** Compilé el binario de producción desde `a66260d` en otro worktree para verificar el arnés QA, el lockfile y las dependencias dinámicas.
4. **Pruebas propias.** En un tercer worktree, sin integrar, escribí dos pruebas de confirmación:
   - permisos de extracción;
   - secreto huérfano, con un `secret-tool` falso en el PATH.
5. **Fuente de sshfs.** Cloné `libfuse/sshfs` en un directorio aislado para fijar con precisión el soporte de `RENAME_NOREPLACE`.

**Limitaciones:**
- No ejecuté el smoke nativo con Xvfb ni las pruebas `#[ignore]` que requieren VM, Samba, SSHFS, llavero o tmpfs dedicados.
- No probé cortes de energía reales.
- AUD-03 se apoya en el análisis del código.

## 3. P0 · Conexiones de red: diario transaccional

**Diseño (`network_servers/removal.rs`):**
- **Candado:** un único candado entre procesos, `flock` sobre `network-servers.lock` abierto con `O_NOFOLLOW` y 0600.
- **Registro:** una intención en `network-removal.json`, `{version, epoch, pending:{id, wallet}}`, sin contraseñas ni rutas.
- **Etapas:** Intent → Locations → Servers → Login → Wallet → Complete.

| Pregunta de la auditoría | Resultado |
| --- | --- |
| Durabilidad y orden de fsync | ✔ `storage::save`: temporal en el mismo directorio → `sync_all` → `rename` → fsync del directorio; rechaza symlinks. La intención es durable antes de tocar nada; los accesos se guardan antes que el servidor, que es la clave de su asociación. `configure_login` también hace fsync del directorio |
| Atomicidad | ✔ Por archivo. Entre archivos, la recuperación hacia delante la cubre (`finish` es idempotente) |
| Recuperación tras caída | ✔ `registry_lock` completa cualquier intención pendiente antes de devolver el candado, en cada punto de entrada. La prueba con SIGKILL en las 6 etapas pasó en mi ejecución. **No** probé cortes de energía |
| Idempotencia | ✔ Si el servidor ya no está, sólo rehace el autoinicio y el llavero y cierra el registro |
| Candados entre procesos | ✔ GUI y `--mount-network-at-login` comparten el `flock` |
| Escrituras concurrentes | ✔ La prueba `simultaneous_writers_preserve_unrelated_profiles` (8 hilos) pasó |
| Datos parciales o corruptos | ✔ Se rechazan sin adivinar. El costo: la Red queda bloqueada sin vía de recuperación en la interfaz (**AUD-10**) |
| ENOSPC | ✔ Simulado en cada etapa en las pruebas ordinarias. La prueba con tmpfs real está `#[ignore]` y no la ejecuté |
| Reconexiones simultáneas y respuestas obsoletas | ⚠ La época detecta el resultado obsoleto, pero **el montaje creado después de la eliminación persiste** (**AUD-03**) |
| Eliminar un perfil con montajes activos | ✔ Es una decisión documentada: el montaje sobrevive y las escrituras abiertas continúan (`verify_mounted_removal`) |
| Borrado de credenciales | ✔ La memoria se borra siempre. Si el llavero falla, se avisa con el identificador. ⚠ Preexistente: un secreto queda huérfano si falla el guardado (**AUD-08**) |
| Migración y accesos heredados | ✔ `belongs_to` compara la cuenta completa (tipo, host sin punto final y sin mayúsculas, puerto por defecto, usuario y dominio WORKGROUP). `netServerSave` con instantánea esperada |
| ¿Puede reaparecer una conexión eliminada? | **Como perfil o acceso, no.** `saveCfg('networks')` exige el candado y la instantánea con época, y `connectionSave` exige `existingId`. **Como montaje, sí** (AUD-03) |

## 4. P0 · Integridad de archivos

| Área | Commit | Resultado |
| --- | --- | --- |
| Papelera: identidad | `ea81274`, `36eb064` | ✔ `trash_id` hashea la ruta más dev, ino, ctime, ctime_nsec y tamaño de la ficha y del contenido. Revalida justo antes de cada restauración o purga. Las entradas ilegibles se cuentan como `unavailable` y no se tocan. Queda un TOCTOU residual inevitable entre la revalidación y la llamada a `trash` |
| Restaurar | — | ✔ `history::relocate` usa `RENAME_NOREPLACE` y, con EXDEV, `transfer_named(... PublishChoice::New)`. No sobrescribe |
| Borrado permanente | — | ✔ Sólo los ids vistos y confirmados. Si la papelera cambió, se aborta todo el lote |
| Deshacer | `ea81274` | ✔ Valida el lote completo y revalida cada paso restante (EXDEV puede tardar minutos). Se detiene sin revertir los pasos ya hechos, con un mensaje claro. Preexistente y menor: mantiene el mutex de historial durante un EXDEV largo |
| Copiar, mover, reanudar, enlaces | (sin cambios de fondo en este rango) | ✔ Siguen las garantías de 0.2.0/0.4.0. ⚠ En SSHFS < 3.7.7 toda publicación falla (**AUD-01**) |
| Índice de carpetas | `17e6593`, `36eb064` | ✔ La firma incluye tamaño y nlink. Los directorios con menos de 2 s de antigüedad se marcan `recheck`. Sólo afecta al rendimiento si el mtime está en el futuro |

## 5. P1 · Extracción de archivos comprimidos

**Arquitectura:**
- `extract.rs`: FFI mínima a libarchive 3, sólo lectura, sin callbacks.
- `staging.rs`: workspace privado fijado por descriptor.
- `worker.rs`: subproceso `/proc/self/exe --tanatl-internal-extract`.

| Requisito | Resultado |
| --- | --- |
| 8 GiB aplicados durante la escritura real | ✔ `budget.space` antes de cada bloque y descuento por bloque escrito. Rechaza lo que exceda el tamaño declarado |
| 50.000 entradas y 50.000 nodos (incluidos directorios implícitos) | ✔ |
| 600 s | ✔ Plazo comprobado en cada bloque. En el trabajador, `run_with_input` mata al grupo de procesos al vencer |
| Reserva de 32 MiB | ✔ `free < n + 32 MiB` → error |
| 64 niveles | ✔ `components().count() > 64` → error |
| Rutas maliciosas (`..`, absolutas, vacías, > 4096) | ✔ Sólo `Normal`/`CurDir` |
| Enlaces y especiales | ✔ Se rechazan symlinks, hardlinks y tipos que no sean regular o directorio. `O_NOFOLLOW` en cada componente y `O_EXCL` en los archivos |
| Publicación atómica sin reemplazo | ✔ `renameat2(RENAME_NOREPLACE)` con nombres de duplicado. Hay `sync_all` de archivos, raíz y directorio padre |
| Limpieza y cancelación | ✔ `Drop` borra el staging sólo si sigue siendo el mismo inodo (prueba de sustitución). Los errores y cancelaciones nunca publican un prefijo |
| Terminación del proceso hijo | ✔ `process_group(0)` + `kill_process_group(SIGKILL)` + `wait` |
| Evasión por metadatos o carreras | ✔ No usa metadatos del archivo para los límites. El staging se verifica con `intact()` antes de publicar |
| Aislamiento | ⚠ De recursos, no de seguridad. Sin pruebas en el CI ordinario (**AUD-04**) |
| Permisos del resultado | ✖ **Regresión:** 0600/0700 fijos (**AUD-02**) |
| Con Ark instalado | Los límites no aplican: Ark extrae con sus propias reglas y su proceso no se rastrea (`actions.rs:264-284`). Es razonable, pero conviene documentarlo |

## 6. P1 · Avisos de cargo audit

Detalle en [SECURITY_ADVISORIES.md](SECURITY_ADVISORIES.md).
- **Vulnerabilidades:** 0.
- **Advertencias:** 5 en el núcleo y 8 en Tauri; 7 son *unmaintained* y 1 *unsound*.
- **GLib RUSTSEC-2024-0429:** la API afectada (`array_iter_str`) no se usa en Tanatl ni en ninguna dependencia del árbol. Corregirlo exige cambiar de pila gtk-rs, lo que depende de Tauri. Mitigación: prohibir el método con Clippy.
- **Desacuerdo menor con Astra:** `SECURITY_REVIEW.md` lo llama «aviso de seguridad de memoria». Es correcto, pero el efecto documentado es un cierre por puntero nulo, no una ejecución de código.

## 7. SSHFS 3.7.3 y RENAME_NOREPLACE

Ver **AUD-01**.
- **Decisión:** se requiere una versión mínima, **SSHFS ≥ 3.7.7** (o un paquete con `f50180c` portado) para las escrituras, junto con detección y un mensaje específico.
- Se descarta cualquier recurso que pueda sobrescribir.
- Astra lo identificó y lo documentó bien. Lo que falta es convertirlo en requisito declarado y detectable, en lugar de un error de errno.

## 8. P1 · Automatizaciones

| Requisito | Resultado |
| --- | --- |
| Sin ejecuciones duplicadas | ✔ `rule_state` bajo `tool_preferences`. `execution::start` recarga la regla bajo el mismo candado |
| Sin inanición entre reglas | ✔ `Pending` con `MAX_BURST` de 15 s y despacho `min_by_key`. Con prueba |
| Inanición frente a trabajo interactivo | ⚠ Espera indefinida con reintento cada 30 s (**AUD-12**) |
| Cancelación | ✔ No persiste estado si se canceló. Un `stop` reprograma como reintento |
| Límites de recursos | ✔ `try_automation` no bloquea al despachador. En batería conserva el presupuesto reducido pero permite una ejecución |
| Reglas eliminadas o desactivadas | ✔ `waiting` sólo se escribe con el mismo id, la misma revisión y `enabled`. Desactivar elimina `waiting` y `grant` |
| Recuperar estado | ✔ `pending` → `Pending::retry` al recargar. Con prueba de reapertura |
| Carreras observador/temporizador/edición | ✔ Una edición ajena con la misma lista `(id, revision)` no reinstala los observadores. Los plazos se conservan sólo para concesiones idénticas |
| Prueba antes inestable | ✔ `791a1b9` aísla la medición del anfitrión (`fixture_memory`); 5/5 en mi ejecución |

## 9. Rendimiento

Ver [REPRODUCIBILITY_REPORT.md](REPRODUCIBILITY_REPORT.md) §Metodología.
- La metodología es honesta, pero **insuficiente para afirmar mejoras**: muestras de n = 1 o 2 en nativo, todo virtual y con renderizado por software, y 60 min sólo en la base.
- Los objetivos de 250 ms y 250 MiB de RSS no se cumplen, y Astra lo reconoce.
- No es bloqueante para la validación física; esa validación es precisamente donde hay que medirlo.

## 10. Reproducibilidad de RC1

Ver [REPRODUCIBILITY_REPORT.md](REPRODUCIBILITY_REPORT.md).
- **Confirmado:**
  - el build sólo difiere de `752608f` en la versión, y los commits posteriores sólo son documentación;
  - el binario compila sin el arnés QA;
  - las dependencias dinámicas tienen su paquete en el DEB;
  - los lockfiles quedan estables.
- **No verificable:** los SHA-256 de Astra (otro toolchain).
- **Defectos de proceso:** AUD-05, AUD-06, AUD-07 y AUD-14.

## 11. Cumplimiento de AGENTS.md

| Regla | Estado |
| --- | --- |
| Conservar la referencia de Electron | ✔ Movida a `docs/legacy-electron/` |
| No sobrescribir silenciosamente | ✔ |
| No retirar el original si falla una copia | ✔ |
| Propagar errores | ✔ |
| Nombres y rutas como datos no confiables | ✔ Escape en el frontend. Argumentos separados en `Command` y el trabajador |
| Nunca aceptar una llave SSH cambiada | ✔ (sin cambios en este rango) |
| Nunca desmontar durante transferencias | ✔ Transferencias. ⚠ Tareas de herramientas: AUD-09 |
| Contraseñas sólo por stdin o pipe | ✔ `wallet()` usa pipe y `sshfs` stdin |
| Interfaz en español | ✔ Los mensajes nuevos están en español. ⚠ El EINVAL de SSHFS llega como errno |
| Pruebas con temporales | ✔ Todas las que revisé usan `tempfile` o variables explícitas de fixture |
| No versionar credenciales, cachés ni `target` | ✔ |

## 12. Lista de commits auditados

**Fase 1:**
- `77623f3`
- `1cf10be` (red)
- `ea81274` (papelera/deshacer)
- `791a1b9` (automatización)
- `8a5880e` (extracción)
- `1a23cd1`
- `21bc149`
- `3221b52` (Electron)
- `bccc177`
- `36eb064`
- `92d25d4` (CI)
- `87b677e` (dependencias)
- `f37cf00`
- `17e6593`
- `d9b8aab`
- `558d281`
- `be18c33`
- `e713ce1`

**Fase 2:**
- `a20d7f3`
- `93f3633` (diario)
- `7fce323`
- `fc777f0` (vídeo)
- `0a98297` (automatizaciones)
- `4364431` (libarchive aislado)
- `9602d45` (Detalles)
- `fa2bdec` (NFS)
- `62ef451`, `c910c09` (paquetes)
- `9ecc646`
- `a98c9fd`
- `4f48309`
- `847fe03`
- `2540891`
- `a6f9ef9`
- `a03b0c4`
- `3c37d12`
- `7e95931`
- `aa7479d`
- `c4d3c33`
- `294a8b1`
- `2f53040`
- `88d6cc2`
- `5d7f558`
- `752608f`
- `a66260d` (RC1)
- `3a40952`, `1554b68`, `079fd07` (documentación)

Los commits sólo de pruebas o documentación se revisaron para contrastar sus afirmaciones, no por cambios de comportamiento.
