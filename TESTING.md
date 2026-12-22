# Pruebas de Tanatl

En Linux, instala las dependencias del [README](README.md) y ejecuta desde la raíz

```sh
npm ci
npm test
cargo test --locked --manifest-path src-tauri/Cargo.toml
cargo check --locked --manifest-path src-tauri/Cargo.toml
npm run build:debug
npm run test:smoke
```

El smoke requiere una sesión gráfica y D-Bus. Usa archivos temporales y el binario de depuración. En CI se usa Xvfb. Las pruebas de integración con credenciales o montajes requieren cuentas y árboles desechables. Consulta [la matriz de estabilización](docs/stabilization-v0.12/REGRESSION_TESTS.md).

La [referencia de Electron](docs/legacy-electron/TESTING.md) se conserva por separado. El contrato histórico del puente está en `tests/bridge-contract.json`.

## Multimedia adaptativa

Ejecuta `npm test` y `npm run build:debug && npm run test:smoke` desde la raíz. Para la prueba de dos CPU usa `taskset -c 0,1 npm run test:smoke` con afinidad disponible en esas CPU. Las pruebas de conversión crean sus propios archivos. Las de LibreOffice necesitan bubblewrap y una instalación que incluya Writer, Calc e Impress. Si utilizas una instalación portátil, añade su directorio `program` al PATH del proceso de prueba. La prueba de ausencia de conversores utiliza un proceso hijo con un PATH vacío.

Para repetir la medición de FFmpeg ejecuta `python3 scripts/benchmark-conversion.py`. Los tiempos incluyen el arranque del proceso y la codificación de un clip sintético. Se verifica cada salida con ffprobe.

### Documentos y simulación de reglas

Para probar Writer, Calc e Impress con los mismos límites de Tanatl, añade el subdirectorio `program` de LibreOffice al principio del PATH. Ejecuta `cargo test --manifest-path crates/explorer-core/Cargo.toml --lib conversion::verification::real_office`. La prueba de Writer exporta PDF y comprueba la ida y vuelta entre ODT y DOCX. La de Calc e Impress exporta ODS, XLSX, ODP y PPTX. Hay dos entradas OOXML sintéticas en `crates/explorer-core/tests/fixtures/`. Los ensayos generan los paquetes OpenDocument en el directorio temporal. En la compilación alfa identificada en la hoja de ruta, la prueba comprueba el rechazo explícito de Calc y conserva las exportaciones de Impress.

Ejecuta `cargo test --manifest-path crates/explorer-core/Cargo.toml --lib automation::tests` para verificar los borradores, las omisiones, los conflictos, las etiquetas, los enlaces, la cancelación y el historial. El smoke de escritorio abre el diálogo real, simula una copia y un cambio de nombre y comprueba los dos directorios. Usa `TANATL_SMOKE_ENTRIES=100000 npm run test:smoke` para la carpeta grande.

### Recuperación del diario v2

`cargo test --manifest-path crates/explorer-core/Cargo.toml --lib transfers::recovery_tests` lanza procesos hijos sobre carpetas temporales. Cada hijo sale sin ejecutar destructores en la transición elegida. Se verifica la ventana entre rename y persistencia, el reintento concurrente, una segunda instancia, sustituciones, enlaces, colisiones, cambios posteriores y diarios antiguos. La prueba entre volúmenes utiliza /dev/shm además del directorio temporal habitual y requiere montajes distintos. La prueba de identidad de montaje cambia el ID persistido. No requiere privilegios de montaje. Un corte eléctrico, la reutilización física de inodos y un remontaje real de SMB, NFS o SSHFS requieren ensayos adicionales.

Las pruebas de automation::tests cubren el uso único de la selección por revisión, conflictos sobrevenidos, autorización de movimiento, cambios de archivo y exclusión de escrituras recientes. El smoke usa el diálogo de confirmación de la ventana para copiar un PDF sintético y comprueba el historial persistente.

