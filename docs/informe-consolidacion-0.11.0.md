# Tanatl 0.11.0 · informe de consolidación

La revisión parte de `da1078d` en `feat/multimedia-adaptativa`. La candidata de evaluación conserva Rust, Tauri 2 y la versión 0.11.0. Se probó en **IdeapadS81**, con Ryzen 5 PRO 230 de 12 CPU lógicas, Radeon 760M, WebKitGTK 2.54.4 y Linux 7.3.7. La carpeta del repositorio reside en Btrfs sobre NVMe. `/tmp` es tmpfs. Las pruebas gráficas y de operaciones utilizan únicamente archivos y perfiles sintéticos.

## Arquitectura y correcciones

| Área | Hallazgo y decisión |
| --- | --- |
| Ventanas y WebKitGTK | Wry 0.57.1 retenía una vista por cierre a través del callback de IPC. Se actualizó a Wry 0.57.3, que conserva una referencia débil en ese callback. El registro de carpetas, el registro de arrastre, los tokens de vídeo y las tareas siguen liberándose por etiqueta de ventana. [Corrección original de Wry](https://github.com/tauri-apps/wry/pull/1939) |
| Git | La consulta inicial usa referencias y commits. La autorización para el árbol de trabajo y las operaciones se otorga por sesión y por identidad de la raíz, directorio Git y directorio común. Un cambio en la configuración efectiva, incluidos los archivos incluidos, invalida la autorización. Se comprueba de nuevo antes de las operaciones. En inspección se desactivan hooks, fsmonitor y verificación de firmas. Los diffs de commits excluyen ayudantes de diff y conversores de texto. La comparación directa abre el padre sin seguir enlaces. Los remotos requieren URL efectiva HTTPS o SSH y cada operación que pueda usar gestores de credenciales exige confirmación. |
| IPC, capacidades y navegación | La ventana de Fotos conserva su lista, medios, arrastre, preferencias de tema y operaciones de archivo. El puente del visor rechaza análisis, administración de conexiones y lanzamiento de terminales. Las solicitudes del gestor de archivos se consumen desde ventanas del explorador. En producción, la navegación interna se limita al origen de Tauri. Se conservan CSP y permisos del archivo de capacidades. |
| Automatización y diario | Desactivar Reglas de archivos retira el despachador de reglas y bloquea nuevos trabajos automáticos. La autorización y configuración de las reglas quedan disponibles al reactivar la herramienta. La simulación comprueba que el nombre sea representable antes de incorporarlo al informe. Se siguen leyendo diarios v1–v4. La recuperación requiere una identidad suficiente antes de actuar y conserva la salida verificada cuando el origen exige revisión. |
| Búsqueda e inteligencia | Los índices usan consentimiento, límites, actualización incremental y cancelación. El cliente de Ollama usa la dirección de loopback fija, descarta el entorno del proceso y exige HTTP 200 en el endpoint esperado. Rechaza metadatos de modelos remotos y comprueba la capacidad local de embeddings antes de enviar fragmentos. |
| Documentos y multimedia | El código conserva el aislamiento de LibreOffice, el perfil independiente, los límites de procesos y el tratamiento de macros. La extracción de PDF a texto usa Poppler en bubblewrap. Para DOCX y ODT se lee solo el miembro XML previsto, se acota la expansión y se rechazan DTD. La conversión y las miniaturas conservan sus límites adaptativos. |
| Dependencias y Electron | Se actualizaron `url` a 2.5.9 y `cookie` a 0.18.3, y se sustituyó la versión retirada de `pin-project-lite`. Los archivos heredados de Electron permanecen como referencia histórica fuera de `frontendDist`. El producto empaqueta `frontend/`. [Aviso de URL](https://rustsec.org/advisories/RUSTSEC-2026-0592.html) · [Aviso de Cookie](https://rustsec.org/advisories/RUSTSEC-2026-0594.html) |
| CI | Tres trabajos independientes comprueban núcleo y frontend, compilación de Tauri y dependencias. El token tiene permisos de lectura y checkout omite persistir credenciales. Las pruebas reales de WebKit, hardware, red y modelo se ejecutan aparte. [Workflow de verificación](../.github/workflows/verify.yml) |

## Pruebas y entorno

| Comprobación | Resultado |
| --- | --- |
| Núcleo y frontend | 217 pruebas del núcleo aprobadas y 10 opcionales omitidas en la pasada general. Los controles del frontend verificaron los 68 métodos del puente, navegación y persistencia, cancelación de miniaturas, conflictos, operaciones parciales y manejo de credenciales. |
| Tauri | 9 pruebas aprobadas, incluido el disparador de un minuto con espera real y la cancelación entre ventanas. Compilaciones de depuración y optimizada aprobadas. Rustfmt y Clippy con `-D warnings` aprobados en ambos crates. |
| Plataforma gráfica | 208 comprobaciones con WebKitGTK en Hyprland/Wayland por montaje, 100 000 entradas en tmpfs o Btrfs y afinidad de dos CPU. KWin virtual 6.8.3 pasó otras 208 en Wayland y 208 en Xwayland 24.1.15 con 1 000 entradas. Se verificaron el atajo de paleta, el diálogo de permisos Git, navegación por teclado, persistencia, progreso y cancelación. La afinidad limita el número de CPU utilizables en el portátil de prueba. KWin virtual cubre el compositor y ambas rutas de GTK. |
| Recuperación | 17 pruebas en Btrfs y el ensayo separado de sustitución real mediante bind en un espacio privado. Incluyen muerte inesperada del proceso, diarios anteriores y dañados, reintentos concurrentes, publicación por pasos, conflictos y cruce de Btrfs con tmpfs. Se verificaron modo y atributos extendidos en archivos temporales. Las pruebas del núcleo también comprueban el rechazo o la omisión segura de rutas no UTF-8 en Git y automatización. |
| Servicios y conversores | Aprobadas las pruebas separadas de Poppler, SSHFS y WebDAV con servidores desechables de loopback y las de API de embeddings simulada. FFmpeg canceló una codificación activa y preservó datos en salidas concurrentes. En la Radeon 760M se confirmaron los perfiles de VA-API y una codificación H.264 con `h264_vaapi`. Hay pruebas con PATH vacío para los conversores ausentes y con Tailscale ausente. |
| CI y auditoría | El workflow pasó `actionlint` 1.7.12. `cargo audit` con la base RustSec `7720381` reportó cero vulnerabilidades en ambos archivos de bloqueo, cuatro avisos de paquetes sin mantenimiento en el núcleo y siete en Tauri, y un aviso informativo de GLib en cada uno. `npm audit` reportó cero vulnerabilidades. La primera ejecución en el runner de GitHub queda pendiente. |

## Recuperación de memoria al cerrar ventanas

Se abrieron y cerraron 50 ventanas secundarias en el mismo proceso, usando el botón real de cierre. Se tomaron muestras de `/proc/*/smaps_rollup` cinco segundos después de los ciclos acumulados 10, 25 y 50. Los RSS sumados pueden contabilizar páginas compartidas varias veces. PSS reparte esas páginas entre procesos y USS cuenta la memoria privada.

| Ciclos | RSS anterior / actualizado (MiB) | PSS anterior / actualizado (MiB) | USS anterior / actualizado (MiB) | Procesos anterior / actualizado |
| ---: | ---: | ---: | ---: | ---: |
| 0 | 510,8 / 506,3 | 294,0 / 293,2 | 244,8 / 245,5 | 3 / 3 |
| 10 | 2 765,6 / 515,9 | 972,1 / 302,8 | 842,0 / 254,3 | 13 / 3 |
| 25 | 5 902,8 / 518,2 | 1 709,2 / 305,0 | 1 564,7 / 256,6 | 28 / 3 |
| 50 | 9 977,6 / 518,3 | 1 776,2 / 305,1 | 1 624,5 / 256,8 | 53 / 3 |

Con Wry 0.57.3, WebKitGTK se mantuvo entre 178,6 y 179,2 MiB PSS en las muestras en reposo. Tanatl pasó de 114,6 a 126,2 MiB PSS en el proceso principal y cambió menos de 1 MiB entre los ciclos 25 y 50. La caché de miniaturas y la cola quedaron vacías y los observadores regresaron a tres tras cada cierre. Las herramientas de imágenes similares, FTS5, semántica, paleta, automatización y Git iniciaron desactivadas. El arranque hasta la primera carpeta interactiva fue de 618 ms en esta ejecución instrumentada. La muestra de una ventana secundaria en el ciclo 50 tardó 338 ms.

## Apertura de carpetas y operaciones

La comparación pareada usa los binarios optimizados en la misma sesión Hyprland, un perfil nuevo por ejecución y la misma colección sintética por tamaño, con imágenes, PDF, vídeo y texto. Los valores son una ejecución por tamaño y montaje. El tiempo mide el mapeo inicial de la ventana. La interactividad y la navegación se miden por separado en el smoke.

| Archivos | tmpfs PSS anterior / actual (MiB) | tmpfs ventana anterior / actual (ms) | Btrfs/NVMe PSS anterior / actual (MiB) | Btrfs/NVMe ventana anterior / actual (ms) |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 283,4 / 284,7 | 351 / 382 | 289,7 / 287,5 | 315 / 297 |
| 1 000 | 296,8 / 298,3 | 318 / 307 | 296,1 / 296,7 | 315 / 311 |
| 10 000 | 301,4 / 300,3 | 316 / 301 | 304,2 / 304,5 | 313 / 348 |
| 50 000 | 319,0 / 322,5 | 308 / 303 | 328,5 / 326,5 | 314 / 310 |
| 100 000 | 344,8 / 347,6 | 314 / 300 | 354,4 / 357,3 | 316 / 298 |

Con 100 000 entradas, el candidato marcó 562,9 MiB RSS, 297,8 MiB USS y 2,5 % de una CPU lógica en reposo en tmpfs. En Btrfs marcó 573,1 MiB RSS, 307,3 MiB USS y 3,0 % de una CPU. La actividad media en los cuatro primeros segundos fue 47,2 % y 50,3 %, respectivamente. Las cifras de una sola apertura varían con la sesión y el estado de caché.

En la comparación de referencia separada, dos repeticiones por tamaño y programa en tmpfs dieron en 100 000 entradas 338,4 MiB PSS y 285 ms de ventana para `da1078d`, 335,3 MiB y 330 ms para Tanatl 0.8.1, y 178,9 MiB y 232 ms para Dolphin 26.08.3. La campaña de referencia y la final usan una espera de estabilización configurada por separado. Thunar no estaba disponible.

Se repitió la comparación con Dolphin y el binario final en tmpfs, con dos repeticiones por programa y tamaño. Con 1 000 entradas, las medianas de PSS y mapeo fueron 296,6 MiB y 312 ms para la candidata, 295,3 MiB y 312 ms para `da1078d`, y 69,6 MiB y 298 ms para Dolphin. Con 100 000 entradas fueron 347,0 MiB y 311 ms, 345,2 MiB y 306 ms, y 183,1 MiB y 238 ms, respectivamente. En esta última colección el consumo en reposo durante el intervalo de dos segundos fue 4,5 %, 3,5 % y 0,0 % de una CPU lógica.

El smoke de depuración con afinidad de dos CPU mide las fases visibles desde la interfaz e incluye la espera del sondeo de finalización. FFmpeg n9.1 por separado codificó en tmpfs un clip 720p de cuatro segundos con medianas de 1,067 s con un hilo y 0,516 s con dos o cuatro hilos de codificación, tres repeticiones y comprobación de 120 fotogramas por salida. La batería comprobó trabajos simultáneos mediante dos conversiones con colisión, dos reglas con un directorio compartido y una cancelación desde otra ventana. Las cifras del clip son del proceso FFmpeg.

| Operación de la interfaz | tmpfs, 100 000 entradas (ms) | Btrfs/NVMe, 100 000 entradas (ms) |
| --- | ---: | ---: |
| Navegar a la carpeta grande y mostrar la primera página | 104 | 79 |
| Terminar el listado completo | 2 766 | 2 944 |
| Generar una miniatura | 19 | 18 |
| Buscar texto en la búsqueda avanzada | 452 | 403 |
| Crear un índice FTS5 / consultar un fragmento | 52 / 51 | 103 / 51 |
| Indexar huellas de imágenes | 51 | 51 |
| Copiar y verificar 8 MiB | 441 | 441 |
| Convertir una imagen | 102 | 101 |
| Mover mediante una regla | 58 | 112 |

## Calidad y recursos de inteligencia local

Se usaron 16 documentos sintéticos en español y nueve consultas con un documento relevante conocido por consulta. El núcleo, Ollama 0.40.19 y EmbeddingGemma GGUF se ejecutaron en un espacio de red privado con loopback como única interfaz y modo sin nube. La distribución temporal de Ollama se verificó con su firma de Arch y se comprobaron los SHA‑256 del manifiesto y los blobs del modelo. El índice registró el digest `85462619ee721b466c5927d109d4cb765861907d5417b9109caebc4e614679f1`.

| Método sobre nueve paráfrasis | Recall@3 | Precision@3 | MRR@3 | Indexación | Mediana por consulta | Índice |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| FTS5 | 0/9 | 0 | 0 | 2 ms | 0,235 ms | 49 152 bytes |
| EmbeddingGemma | 9/9 | 0,333 | 1,00 | 12 778 ms | 836 ms | 90 112 bytes |

FTS5 encontró 9/9 al consultar por los términos presentes en los documentos. EmbeddingGemma colocó el único documento marcado como relevante en primer lugar en las nueve paráfrasis. Todos los resultados apuntaron a archivos reales del conjunto de prueba. El núcleo reutilizó el índice semántico en 37 ms con los documentos intactos y renovó un documento modificado en 835 ms. Se comprobó que cancelar conserva el índice confirmado, que se puede retomar la actualización y borrar ambos índices y sus auxiliares. El cambio de digest y dimensión se comprobó en el proveedor de prueba del protocolo.

Ollama alcanzó 727,1 MiB RSS, 719,6 MiB PSS y 719,3 MiB USS. El proceso de prueba del núcleo de Tanatl alcanzó 35,9 MiB RSS, 24,4 MiB PSS y 23,2 MiB USS. Esta medición del núcleo semántico se hizo sin WebKitGTK. El conjunto es sintético y pequeño. Las cifras describen este modelo, esta máquina y estas consultas.

## Riesgos y criterios de publicación

| Prioridad | Estado |
| --- | --- |
| Crítica | La batería de pruebas realizada no identificó un fallo crítico reproducible de pérdida de archivos, ejecución antes de autorizar un repositorio o envío externo de fragmentos. La evaluación no es una certificación de ausencia de fallos. |
| Alta | Queda pendiente comprobar cortes de alimentación y escrituras concurrentes de otros programas en volúmenes de publicación físicos y remotos. La batería actual verifica interrupción del proceso y entradas que cambian durante la recuperación. |
| Media | Los permisos Git de sesión permiten a un repositorio autorizado ejecutar su configuración. El mismo usuario todavía puede cambiar un programa permitido entre la comprobación y su ejecución. Ollama debe ser una instancia de confianza. Una aplicación ajena capaz de escuchar localmente podría falsear su API. La prueba del modelo real usa un espacio de red aislado para acreditar la ausencia de salida. |
| Media | RustSec conserva advertencias de mantenimiento y la advertencia de `glib::VariantStrIter` en la pila GTK 3. No se usa esa interfaz directamente en el código de Tanatl. Su migración completa requiere coordinación con Tauri y GTK. [Aviso de GLib](https://rustsec.org/advisories/RUSTSEC-2024-0429.html) |
| Baja | Los benchmarks de tan pocos casos comparan escenarios concretos. Hace falta ampliar el corpus semántico, incluir otros dispositivos y repetir la medición bajo presión y almacenamiento remoto antes de generalizar. |

Quedan pendientes una sesión completa de KDE Plasma, XFCE y Xorg nativo, un equipo físico de dos núcleos, Intel Quick Sync y NVIDIA NVENC. Las pruebas físicas de almacenamiento cubren Btrfs sobre NVMe. Ext4, XFS, HDD y SSD SATA requieren volúmenes dedicados. SSHFS/SFTP y WebDAV se probaron en loopback. Quedan pendientes SMB, NFS, una Tailnet autorizada y mediciones de rendimiento sobre montajes remotos. La pérdida del identificador único del montaje se verificó con un diario alterado y la sustitución de montaje con un bind real. Queda por repetir la primera prueba en un kernel antiguo.

La eliminación de un índice retira la base SQLite y sus auxiliares conocidos, incluidos el diario, WAL y memoria compartida si existen. Se comprobó que después no se consultan fragmentos ni vectores. Esta eliminación opera al nivel de archivos. Los bloques liberados pueden seguir en la memoria del dispositivo, en instantáneas Btrfs, respaldos u otras copias. SSD, TRIM y el controlador deciden cuándo se reciclan físicamente esos bloques.

El estado es de candidata local. Para decidir una publicación, falta confirmar CI en el runner configurado y repetir recuperación y compatibilidad en los entornos que se distribuirán. Las dependencias opcionales son Ollama y un modelo local para semántica, Poppler y bubblewrap para leer PDF, LibreOffice para conversiones de oficina, FFmpeg e ImageMagick para conversión multimedia, e implementaciones del protocolo de red para conexiones.

Los JSON de la campaña están en `.artifacts/consolidacion/` en IdeapadS81. Los programas y comandos que los generaron están en [TESTING.md](../TESTING.md#consolidación-de-0110). Las mediciones pareadas de Wry y de carpetas preceden a los dos ajustes finales para nombres no UTF-8 e inspección Git. La versión con esos ajustes volvió a superar Clippy, ambas compilaciones y el smoke.
