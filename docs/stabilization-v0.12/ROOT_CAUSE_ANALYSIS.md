# Análisis de causas

## Red

En la base, invocar `showMounted()` con un montaje de prueba y una lista de accesos vacía produjo una escritura de `networks`. Era posible volver a guardar lo que Linux mantenía montado. También se comprobó en código que `netServerRemove` llamaba a la limpieza del llavero con propagación del error antes de quitar el perfil. La reproducción automática actual inyecta un fallo de llavero y exige tanto la eliminación persistente como la advertencia.

En `connections.rs` se eliminaba una sola fila duplicada. La interfaz de administración no exponía eliminación equivalente para SMB y SSHFS. Una ventana podía guardar su copia antigua de la lista completa de accesos. Estos caminos explican estados distintos entre disco, barra y administrador. Sin inspeccionar el equipo del propietario no se puede atribuir su incidente a uno solo. La solución y los casos pendientes figuran en [Red](NETWORK_CONNECTIONS_FIX.md).

## Automatizaciones

Los metadatos de GitHub Actions de [49140589837](https://github.com/DavidGC026/tanatl/actions/runs/49140589837) y [49140593712](https://github.com/DavidGC026/tanatl/actions/runs/49140593712) muestran resultados opuestos de App sobre 269df56. El registro detallado devolvió 403. No se ha identificado de forma concluyente la causa concreta de esa ejecución.

En Linux invitado con 768 MiB el caso de cambio venció a los 45,11 s con historial vacío. En `performance/mod.rs` una muestra de memoria disponible inferior a 1.024 MiB restringe el trabajo automático. `automation/triggers.rs` pide aplazarlo. El observador en `automation_watch.rs` agrupa eventos por 3 s y reintenta tras 30 s. Ni disponer del observador ni recibir la escritura asegura admisión dentro de 45 s.

La prueba controla la muestra de hardware mediante la característica de desarrollo `test-resources`, usa notify y copias reales, verifica ejecución única y conserva el plazo. Una segunda prueba comprueba el aplazamiento. Cinco ejecuciones consecutivas de ambos casos en el invitado pequeño pasaron. La recarga sin cambios de identificador y revisión conserva el observador y la cola. Las revisiones distintas aún reconstruyen suscripciones. Queda evaluar la ventana de cambio de reglas bajo una ráfaga de eventos.

## Índice y pruebas bajo carga

En dos ejecuciones se observaron recuentos de 1 en lugar de 2 en distintas pruebas de `folder_index.rs`. Un cambio dentro del mismo intervalo del reloj puede conservar las marcas del directorio. El tamaño y el número de enlaces ayudan con altas y bajas, pero el renombrado puede conservar ambos. Por eso el índice vuelve a examinar carpetas que se modificaron en los últimos dos segundos, sin dormir el hilo. Una prueba conserva la hora de modificación después de renombrar y otra usa directorios con fecha estable para comprobar la reutilización.

Una ejecución bajo carga concurrente superó los 5 s de `music_tags_are_data_and_cannot_escape_the_destination` mientras el trabajo seguía en copia. La siguiente suite completa pasó. No se modificó su límite ni se atribuye este episodio a notify.

## Diagnóstico de la segunda fase

En NFS, `gio mount -l` mostró la exportación como `nfs://127.0.0.1/tmp/nfs`. Con el mismo montaje, `gio info` con el puerto 2049 explícito devolvió ubicación sin montar. La URI canónica devolvió una ruta local. La corrección conserva los demás puertos y protocolos. La denegación del servidor al cliente sin puerto privilegiado se reprodujo por separado.

El temporizador de cambios reemplazaba el plazo anterior en cada evento. Una secuencia continua podía impedir el despacho. El nuevo tope de 15 s limita la espera inicial de la ráfaga, manteniendo 3 s de agrupación ordinaria. No obliga a copiar archivos abiertos. Los plazos vencidos se atienden por antigüedad y una regla aplazada no pierde su reintento de 30 s al recibir eventos nuevos. Se conserva el intervalo de estabilización de 45 s para presión real. El funcionamiento con batería sigue reduciendo el presupuesto, sin bloquear por sí solo todas las reglas.

La prueba original volvió a pasar cinco veces y con el intervalo programado real en 68,83 s. En una VM de 768 MiB, `waiting_grant_survives_reopen_and_is_revoked_on_disable` aplazó el evento sin muestra fija y eliminó la espera al desactivar. En otra de 1.536 MiB, dos reglas recibieron 16 escrituras cada una mientras una carga de CPU y 600 MiB en tmpfs dejaban 885.780 KiB disponibles. Tras observar ambas esperas se liberaron las cargas. Con 1.495.392 KiB disponibles se completaron dos ejecuciones en total en 95,20 s, con la última versión de cada archivo. La presión sostenida puede mantener una regla en espera. No se ignoran los umbrales para hacerla avanzar.

El fallo de sondeo reproducido, la diferencia entre límite global y límite de FFmpeg y los resultados de escritorio se detallan en [NATIVE_SMOKE_REPORT.md](NATIVE_SMOKE_REPORT.md).