Para comprobar notify, la apertura y la programación, ejecuta `cargo test --manifest-path src-tauri/Cargo.toml automation_watch`. Se observan los directorios temporales con notify y se adelanta el vencimiento del temporizador de prueba tras comprobar que se programó a un minuto. Se verifica la copia, la persistencia del resultado y la retirada del observador. Para sustituir un montaje conservando dispositivo e inodo, usa `unshare --user --map-root-user --mount --propagation private env TANATL_PRIVATE_MOUNT_TEST=1 cargo test --manifest-path crates/explorer-core/Cargo.toml replacing_mount_with_bind -- --ignored`. Requiere espacios de nombres de usuario y util-linux.

Las pruebas `git::tests` utilizan repositorios temporales, identidades de prueba y un remoto SSH desconectado en loopback. Cubren cambios preparados, historial, stash, nombres con corchetes, un índice editado desde otro proceso y conflictos de merge. El smoke abre el panel y compara el índice con el archivo de trabajo. Las pruebas no envían commits a un servidor.

Las pruebas `connections::tests` cubren ausencia del ejecutable, respuestas JSON de Tailscale, selección del nodo, filtrado de direcciones y rechazo de campos de credenciales. El smoke guarda un perfil WebDAV de un dominio .invalid mediante la interfaz sin intentar montarlo. Para comprobar un montaje se necesita un recurso autorizado y el backend GVfs correspondiente.

Las pruebas de recuperación interrumpen también un segundo proceso durante el reintento, quitan el destino antes de la siguiente apertura y comprueban que no se vuelve a publicar. Se prueba la caída entre el retiro de nombre y la eliminación del origen, la sustitución del directorio temporal con archivos ajenos, identidades sintéticas de inodo reutilizado y un escritor que mantiene abierto un archivo de mtime antiguo.

En IdeapadS81 se repitieron el smoke de Wayland sobre 100 000 entradas en tmpfs, el de afinidad limitada a dos CPU y el ensayo del temporizador de un minuto con `TANATL_QA_REAL_INTERVAL=1 cargo test --manifest-path src-tauri/Cargo.toml`. El entorno de dos CPU utiliza afinidad sobre el mismo portátil. Para la escritura activa se usa un descriptor abierto sobre un archivo sintético. El ensayo de montaje usa un bind real en un espacio de nombres de usuario.

Tras compilar el núcleo, ejecuta `python3 scripts/test-network-recovery.py` para lanzar las dos pruebas sobre loopback con rclone, sshfs, OpenSSH, fusermount3, iproute2 y util-linux. El ensayo opcional `isolated_sshfs_trust_auth_enumeration_and_roundtrip` usa un servidor SSH/SFTP desechable en loopback, dos claves de host distintas para comprobar la confianza y una clave de cliente temporal. Crea `fixture.txt` y `folder with spaces` en la raíz servida. La prueba monta por SSHFS, interrumpe un movimiento preparado hacia una carpeta temporal del montaje y reabre dos veces el diario local. Comprueba que la cola exige revisión, que conserva el origen y que el destino sigue vacío. En IdeapadS81 se ejecutó con `rclone serve sftp` en espacios de nombres privados de usuario, red y montaje. La prueba WebDAV de bisync usó otro servidor rclone de loopback.

### Centro de control con un servidor SSH real

`cargo test --locked server_health` levanta su propio `sshd` en loopback con llave y comprueba confianza, métricas, registros, reinicio fallido y cambio de llave. Requiere `openssh-server`. Para probar la contraseña usa una cuenta local desechable:

```sh
TANATL_SSH_PASSWORD_FIXTURE=puerto:usuario:contraseña cargo test --locked server_health -- --ignored
```

`npm run test:smoke` también recorre la página contra un servidor real si defines `FLUENT_SSH_FIXTURE_PORT` y `FLUENT_SSH_FIXTURE_FINGERPRINT`. La cuenta desechable `fluentfixture` necesita SFTP y `folder with spaces/nested.txt` en su carpeta personal, con el texto `Synthetic SFTP folder.`.

