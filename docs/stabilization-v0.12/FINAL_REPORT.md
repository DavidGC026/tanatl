# Tanatl | Resultado de la segunda fase

**Dictamen favorable para una candidata local de pruebas. Se aplaza la distribución estable.** En la rama `astra/stabilization-v0.12` se partió de `e713ce11d44d8d85f3c757315b862994558baa76` y se preparó la candidata `0.12.0-rc.1` en `a66260d6b1dc6ce3e4c9bd5708699fcee5051a42`. Los commits posteriores completan los informes. Al cerrar esa fase todavía se trabajaba en la rama de estabilización. Después, el propietario autorizó subir los cambios a la rama principal. Al comenzar la fase 4, GitHub ya mostraba `main` en `079fd071b69b20801255041473d8cc36ac333d5c`. La afirmación original sobre la rama intacta quedó desactualizada. El trabajo de RC2 permanece en una rama independiente. Véase [validación de RC2](RC2_VALIDATION.md).

## Cambios que condicionan la decisión

| Área | Hallazgo y solución | Comprobación |
| --- | --- | --- |
| Conexiones | Una compensación en memoria podía perderse entre JSON. `network_servers/removal.rs` registra la intención, ordena las escrituras durables y termina la baja al reabrir. Las generaciones descartan respuestas anteriores. | [SIGKILL, ENOSPC y carreras](NETWORK_CRASH_RECOVERY.md). Se eliminó una cuenta SSHFS y persistió otra tras reabrir. |
| Servidores | Los puertos NFS predeterminados y explícitos podían no coincidir. Se normalizó la detección de GVfs sin cambiar identificadores guardados. Se conservó la distinción entre perfil, secreto y montaje. | [Samba, SSHFS, SFTP, NFS, WebDAV y llavero](NETWORK_CONNECTIONS_FIX.md). No se tocaron datos del propietario ni se forzaron desmontajes. |
| Vídeo | Un fallo transitorio de FFmpeg se retenía y la prueba esperaba únicamente el mensaje de éxito. `conversion/hardware.rs` acota el trabajo y permite utilizar CPU verificada. | [212 comprobaciones ordinarias y 277 en la variante con servidores](NATIVE_SMOKE_REPORT.md). El mismo bloqueo inducido que detenía la base tras 165 superó la serie de 209 de esa revisión. |
| Reglas | El permiso de ejecución podía perderse al esperar recursos. `automation_watch.rs` conserva el estado y permite cancelar y recuperar el trabajo. | [Dos reglas en 1.536 MiB](ROOT_CAUSE_ANALYSIS.md), más los casos deterministas. |
| Comprimidos | La cancelación cooperativa podía demorarse dentro de una llamada bloqueante del lector. El padre controla el proceso y la publicación. Se cuentan los datos, entradas y nodos de salida. | [Límites y pruebas de error](SECURITY_REVIEW.md). Se verificó que el archivo preexistente conservase sus bytes. |
| Listado | La reconstrucción de filas al desplazar la vista Detalles trabajaba de más. `frontend/virtual-folders.js` y `frontend/explorer.html` reutilizan las filas elegibles. | [Rendimiento](PERFORMANCE_REPORT.md). En la simulación, 51 lecturas y 4,45 → 1,70 ms de desplazamiento. En WebKitGTK ligero, 200 lecturas y 36/14 → 5/5 ms. El tiempo de carga total varió en ambos sentidos. |

## Límites de la validación

Los cortes de proceso y volúmenes temporales llenos no demuestran la durabilidad ante corte de energía. La publicación segura en SSHFS necesita soporte para RENAME_NOREPLACE, probado en 3.7.7. La instalación de Debian 13 puede ofrecer un cliente anterior. No se desactivaron las comprobaciones de identidad, de escritores ni de sobrescritura. El sistema operativo y el llavero pueden conservar recursos después de retirar el perfil. Hay advertencias de bibliotecas de terceros. No se constató el objetivo de 250 ms o 250 MiB de RSS. Las series de 30 y 60 minutos y los ensayos en Xvfb tienen condiciones distintas de las de un escritorio físico.

Consultar la [matriz de aceptación](RC1_VALIDATION.md), las [pruebas pendientes en hardware](PHYSICAL_TEST_CHECKLIST.md) y los [pasos de instalación y hashes](RELEASE_CHECKLIST.md). Para reproducir la lista exacta de archivos y cambios desde la primera fase, ejecutar desde la raíz del repositorio

```sh
git rev-parse HEAD
git diff --name-status e713ce1..HEAD
git log --oneline --reverse e713ce1..HEAD
```
