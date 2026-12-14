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

## RC2 · Contraseñas y recuperación manual

`network_servers/secrets.rs` y `removal.rs` usan el mismo bloqueo entre procesos. Los perfiles de RC1 sin generación siguen leyendo la clave anterior. Una contraseña nueva recibe un sufijo aleatorio de 128 bits, generado en el núcleo y ligado al identificador validado del servidor. La interfaz no elige el sufijo. Antes de contactar con Secret Service se comprueba el límite de equipos. La contraseña viaja por una tubería anónima. `network-secrets.json` contiene únicamente identificadores candidatos a limpieza. Está reservado frente a `loadCfg` y `saveCfg`.

| Punto de interrupción | Estado durable y acción |
| --- | --- |
| Antes del diario de claves | El perfil y su credencial siguen vigentes. No se ha enviado la contraseña. |
| Diario escrito, respuesta del llavero ausente o registro sin publicar | Al consultar Red se compara cada identificador pendiente con las referencias activas. Se conserva la clave anterior. |
| Registro nuevo publicado | Tras volver a leer el registro y sincronizar su directorio se conserva la nueva y se retira la anterior. |
| Limpieza interrumpida o llavero bloqueado | Se conserva el trabajo pendiente. Desbloquear y abrir Red. La búsqueda distingue claves bloqueadas de ausentes. Se limitan a dos intentos por pasada y se para al primer fallo. |
| Baja interrumpida con contraseña | Se registra el identificador antes de retirar el perfil. La recuperación del registro al inicio deja la limpieza de secretos para Red. También se reconoce una intención pendiente de RC1. |

Una solicitud externa con respuesta perdida puede finalizar tarde. El servicio de secretos y el sistema de archivos carecen de un protocolo común de confirmación. El diario reduce el riesgo de residuos y protege las claves activas. No demuestra atomicidad del servicio externo ante cortes eléctricos o una respuesta que llegue después de la comprobación de ausencia. En particular, no se debe restaurar sólo el JSON de una versión previa suponiendo que la contraseña anterior sigue en el llavero.

### Diario ilegible

1. Cerrar todas las ventanas y el cliente de inicio de sesión. Impedir el autoinicio mientras dure la recuperación. Conservar el directorio de configuración completo con permisos privados y guardar una copia de seguridad aparte. Normalmente se encuentra en `$XDG_CONFIG_HOME/tanatl` o `~/.config/tanatl`. Comprobar también el directorio heredado antes de actuar.
2. Examinar sin modificar los JSON `network-removal`, `network-secrets`, `network-servers`, `networks` y `connections-system`. Comprobar espacio, propiedad y permisos. Resolver primero el problema de almacenamiento. Un diario válido se reprocesa al reabrir. No vaciarlo ni reducir la revisión.
3. Si los datos están dañados, trabajar en una copia aislada, sin red ni llavero real. Restaurar sólo un conjunto coherente y conocido que contemple las bajas confirmadas. Contrastar cuentas, credenciales referenciadas y políticas de inicio. Si no existe evidencia suficiente para reconstruir la última intención, conservar el bloqueo y solicitar revisión manual. El explorador de archivos locales sigue disponible.
4. Tras validar la copia, recuperar el conjunto con la aplicación cerrada y revisar Red antes de habilitar el autoinicio. No borrar credenciales por nombre del servidor, ni retirar llaves SSH compartidas.

El bloqueo abarca **Red, Conexiones, la lectura de ubicaciones heredadas y las operaciones de modificación**. `connectionList` atraviesa el mismo bloqueo de registro que `netServers`. La recuperación del diario al arrancar tampoco debe inferir el estado de un servidor a partir de los montajes visibles. Un llavero lento es un caso distinto. Al abrir Red, la limpieza pendiente puede esperar hasta unos tres segundos por consulta al servicio de secretos y tramita hasta dos bajas por pasada. Si se bloquea, desbloquea el llavero y vuelve a abrir Red.

Antes de cualquier reparación o actualización, detén las transferencias, cierra también las instancias de autoinicio y comprueba con `findmnt` que no queden montajes en las carpetas de configuración. Si están ocupados, espera. El ejemplo omite el enlace simbólico que la migración puede dejar en la ruta antigua. Elige una ruta privada en un volumen sano. El ejemplo usa el directorio personal y no sobrescribe respaldos anteriores.

```sh
(
  set -eu
  umask 077
  base=${XDG_CONFIG_HOME:-"$HOME/.config"}
  copia=$(mktemp -d "$HOME/tanatl-respaldo.XXXXXXXX")
  for nombre in tanatl fluent-explorer-tauri; do
    if [ -d "$base/$nombre" ] && [ ! -L "$base/$nombre" ]; then
      cp -ax -- "$base/$nombre" "$copia/"
      diff -qr --no-dereference -- "$base/$nombre" "$copia/$nombre"
    fi
  done
  test -d "$copia/tanatl" || test -d "$copia/fluent-explorer-tauri"
  printf '%s\n' "$copia"
)
```

Una copia tomada tras el fallo sirve para conservar evidencia. No demuestra que el registro sea coherente. Una vez contrastada otra copia sana en un entorno aislado, conserva el directorio afectado con otro nombre y restituye la carpeta completa verificada con el mismo usuario y permisos. No combines generaciones ni habilites el inicio de sesión hasta comprobar que todas las bajas confirmadas siguen aplicadas. La copia no contiene el llavero de Secret Service.