### Colisiones SSHFS en loopback

La variante rclone anterior comprueba el rechazo de publicaciones sin enlaces duros. En el cliente antiguo se usa `TANATL_TEST_OLD_SSHFS=1`. Para la variante de escritura usa una VM de red privada con sólo loopback, FUSE, SSHFS 3.7.7 y un servidor OpenSSH desechable con `internal-sftp` y enlaces duros. Usa una cuenta de prueba con una carpeta personal temporal que contenga `fixture.txt` y `folder with spaces/`. Prepara una clave de cliente de prueba autorizada y una entrada known_hosts alternativa con el mismo host y puerto y otra clave de servidor. Usa exclusivamente datos desechables.

En una sesión aislada de esa VM, exporta `FLUENT_SSHFS_TEST_HOST=127.0.0.1`, `FLUENT_SSHFS_TEST_PORT`, `FLUENT_SSHFS_TEST_USER`, `FLUENT_SSHFS_TEST_CLIENT_KEY` y `FLUENT_SSHFS_TEST_CHANGED_HOSTS`. Las dos últimas variables contienen las rutas de esos archivos de prueba. El controlador de la VM debe aportar `FLUENT_SSHFS_TEST_PASS` en el entorno del proceso de prueba, sin escribirlo en el historial, los argumentos ni el informe. No uses un agente SSH personal.

```sh
env -u SSH_AUTH_SOCK -u TANATL_TEST_OLD_SSHFS -u TANATL_TEST_SSHFS_NO_LINKS \
  cargo test --locked --manifest-path crates/explorer-core/Cargo.toml --lib \
  sshfs::integration_tests::isolated_sshfs_trust_auth_enumeration_and_roundtrip -- --ignored --exact
```

La prueba fija la huella del servidor efímero y abre dos montajes distintos del mismo recurso. En ocho rondas sincroniza dos escritores por barrera. Exige un solo ganador, verifica los bytes publicados y los del origen perdedor. Para dos carpetas exige ambos rechazos sin modificar los orígenes. El código está en `sshfs/publication.rs`. Para el caso sin enlaces, usa el mismo servidor con un cliente de prueba configurado con `-o disable_hardlink` y exporta `TANATL_TEST_SSHFS_NO_LINKS=1` en lugar de quitar esa variable. Ninguna ronda finita certifica todos los comportamientos de otro servidor.


### Organización por extensión, fecha o metadatos de audio

Ejecuta `cargo test --manifest-path crates/explorer-core/Cargo.toml --lib automation::tests` y `cargo test --manifest-path crates/explorer-core/Cargo.toml --lib transfers::recovery_tests`. Las pruebas crean su propio material de ensayo. La prueba de artista y álbum usa FFmpeg y ffprobe para generar dos pistas, incluida una etiqueta con separadores de ruta.

Los procesos hijos se interrumpen antes de crear la carpeta, después de crearla, después de verificarla, tras publicar su nombre y después de persistir un resultado. Las pruebas comprueban reutilización de la misma carpeta, sustitución de identidades, ausencia de movimientos duplicados, reconciliación del historial y conservación de los archivos cuando se requiere intervención. El smoke de escritorio abre una regla guardada, comprueba que la simulación no crea el destino y completa el movimiento desde el diálogo de confirmación.

### Acciones locales del diario v4

`npm test` incluye renombrado con preservación de identidad, modo y atributos, etiquetado que conserva atributos existentes, exclusión de rutas sustituidas, colisiones y reglas concurrentes. Las pruebas de `transfers::recovery_tests` interrumpen los procesos hijos en `EditIntent`, `EditPublicationGap`, `FolderPublicationGap` e `ItemCompleted`.

### Inteligencia local y paleta

