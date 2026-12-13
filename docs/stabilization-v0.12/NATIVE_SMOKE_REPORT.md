# Prueba gráfica nativa

## RC2 sobre 8263a3b

Se ejecutó `npm run build:debug` en la revisión de producción y se usaron VM independientes con Xvfb a 1440×960 y D-Bus privado. El smoke estándar finalizó 212 comprobaciones. El recorrido de `scripts/smoke-network.py` verificó cancelación, eliminación en la segunda ventana y reapertura. Dos recorridos ampliados independientes finalizaron las 277 comprobaciones cada uno. Los resultados estructurados están en `mediciones/smoke.json`, `extended.json` y `extended-repeat.json` de la entrega. Los dos fallos en revisiones anteriores se conservan en [la validación de RC2](RC2_VALIDATION.md). No se modificaron `tests/smoke.js` ni los plazos para obtener estos resultados.

## Revalidación de la lectura de vídeo en WebKitGTK

El recorrido ampliado de la revalidación se interrumpió después de 51 comprobaciones en `The Tanatl viewer decodes real video`. Ese paso leía las dimensiones en cuanto `readyState` alcanzaba `HAVE_METADATA`. Una sonda de depuración abrió 50 veces el MP4 generado por `scripts/smoke.py` con FFmpeg y el visor de Tanatl. En 21 aperturas la primera lectura dio 0 × 0 con duración de 3 s, diez de ellas incluso con `readyState=4`. La primera muestra con dimensiones llegó entre 50 y 442 ms después de esa lectura. Las 50 aperturas acabaron en 96 × 64 y 3 s. Los intervalos son de observación con sondeo cada 50 ms. El intento fallido original no registró los valores individuales.

El cambio `1b970ba` espera dimensiones positivas y duración finita y positiva en el mismo `waitFor` de 150 intentos. Después comprueba ancho 96, alto 64 y al menos 2,9 s. Conserva las pruebas de búsqueda, reproducción y liberación del vídeo. La sonda y las muestras están en `mediciones/revalidacion`. La prueba sólo se inyecta en depuración o QA según `src-tauri/src/main.rs`. No cambia el visor distribuido.

Para repetir la sonda, usa una copia desechable de la rama con los requisitos de [TESTING.md](../../TESTING.md). Define `ENTREGA` con la ruta absoluta de la carpeta descomprimida. La sonda sustituye al arnés sólo en esa copia. Los recorridos completos se ejecutan en una copia sin esa sustitución.

```sh
cp "$ENTREGA/mediciones/revalidacion/sonda-video.js" tests/smoke.js
npm ci --ignore-scripts
npm run build:debug
base=$(mktemp -d)
mkdir "$base/files" "$base/config" "$base/cache"
ffmpeg -v error -f lavfi -i 'testsrc2=s=96x64:r=12' -t 3 -threads 1 -c:v libx264 -movflags +faststart "$base/files/video.mp4"
FLUENT_SMOKE_ROOT="$base" FLUENT_SMOKE_REPORT="$base/reporte.json" GDK_BACKEND=x11 LIBGL_ALWAYS_SOFTWARE=1 WEBKIT_DISABLE_DMABUF_RENDERER=1 dbus-run-session -- xvfb-run -a -s '-screen 0 1440x960x24' src-tauri/target/debug/tanatl
cat "$base/reporte.json"
```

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

## Repeticiones del cierre de fase

Con el número predeterminado de entradas, ejecutar los mismos comandos tras `unset TANATL_SMOKE_ENTRIES`. En 2f53040 se completaron **212 comprobaciones** con 12.000 archivos. El sondeo tardó 1.818 ms, la primera página 310 ms, el listado 5.958 ms y la primera miniatura 49 ms. El ensayo añadió tres comprobaciones para una instalación sin Ark. Se verificaron el nombre sin sustitución, el rechazo de una segunda entrada con ascenso y los bytes de la copia, además de la ausencia de restos. El primer intento del nuevo control esperaba el error como objeto. El puente lo entregó como rechazo de la promesa. Se exige el mensaje específico en ambos casos.

La variante ampliada con SSHFS 3.7.7, compilado de la distribución oficial con SHA-256 `893013ce6cdbf6f9fa790c9a4ca2b07eea95139f965f5c14f06b458cbe17f00d`, verificó la clave temporal, navegación hasta la raíz, copia a un favorito anidado y revocación. El primer recorrido que superó estas condiciones paró en la comprobación del ZIP inseguro tras 252 pasos. Otra ejecución concurrente paró tras 199 porque no se ofreció una ejecución manual de la regla simulada. El lector de escritores de `automation/writers.rs` descarta una selección con comprobación incompleta. No se registró el motivo preciso de esa ejecución. Se mantuvo el control.

Un recorrido bajo carga se detuvo en la ventana secundaria tras 201 pasos. El plazo de 20 segundos arrancaba antes de iniciar el hash y comprobar el menú. Desde 752608f se registra el receptor de eventos antes del clic y el temporizador mide la apertura de la ventana. Su duración sigue siendo 20 segundos.

Tras separar el temporizador se repitió la serie predeterminada de 12.000 entradas. Pasaron de nuevo 212 comprobaciones. El sondeo tardó 1.079 ms y el listado 4.367 ms. Los dos resultados completos se presentan por separado debido a la actividad simultánea en el anfitrión.

**Variante completa de red en 752608f**. Con Samba, dos recursos independientes, OpenSSH, SSHFS 3.7.7, llavero y agente de pruebas, cuenta SSH nueva, 1.000 entradas y sin Ark se aprobaron **277 comprobaciones** en el mismo recorrido. El proceso de autoinicio recuperó los dos montajes SMB y se cotejaron los bytes. La cuenta de prueba aceptó la clave temporal, abrió la raíz y recibió la copia en el favorito. Se revocó la clave. El montaje de carpeta SSHFS continuó legible después del cierre de Explorer. También pasaron la automatización manual, el sondeo en 7.678 ms y las tres comprobaciones de extracción. Esta variante incluye el recorrido ordinario, por lo que no se suman los conteos.

## Candidata a66260d

Tras recompilar en depuración con los manifiestos de `0.12.0-rc.1`, se repitió el ensayo de eliminación y reapertura (9 y 2 comprobaciones). A continuación se ejecutó el smoke ordinario con 12.000 entradas por defecto. Las **212 comprobaciones pasaron** con salida 0. El listado inicial observado tardó 4.075 ms, la primera página del directorio de prueba 623 ms, el listado completo 6.212 ms y la primera miniatura 45 ms. La copia de 8 MiB tardó 1.158 ms y el sondeo de codificadores 1.835 ms. Estas cifras describen una ejecución funcional en VM.
