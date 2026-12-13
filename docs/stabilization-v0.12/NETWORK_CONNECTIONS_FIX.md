# Eliminación de conexiones guardadas

## Contrato

| Operación | Efecto |
| --- | --- |
| Desconectar | Pide el desmontaje normal, conservando el perfil. El núcleo rechaza un destino con transferencias activas. |
| Olvidar contraseña | Limpia el llavero y la contraseña de sesión. El perfil queda en modo manual. Un fallo del llavero se comunica y se permite reintentar. |
| Eliminar conexión guardada | Quita el perfil y sus asociaciones propias. Conserva el montaje activo y los datos remotos. Para desmontar se usa Desconectar por separado. |
| Quitar acceso reciente | `netRecentRemove` elimina el recurso del historial SMB. |
| Desanclar | `netPinSet` retira el marcador lógico sin borrar el servidor. |

En `frontend/network-view.js` y `connections.js` la acción aparece en la barra lateral con nombre accesible, el menú contextual, los detalles de Equipos y el administrador. El diálogo indica qué se conserva. Un montaje detectado sigue siendo visible como montaje mientras Linux lo mantenga activo. La navegación abierta conserva el límite de montaje aunque pierda la identidad asociada.

## Datos y orden de operaciones

- `network-servers.json` es la referencia de SMB y SSHFS. Cada servidor contiene usuario, puerto, dominio, política, favoritos, anclajes e historial. Se eliminan todas las copias del identificador y los accesos de `networks.json` que correspondan a la cuenta completa. El acceso heredado individual puede retirarse por separado. Los favoritos locales que solo contienen una ruta y las llaves SSH se preservan. No se infiere la propiedad de un marcador a partir del nombre del host.
- `connections-system.json` sigue siendo el registro propio de SFTP, NFS y WebDAV TLS. `connections.rs` elimina coincidencias duplicadas y comprueba identificador y perfil antes de volver a intentar o guardar un montaje. No fusionar esquemas evita traducir credenciales o eliminar accesos de otros usuarios.
- `network_servers.rs` y `storage.rs` comparten bloqueo de escritura. Las ediciones llevan identidad previa y los guardados heredados comparan la instantánea original. Tras confirmar el guardado se limpia la contraseña en memoria, se actualiza el autoinicio y se intenta borrar el secreto sin registrar su contenido. Si falla el llavero se advierte al usuario y se indica el identificador que debe revisar en el gestor de contraseñas. Un aviso no revierte la eliminación.
- `showMounted` solo presenta actividad. `mountNet` evita reescribir el catálogo al reconectar. `bridge.js` propaga `fx:cfg-changed`. Las ventanas recargan desde disco, invalidan respuestas antiguas y corrigen pestañas e historial virtual. Los resultados de conexión no insertan por sí solos un perfil retirado.
- `lib.rs` conserva la migración del directorio fluent-explorer-tauri, incluso cuando el cambio de nombre falla o hay montajes. La limpieza de la lista heredada conserva campos admitidos y descarta contraseñas. El JSON dañado se rechaza sin reemplazarlo. Falta probar variantes históricas desconocidas.

## Evidencia y límites en la segunda fase

El [protocolo de recuperación](NETWORK_CRASH_RECOVERY.md) sustituye la compensación anterior. `scripts/smoke-network.py` usa dos ventanas para cancelar una baja y después eliminar SMB, una cuenta SSHFS con inicio de sesión y sus accesos asociados. Al reiniciar conserva la otra cuenta SSHFS del mismo servidor y comprueba que ya no existe el lanzador de inicio.

Los casos de `network.rs` y `sshfs.rs` mantuvieron abierta una escritura real en un montaje de prueba, eliminaron el perfil, terminaron de escribir y verificaron los bytes. La nueva instancia distinguió el montaje de la cuenta restante. En `sshfs.rs` también se retuvo una conexión TCP local durante el saludo, se eliminó la cuenta y se recreó con política manual. La respuesta antigua fue rechazada.

En `connections.rs`, `isolated_system_mount_survives_profile_removal` abrió montajes con GVfs y conservó el acceso a un archivo de prueba tras la baja y la reapertura. Se ejecutó con `TANATL_TEST_GVFS` igual a `sftp`, `davs` y `nfs`, en sesiones separadas de la VM. SFTP usó clave de prueba y host verificado en el puerto 22029. WebDAV usó TLS en 18435 con CA efímera y certificado para 127.0.0.1. Para NFSv3 se exportó exclusivamente `/tmp/nfs` con restricción de puerto privilegiado. La sesión normal recibió la denegación esperada. La comprobación positiva de GVfs se ejecutó con privilegios dentro del invitado. El montaje del kernel permitió escritura de usuario y rechazó el desmontaje ocupado con código 32. No se forzó ningún desmontaje.

### Compatibilidad de escritura SSHFS

En la cuenta sintética recién creada, SSHFS 3.7.3 de Debian 13 rechazó la publicación de la clave pública con EINVAL. Se verificó en el código de `sshfs_rename` de esa versión que rechaza cualquier bandera distinta de cero. `file_operations.rs` y `files.rs` piden `RENAME_NOREPLACE` para evitar la sustitución accidental de otro archivo. Se mantuvo esa garantía y se separó el diagnóstico de copiar y activar la clave en `tests/smoke.js`. Los montajes y las lecturas, el borrado de perfiles y la recuperación de transferencias interrumpidas se prueban por separado. El soporte para esta bandera figura en [SSHFS 3.7.7](https://github.com/libfuse/sshfs/releases/tag/sshfs-3.7.7). Un paquete anterior con un parche equivalente también requiere verificación.

La variante completa con SSHFS 3.7.7 y Samba terminó con 277 comprobaciones aprobadas. La [prueba nativa](NATIVE_SMOKE_REPORT.md) aporta el alcance exacto del inicio por comando, sin simular un inicio de sesión gráfico. Los tests de baja durante escritura y reapertura usan los perfiles y servidores desechables de las integraciones del núcleo.
