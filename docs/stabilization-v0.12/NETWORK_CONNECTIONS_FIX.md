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

## Evidencia y límites

`scripts/smoke-network.py` ejecutado con Xvfb usó dos ventanas de Explorer, un servidor SMB sin conexión, un perfil SSHFS y dos accesos antiguos idénticos. Primero canceló y después confirmó, comprobó la actualización de la otra ventana, el cierre de Photos, la sesión final y la reapertura de un proceso nuevo. En disco solo quedó SSHFS. Las pruebas adicionales se desglosan en [Regresiones](REGRESSION_TESTS.md).

El reemplazo de cada JSON es atómico. Existe compensación si falla el segundo guardado, pero un corte de energía entre los dos no tiene una transacción común. Tampoco se cancelan peticiones de montaje ya aceptadas por Linux. El caso de borrar y volver a crear exactamente la misma identidad durante una petición pendiente requiere una revisión por generación persistente. No se verificó el borrado con un Secret Service real ni se usaron recursos del propietario.
