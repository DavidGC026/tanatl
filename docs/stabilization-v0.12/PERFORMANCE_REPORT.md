# Rendimiento observado

## Comprobación de regresión de RC2

El 13 de diciembre se alternaron los binarios de producción de RC1 (`a66260d`) y RC2 (`8263a3b`) en el orden RC1, RC2, RC2, RC1. Se comprobaron sus SHA-256 antes de procesar las lecturas. Cada bloque arrancó dos veces sobre un perfil temporal nuevo compartido por ese par, con 1.000 archivos y un servidor X dedicado. Se usaron User Mode Linux con 4 GiB, Xvfb a 1440×960, X11 y renderizado por software. Se esperó a que terminaran los demás trabajos. La segunda apertura de cada bloque reutiliza el perfil. No se vaciaron las cachés del sistema entre bloques.

```sh
dbus-run-session -- xvfb-run -a -s '-noreset -screen 0 1440x960x24' python3 -B scripts/benchmark-session.py --startup /ruta/al/ejecutable
```

La latencia mide la aparición de una ventana con dimensiones visibles mediante `xwininfo`. Los demás valores son medianas del árbol de procesos diez segundos después de esa aparición. Se guardan también las lecturas de cinco segundos en `mediciones/arranque.json`. Los valores de memoria del JSON están en KiB. Las medianas se muestran en MiB.

| Métrica | RC1 | RC2 | Cambio |
| --- | ---: | ---: | ---: |
| Ventana visible en ms | 1.136,5 | 1.042,0 | −8,32 % |
| RSS en MiB | 411,33 | 412,23 | +0,22 % |
| PSS en MiB | 246,37 | 249,34 | +1,21 % |
| Memoria privada en MiB | 154,71 | 159,61 | +3,17 % |
| Ticks de CPU acumulados | 833,5 | 759,5 | −8,88 % |
| Procesos vivos | 3 | 3 | 0 % |
| ELF en bytes | 19.301.184 | 19.384.384 | +0,43 % |

Las cuatro observaciones de arranque fueron 2.495, 771, 1.177 y 1.096 ms en RC1 y 1.319, 811, 1.273 y 712 ms en RC2. La amplitud de los tiempos y el tamaño muestral impiden afirmar una aceleración estable. El aumento privado observado fue 4,90 MiB. Conviene repetirlo en DVG OS antes de distribuir. No se observó un salto grande de consumo en este recorrido. La prueba no mide fugas en sesiones prolongadas. Los objetivos históricos de RSS y latencia siguen pendientes y no se comparan con Xvfb.

## Segunda fase desde e713ce1

El cambio de `9602d45` conserva la paginación por perfil. Al desplazar Detalles se reaprovechan las filas existentes cuando coinciden la vista y el tipo de contenido. Se actualizan los datos asociados a los nodos. Se evita mantener el observador de miniaturas sin elementos que observar. No se cambiaron los límites de memoria ni las políticas de almacenamiento lento para favorecer la medición.

### Listado con 100.000 entradas

| Banco | Versión | Lecturas | Primer lote ms | Listado ms | Desplazamiento ms | Filas / DOM |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Chromium, IPC simulado | e713ce1 | 51 | 48,10 | 459,35 | 4,45 | 24 / 281 |
| Chromium, IPC simulado | Fase 2 | 51 | 48,65 | 437,20 | 1,70 | 24 / 281 |
| WebKitGTK nativo, primera pareja | e713ce1 | 200 | 566 | 26.163 | 36 | 24 / 421 |
| WebKitGTK nativo, primera pareja | Fase 2 | 200 | 1.212 | 28.223 | 5 | 24 / 421 |
| WebKitGTK nativo, orden inverso | Fase 2 | 200 | 624 | 22.334 | 5 | 24 / 421 |
| WebKitGTK nativo, orden inverso | e713ce1 | 200 | 864 | 25.327 | 14 | 24 / 421 |

En Chromium 156.0.8078.79 se usaron cuatro recorridos por versión alternando el orden, con el mismo guion y páginas sintéticas. La tabla usa la mediana entre recorridos. Hubo 12.069.894 bytes de datos simulados por listado en ambos casos. En 30 desplazamientos se reutilizó la primera fila visible 30 veces frente a cero. Se cotejaron nombres, rutas y un clic tras reciclar. La regresión histórica de 5,3 a 7,7 ms motivó este trabajo. Los tiempos absolutos varían entre series, de modo que se usa la comparación emparejada. Se mantienen las 51 solicitudes del escenario de almacenamiento rápido.