`cargo test --manifest-path crates/explorer-core/Cargo.toml --lib intelligence` verifica dHash y pHash sobre imágenes redimensionadas, actualización incremental, exclusión de enlaces y rutas sensibles, extracción de HTML y OpenDocument, consultas Unicode, cancelación, archivos modificados y eliminación de una base dañada. `cargo test --manifest-path crates/explorer-core/Cargo.toml --lib pdf_text_is_read_in_the_isolated_reader -- --ignored` prueba texto real en un PDF sintético y requiere Poppler, bubblewrap y prlimit.

`python3 scripts/test-local-embeddings.py` usa un espacio de red privado con un servidor temporal de API compatible con Ollama. Verifica la integración HTTP, el cambio de digest y dimensión, la consulta del archivo real y la eliminación de vectores. Los vectores sintéticos no miden calidad semántica. Para usar un modelo real, abre **Herramientas → Administrar herramientas**, habilita **Buscar por significado**, selecciona una carpeta sintética y un modelo GGUF previamente instalado en Ollama local. Tanatl no descarga el modelo.

El smoke de escritorio verifica que las herramientas y la paleta están desactivadas al inicio. Después habilita la paleta y busca la acción de documentos, crea y elimina un índice FTS5, comprueba un fragmento real extraído de ODT y abre la comparación de un par obtenido de huellas. Añade también pruebas desde la interfaz para renombrar, etiquetar y crear carpetas con archivos sintéticos.

## Consolidación de 0.11.0

El [informe de consolidación](docs/informe-consolidacion-0.11.0.md) recoge las versiones, mediciones y límites de la verificación. El [workflow de GitHub Actions](.github/workflows/ci.yml) ejecuta formato, Clippy, pruebas (sin omitir las que exigen Poppler: `TANATL_REQUIRE_TOOLS`), la prueba nativa, el empaquetado y las auditorías de dependencias en trabajos separados. Las pruebas de escritorio y de servicios opcionales se ejecutan desde esta guía.

Para repetir la medición de ventanas compila el binario de depuración y ejecuta `python3 scripts/benchmark-windows.py --binary src-tauri/target/debug/tanatl --output .artifacts/ventanas.json`. La sonda usa 50 ciclos por defecto y toma muestras cinco segundos después de los ciclos 10, 25 y 50. El sistema necesita una sesión gráfica, Python con psutil y acceso a `/proc` para los procesos propios. El script falla si una ventana no se cierra o no entrega su confirmación. El ensayo sobre KWin virtual utiliza `python3 scripts/test-kwin-smoke.py --binary src-tauri/target/debug/tanatl --output .artifacts/kwin` y requiere KWin, D-Bus y Xwayland.

En Hyprland, `python3 scripts/benchmark-folders.py --apps tanatl --tanatl src-tauri/target/release/tanatl --reference-tanatl /ruta/a/tanatl-anterior --sizes 100 1000 10000 50000 100000 --runs 2 --settle-seconds 1 --json .artifacts/carpetas.json` mide cada binario contra la misma colección y alterna el orden. Añade `--fixture-parent /ruta/en/el/montaje` para escribir el material sintético en otro sistema de archivos. El resultado registra el sistema efectivo. `--apps tanatl dolphin thunar` añade los comparadores que estén instalados.

Para medir embeddings reales, prepara Ollama y un almacén de modelos que ya contenga EmbeddingGemma. Ejecuta `python3 scripts/benchmark-embeddings.py --ollama /ruta/a/ollama --models /ruta/al/almacen --output .artifacts/embeddings.json`. Si usas un paquete portátil añade `--libraries /ruta/a/las/bibliotecas`. El script emplea util-linux, iproute2 y psutil, abre un espacio privado de red con solo loopback y arranca su propia instancia. Usa documentos sintéticos y conserva los resultados por consulta, el digest del modelo y la memoria de ambos procesos. Prepara el modelo con autorización antes de ejecutar el script.
