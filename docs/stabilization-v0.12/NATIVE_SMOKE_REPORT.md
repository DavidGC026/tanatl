# Prueba gráfica nativa

## Diagnóstico del sondeo

El registro de la primera fase se detuvo tras 165 comprobaciones. Una repetición de diagnóstico de la base alcanzó 209 con más margen global. Por sí solo el registro inicial no identifica un controlador culpable. En el invitado no había nodos de GPU. Se reprodujo el síntoma en el mismo punto al bloquear el primer intento de codificar dos fotogramas sintéticos con FFmpeg. El guion esperaba que apareciera «Motor previsto» aun cuando un fallo de capacidad ya había dejado el control en error. Un fallo transitorio del codificador de CPU podía conservarse cinco minutos. Además, la ejecución anterior contaba 90 segundos para toda la suite, incluyendo pruebas ajenas al vídeo.

En `conversion/hardware.rs` una sola exploración atiende solicitudes concurrentes. Los códecs H.264 y VP9 de CPU se comprueban primero, con un máximo de tres segundos por intento y un reintento ante agotamiento del plazo dentro de un presupuesto total de doce segundos. La disponibilidad parcial tiene una caché breve. El proceso de FFmpeg abre el dispositivo cuando procede. La consulta puede devolver solo los motores de CPU verificados. Si falta FFmpeg o no hay un motor compatible se comunica el error. La interfaz emite un estado terminal que `tests/smoke.js` comprueba junto con el texto y la conversión. El supervisor de `scripts/smoke.py` exige progreso verificable en 90 segundos, con hitos cada diez comprobaciones. El plazo de una llamada bloqueada al kernel no depende exclusivamente de la aplicación.

## Reproducción

Después de `npm ci` y `npm run build:debug`, en una cuenta de pruebas sin configuración personal, se usó WebKitGTK 2.52.6 con software en un invitado UML. No se desactivó la validación SSH ni se usaron credenciales del propietario.

```sh
export GDK_BACKEND=x11 LIBGL_ALWAYS_SOFTWARE=1 WEBKIT_DISABLE_DMABUF_RENDERER=1
export TANATL_SMOKE_ENTRIES=1000
dbus-run-session -- xvfb-run -a -s '-screen 0 1440x960x24' npm run test:smoke
dbus-run-session -- xvfb-run -a -s '-screen 0 1440x960x24' python3 -B scripts/smoke-network.py
```

Para reproducir el bloqueo, anteponer al PATH de la sesión desechable un envoltorio de FFmpeg que duerma 30 segundos solo en la primera invocación que incluya `color=s=128x128:r=1`. Marcar esa primera invocación mediante la creación exclusiva de un directorio en tmpfs. En todos los casos ejecutar el FFmpeg real con los mismos argumentos. El bloqueo es una inyección de fallo del ensayo, sin esperas añadidas al producto. Comprobar en `.artifacts/smoke.json` el resultado y `timings.encoderProbeMs`.

| Ejecución | Resultado |
| --- | --- |
| e713ce1 con primer sondeo bloqueado | Falló tras 165 comprobaciones con espera del codificador agotada. |
| Tras la corrección con el mismo bloqueo | 209 aprobadas. Sondeo de 6.565 ms y tres invocaciones sintéticas. |
| Normal tras aislar libarchive | 209 aprobadas. Sondeo de 6.623 ms. |
| Dos ventanas, cierre y reapertura | 9 comprobaciones y otras 2 en el nuevo proceso. Conservó la segunda cuenta SSHFS, eliminó la primera y SMB y respetó la cancelación. |
| Samba, llavero y SSHFS 3.7.3, sin aprovisionar otra clave | 268 aprobadas. Se comprobó el montaje de dos recursos desde otro proceso con la interfaz cerrada, los bytes remotos, un favorito y la desconexión. |

Los conteos dependen de los auxiliares y fixtures disponibles. El escenario con Samba requiere una VM aislada, dos recursos, Secret Service de prueba y OpenSSH en loopback. Se usaron `FLUENT_SMB_FIXTURE_PORT=14445`, `FLUENT_SMB_SECOND_SHARE=Segunda`, `FLUENT_TEST_ISOLATED_WALLET=1`, `FLUENT_SSH_FIXTURE_PORT=22029` y la huella obtenida directamente del servidor en `FLUENT_SSH_FIXTURE_FINGERPRINT`. Activar `FLUENT_TEST_FRESH_SSH_ACCOUNT=1` únicamente sobre la cuenta desechable nueva del ensayo. Instala y revoca una clave pública sintética y requiere permiso de escritura. Véase [compatibilidad de SSHFS](NETWORK_CONNECTIONS_FIX.md).

Hubo intentos fallidos bajo carga. Uno agotó la espera de reproducción después de buscar una posición, antes del sondeo. Dos carreras adicionales leían el listado SSHFS al cerrar el diálogo y seleccionaban un archivo de una pestaña nueva antes de recibir sus entradas. Se observaron dos fallos de esta última tras 103 comprobaciones. El guion ahora comprueba el fin de la búsqueda, espera las rutas reales y utiliza los controles del diálogo cuando existen. Queda pendiente la reproducción con audio y GPU físicos.