Se ejecutó también el frontend de cada revisión con su núcleo nativo en un invitado UML de 4 GiB, tmpfs, Xvfb 1440×960, renderizado por software y binarios debug con el mismo arnés. En ambos casos el perfil efectivo fue ligero, con 200 lecturas de 500 elementos. Las llamadas contadas corresponden a `readdirPaged`. No se capturó el total de bytes IPC nativos. Se comprobó la unicidad y la ruta de cada fila visible en 30 posiciones. La medida de desplazamiento corresponde a la muestra central superior de 30 reconstrucciones con cálculo de geometría. Los percentiles 95 respectivos fueron 131, 38, 24 y 38 ms en el orden de la tabla. La dispersión en el listado completo y la actividad de otras VMs impiden atribuirle una mejora. Hay evidencia consistente de menor coste al mover la lista. El perfil ligero en esta VM sigue tardando más de 22 segundos en completar la carpeta.

### Reproducir las mediciones

```sh
base=$(mktemp -d)
git archive e713ce1 frontend | tar -x -C "$base"
python3 -B scripts/benchmark-renderer.py "$base" . . "$base" "$base" . . "$base"
npm run build:debug
dbus-run-session -- xvfb-run -a -s '-screen 0 1440x960x24' python3 -B scripts/benchmark-session.py --large src-tauri/target/debug/tanatl
dbus-run-session -- xvfb-run -a -s '-screen 0 1440x960x24' python3 -B scripts/benchmark-session.py --minutes 60
npm run build
dbus-run-session -- xvfb-run -a -s '-noreset -screen 0 1440x960x24' python3 -B scripts/benchmark-session.py --startup src-tauri/target/release/tanatl
```

Se requiere Python con Playwright y Chromium para la simulación, además de xwininfo y procfs para el invitado. Las sesiones nativas usaron `GDK_BACKEND=x11`, `LIBGL_ALWAYS_SOFTWARE=1` y `WEBKIT_DISABLE_DMABUF_RENDERER=1`. Las pruebas se lanzaron en usuarios desechables. Para repetir el listado del punto de partida, extraer el árbol completo de e713ce1 en un directorio independiente y copiar allí `tests/smoke.js` del banco de fase 2 antes de compilar debug. Para repetir la navegación inicial se usó el arnés de a20d7f3 sobre el código de e713ce1. El comparador de arranque utiliza el binario de producción sin arnés.


### Arranque de producción con 1.000 archivos

Se alternaron cuatro perfiles temporales en orden base, cambio, cambio, base. Cada perfil se abrió dos veces. La tabla resume la mediana de dos observaciones por casilla. Se midió hasta detectar una ventana visible por su nombre y dimensiones en el árbol de X11, sondeado cada 100 ms. La memoria es la suma por PID de smaps_rollup a los 10 s. La CPU toma la diferencia de ticks entre 5 y 10 s, con 100 ticks por segundo por núcleo, incluyendo inicialización de WebKitGTK. La muestra del proceso principal incluye los hijos de todos sus hilos. RSS puede contar páginas compartidas varias veces. PSS reparte ese coste y privada suma Private_Clean y Private_Dirty.

| Revisión | Perfil | Ventana ms | RSS MiB | PSS MiB | Privada MiB | CPU de un núcleo (%) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| e713ce1 | Nuevo | 1901,00 | 390,53 | 227,42 | 143,75 | 78,30 |
| e713ce1 | Reapertura | 2877,00 | 418,34 | 254,05 | 162,83 | 88,60 |
| Fase 2 | Nuevo | 1788,00 | 421,85 | 253,66 | 166,54 | 75,70 |
| Fase 2 | Reapertura | 2978,50 | 411,43 | 246,86 | 156,05 | 90,40 |

El primer arranque crea un perfil. No se expulsaron las cachés del kernel. La aparición de la ventana precede al listado utilizable. No se trata de una medición de reposo. La máquina compartió CPU con otros ensayos y el orden alternado limita solo parte del ruido. Los resultados no demuestran el objetivo de 250 ms ni los de 250 o 200 MiB de RSS. No se comparan con Hyprland.

### Navegación sostenida en modo debug

