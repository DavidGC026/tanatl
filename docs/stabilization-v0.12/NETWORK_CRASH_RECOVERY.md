# Recuperación de conexiones tras una interrupción

## Decisión

En `e713ce1`, el segundo JSON podía fallar después de sustituir el primero. La compensación en memoria también podía fallar y desaparecía al terminar el proceso. Se mantiene el formato de ambos archivos. Un diario de intención en `network-removal.json` permite terminar la baja sin restaurar copias antiguas ni sustituir ajustes ajenos. Unificar todos los registros o trasladarlos a SQLite implicaría migrar lectores, importación y permisos. SQLite tampoco incluiría el llavero ni el escritorio en una transacción local.

La implementación está en `crates/explorer-core/src/network_servers/removal.rs`. El bloqueo de archivo `network-servers.lock` serializa las operaciones cooperantes entre procesos. El diario contiene versión, contador de bajas y, mientras hay trabajo pendiente, identificador de la cuenta y un indicador de uso del llavero. No guarda rutas, contraseñas ni llaves. El último contador se conserva incluso sin una operación pendiente.

## Orden de recuperación

| Frontera | Acción y estado que queda al reiniciar |
| --- | --- |
| Antes de la intención | Se comprueban registros y perfil. Si no llega a publicarse la intención, sigue vigente el estado anterior. |
| Intención visible | Se incrementa la generación. El proceso que obtenga el bloqueo debe completar la baja antes de usar el registro. |
| Accesos | Se retiran coincidencias por protocolo, servidor, puerto, usuario y dominio aplicable. El perfil aún contiene los datos para repetir esta etapa. |
| Perfiles | Tras sincronizar los accesos, se quitan todas las filas del mismo identificador, incluidos anclajes e historial internos. Su ausencia permite repetir la operación. |
| Inicio y llavero | Se calcula el autoinicio a partir del resto de las cuentas. La eliminación de la credencial se limita a la aplicación y al ID. El fallo externo se notifica y no restaura el perfil. |
| Cierre | Se sustituye el diario con el mismo contador y la intención vacía. Un cierre antes de esta sustitución permite repetir la limpieza. |

`storage::save` escribe un temporal privado en el mismo directorio, sincroniza el archivo, lo sustituye y sincroniza el directorio. `ExplorerCore::with_dirs` intenta la recuperación al abrir. El acceso posterior bajo bloqueo la reintenta, incluido el inicio de sesión. Si falta espacio, se puede navegar localmente. Se debe liberar espacio o corregir permisos y abrir Red de nuevo. Un diario inválido bloquea las escrituras de red. Conservar la carpeta completa para diagnóstico. Borrar el diario manualmente puede dejar accesos incoherentes.

Las vistas llevan el contador leído al iniciar una operación. Si el usuario elimina y vuelve a crear el mismo ID, se rechazan respuestas de la generación anterior. Las ubicaciones antiguas requieren además la instantánea previa. SFTP, NFS y WebDAV seguro se guardan en un único `connections-system.json`, con su propia generación y una sola sustitución. Un cambio ajeno durante una operación puede exigir repetirla.

## Evidencia

Desde la raíz del repositorio se puede ejecutar `cargo test --locked --manifest-path crates/explorer-core/Cargo.toml network_servers::removal`. La prueba `process_death_and_write_errors_recover_every_boundary` termina un proceso hijo con SIGKILL en cada una de las seis fronteras. Repite la matriz inyectando el error de sistema 28. En ambos casos se abre dos veces y se cotejan las cuentas SSHFS, ubicaciones antiguas duplicadas, autoinicio y diario. También se probaron ocho escritores concurrentes y una respuesta anterior a la recreación del ID.

En una VM desechable se llenó realmente un tmpfs de 256 KiB después de confirmar la intención. La lectura falló de forma segura y, al liberar espacio, dos reaperturas conservaron solo la otra cuenta. El caso se ejecuta con `TANATL_TEST_SMALL_TMPFS` apuntando exclusivamente a ese tmpfs y el filtro `isolated_full_volume_recovers_after_freeing_space -- --ignored`. En otra prueba con bus y llavero desechables, `TANATL_TEST_SECRET_SERVICE=disposable` y el filtro `isolated_secret_service_credential_cleanup -- --ignored`, se comprobó una contraseña presente, una ausente y la colección de inicio bloqueada. Esta prueba bloquea la colección del servicio de pruebas. Nunca debe ejecutarse contra una sesión personal.

## Alcance de la garantía

El orden se aplica a los lectores actuales de Tanatl. Un lector externo de los JSON puede observar una fase intermedia. Un cliente antiguo que ignore el bloqueo o una restauración manual de archivos no participa en el protocolo. Entre el cambio de nombre y la sincronización del directorio, un fallo físico puede dejar visible la versión anterior o la nueva. Si la intención es visible se completa, sin deshacer la baja. No se promete persistencia de una escritura sin confirmar ni protección frente a corrupción física.

Ni Linux ni el gestor de secretos participan en el diario. Una solicitud de montaje ya entregada al sistema podría terminar después. No recrea el perfil y se deja el montaje disponible. Si falla el borrado de una contraseña, el aviso incluye el ID para verificarlo en el gestor de secretos. Los avisos son de sesión y no constituyen un recibo durable del llavero. Las pruebas de energía y almacenamiento real están en [la lista física](PHYSICAL_TEST_CHECKLIST.md).
