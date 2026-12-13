# Rendimiento observado

## Ventana nativa de depuración

Muestras del 13 de diciembre de 2026, antes de editar (269df56) y tras 21bc149. Debian 13, WebKitGTK 2.52.6, invitado User-Mode Linux de 4 GiB, Xvfb 1440×960, X11, renderizado por software, ventana de 1180×680. Host con cuota de cuatro CPU. Se usó `npm run build:debug` y la misma carpeta tmpfs de 1.000 archivos vacíos numerados de 0000.txt a 0999.txt. El segundo inicio reutilizó el perfil del invitado. No se vació la caché del host.

| Estado | Ventana ms | RSS KiB | PSS KiB | Privada KiB | CPU ticks a 5 y 10 s |
| --- | ---: | ---: | ---: | ---: | ---: |
| Base, perfil nuevo | 2504,1 | 444956 | 278391 | 185968 | 533 → 804 |
| Cambio, perfil nuevo | 2535,5 | 443348 | 278276 | 187444 | 592 → 847 |
| Base, segundo inicio | 1993,5 | 439172 | 271666 | 178416 | 604 → 1004 |
| Cambio, segundo inicio | 1977,2 | 437452 | 269548 | 176104 | 604 → 964 |

Se midió desde el lanzamiento hasta detectar la ventana con `xwininfo -root -tree` cada 100 ms. A los 5 y 10 s se recorrieron los hijos de cada hilo mediante procfs y se sumó una vez por PID `smaps_rollup` (privada limpia y sucia) y utime más stime de `stat`. La tabla muestra memoria a 10 s. En el segundo inicio el RSS de WebKitWebProcess pasó de 190504 a 190604 KiB y WebKitNetworkProcess de 61760 a 61792 KiB. RSS suma páginas compartidas. PSS reparte su coste. Se terminó el grupo de medición tras la muestra, independientemente de las pruebas de cierre real.

Una pareja por estado es insuficiente para atribuir una mejora. La aparición de la ventana precede al listado utilizable y la CPU incluye inicialización. Estas mediciones no son comparables con el histórico de Hyprland. El primer inicio fue ligeramente más lento. El solapamiento de preferencias, la liberación de mapas de imágenes y el descarte de estados de red idénticos reducen trabajo potencial, sin evidencia de una reducción importante en memoria.

## Binario optimizado de la rama

Se repitió el procedimiento de 1.000 archivos en un invitado nuevo con el ejecutable de producción identificado en [Distribución](RELEASE_CHECKLIST.md). En el segundo inicio, a los 10 s, el proceso principal aportó 167168 KiB de RSS, WebKitWebProcess 191168 y WebKitNetworkProcess 61760. No se midió la versión optimizada de la base en este entorno.

| Perfil | Ventana ms | RSS MiB | PSS MiB | Privada MiB | CPU ticks a 5 y 10 s |
| --- | ---: | ---: | ---: | ---: | ---: |
| Nuevo | 2374,7 | 377,57 | 223,25 | 141,11 | 528 → 772 |
| Segundo inicio | 2280,3 | 410,25 | 246,29 | 154,97 | 604 → 832 |

Estas cifras no demuestran reposo ni una fuga. Tampoco permiten sustituir el umbral de RSS solicitado por una medida de PSS inferior.

## Listado simulado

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