Cada visita cambia de carpeta entre 24 PNG, 24 PDF y 10.000 archivos, espera el listado, se desplaza y descansa tres segundos. La sesión de referencia activa una segunda ventana y un segundo panel después de la muestra de 30 minutos. La columna de paneles corresponde a la primera ventana. Las visitas y el DOM también se cuentan en esa ventana. La CPU agrega todos los procesos aún presentes y se calcula desde la muestra anterior de cinco minutos.

| Revisión | Min | Ventanas / paneles | Visitas | DOM | RSS MiB | PSS MiB | Privada MiB | CPU de un núcleo (%) |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| e713ce1 | 5 | 1 / 1 | 66 | 588 | 482,29 | 319,17 | 228,62 | 45,80 |
| e713ce1 | 15 | 1 / 1 | 195 | 588 | 502,50 | 339,37 | 248,82 | 44,94 |
| e713ce1 | 30 | 1 / 1 | 388 | 321 | 500,91 | 337,78 | 247,23 | 46,87 |
| e713ce1 | 35 | 2 / 2 | 437 | 448 | 729,96 | 421,07 | 279,04 | 82,83 |
| e713ce1 | 45 | 2 / 2 | 546 | 511 | 713,07 | 404,00 | 261,79 | 84,64 |
| e713ce1 | 60 | 2 / 2 | 684 | 511 | 737,67 | 428,59 | 286,38 | 86,15 |
| Fase 2 | 5 | 1 / 1 | 65 | 345 | 495,54 | 332,48 | 242,00 | 45,50 |
| Fase 2 | 15 | 1 / 1 | 189 | 588 | 491,44 | 328,37 | 237,88 | 48,52 |
| Fase 2 | 30 | 1 / 1 | 377 | 345 | 494,97 | 331,90 | 241,41 | 50,20 |

En la sesión de fase 2 el pico observado después del calentamiento fue 516,49 MiB de RSS a los 10 minutos y la última muestra 494,97 MiB. Las tres medidas a 30 minutos son algo menores que en la base. Hay oscilaciones y diferencias de actividad entre recorridos. No se observó crecimiento monótono. El cambio de configuración tras el minuto 30 hace que la segunda mitad de la referencia no sea comparable con una sola ventana. La serie de 60 minutos corresponde exclusivamente a la base. La fase 2 se midió 30 minutos con una ventana. Repetir una hora con ambas revisiones en el equipo objetivo antes de afirmar que se eliminó una fuga.

En la primera serie de arranque, GTK no pudo inicializarse en el octavo lanzamiento. Se descartó la serie incompleta y se volvió a medir con Xvfb `-noreset` en todas las ejecuciones. Hubo de tres a cuatro procesos en las muestras completas. Las ocho aperturas finalizaron en el segundo ensayo. La variación entre arranques supera algunas diferencias entre medianas. Se midió la aplicación antes del cambio de versión de los manifiestos, con el código de producción de fase 2. Los resultados se conservan también en JSON fuera del repositorio.

La CPU durante la navegación representa trabajo repetido. No se ha aislado el coste de recolección de basura ni el de cada decodificador o proceso auxiliar. La duración se mide con tiempo de la interfaz y la contabilidad con el kernel invitado. Es posible que un proceso termine entre muestras. El dato de CPU es una aproximación. Las pruebas nativas de red recorrieron directorios y archivos reales de los servidores desechables, sin una serie cronometrada de 60 minutos sobre NAS.

## Histórico de fase 1

### Ventana nativa de depuración

Muestras del 13 de diciembre de 2026, antes de editar (269df56) y tras 21bc149. Debian 13, WebKitGTK 2.52.6, invitado User-Mode Linux de 4 GiB, Xvfb 1440×960, X11, renderizado por software, ventana de 1180×680. Host con cuota de cuatro CPU. Se usó `npm run build:debug` y la misma carpeta tmpfs de 1.000 archivos vacíos numerados de 0000.txt a 0999.txt. El segundo inicio reutilizó el perfil del invitado. No se vació la caché del host.

| Estado | Ventana ms | RSS KiB | PSS KiB | Privada KiB | CPU ticks a 5 y 10 s |
| --- | ---: | ---: | ---: | ---: | ---: |
| Base, perfil nuevo | 2504,1 | 444956 | 278391 | 185968 | 533 → 804 |
| Cambio, perfil nuevo | 2535,5 | 443348 | 278276 | 187444 | 592 → 847 |
| Base, segundo inicio | 1993,5 | 439172 | 271666 | 178416 | 604 → 1004 |
| Cambio, segundo inicio | 1977,2 | 437452 | 269548 | 176104 | 604 → 964 |

Se midió desde el lanzamiento hasta detectar la ventana con `xwininfo -root -tree` cada 100 ms. A los 5 y 10 s se recorrieron los hijos de cada hilo mediante procfs y se sumó una vez por PID `smaps_rollup` (privada limpia y sucia) y utime más stime de `stat`. La tabla muestra memoria a 10 s. En el segundo inicio el RSS de WebKitWebProcess pasó de 190504 a 190604 KiB y WebKitNetworkProcess de 61760 a 61792 KiB. RSS suma páginas compartidas. PSS reparte su coste. Se terminó el grupo de medición tras la muestra, independientemente de las pruebas de cierre real.

Una pareja por estado es insuficiente para atribuir una mejora. La aparición de la ventana precede al listado utilizable y la CPU incluye inicialización. Estas mediciones no son comparables con el histórico de Hyprland. El primer inicio fue ligeramente más lento. El solapamiento de preferencias, la liberación de mapas de imágenes y el descarte de estados de red idénticos reducen trabajo potencial, sin evidencia de una reducción importante en memoria.

### Binario optimizado de la primera fase

Se repitió el procedimiento de 1.000 archivos en un invitado nuevo con el ejecutable de producción identificado en [Distribución](RELEASE_CHECKLIST.md). En el segundo inicio, a los 10 s, el proceso principal aportó 167168 KiB de RSS, WebKitWebProcess 191168 y WebKitNetworkProcess 61760. No se midió la versión optimizada de la base en este entorno.

| Perfil | Ventana ms | RSS MiB | PSS MiB | Privada MiB | CPU ticks a 5 y 10 s |
| --- | ---: | ---: | ---: | ---: | ---: |
| Nuevo | 2374,7 | 377,57 | 223,25 | 141,11 | 528 → 772 |
| Segundo inicio | 2280,3 | 410,25 | 246,29 | 154,97 | 604 → 832 |

Estas cifras no demuestran reposo ni una fuga. Tampoco permiten sustituir el umbral de RSS solicitado por una medida de PSS inferior.

### Listado simulado

`scripts/benchmark-renderer.py` usa Chromium 156.0.8078.79 y Playwright Python. Carga el HTML y los módulos locales con el inicio sustituido por una promesa resuelta. Simula un SSD, 100.000 nombres ASCII y respuestas JSON en memoria. Mide la función de listado y 30 desplazamientos programáticos con lectura de geometría. Tres muestras por versión, en el orden base, cambio, cambio, base, base, cambio.

| Mediana o recuento | 269df56 | f37cf00 |
| --- | ---: | ---: |
| Primera página, ms | 74,8 | 62,5 |
| Listado completo, ms | 1212,3 | 516,1 |
| Medianas de desplazamiento, ms | 5,3 | 7,7 |
| Llamadas a readdirPaged | 200 | 51 |
| Bytes de respuesta JSON | 12079281 | 12069894 |
| Filas visibles / elementos DOM | 24 / 281 | 24 / 281 |

Se mantuvieron las 500 entradas iniciales y se agruparon páginas posteriores de 2.000 solo en SSD/NVMe conocidos para listados de al menos 10.000 elementos, sin presión ni perfil ligero. Se verificaron 100.000 rutas distintas. Los desplazamientos empeoraron en esta muestra y requieren seguimiento. La virtualización limita el DOM pero el modelo retiene el listado. Los tiempos no incluyen el disco, la serialización de Rust ni el transporte real de Tauri. El mapa de imágenes terminó vacío en esta prueba de texto.

```sh
base=$(mktemp -d)
git archive 269df56 frontend | tar -x -C "$base"
python3 -B scripts/benchmark-renderer.py "$base" . . "$base" "$base" .
```

Faltan series en frío real, mediciones de reposo prolongado, perfil ligero, curvas de memoria tras navegación repetida, volumen IPC de todas las herramientas y tiempos de miniaturas con caché fría y caliente. Repetir en Hyprland con `scripts/benchmark-folders.py`, en KDE y XFCE, HDD, NAS de prueba y equipos de 2/4 y 4/8 núcleos/GiB. No se acreditan los objetivos de 250 ms, 250 MiB ni 200 MiB.
