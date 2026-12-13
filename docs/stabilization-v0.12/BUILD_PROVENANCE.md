# Procedencia de compilación de Tanatl

La revisión de compilación de RC2 es `8263a3b8356f20dd19bdf425e9a2f39b77dd14e6`. Los cambios posteriores de CI, la prueba gráfica y los informes se pueden consultar en la punta de `astra/hardening-rc2`. Para rehacer el artefacto de referencia, usar un árbol separado en esa revisión. Para compilar cualquier otra revisión, generar un manifiesto nuevo desde esa revisión.

```sh
git worktree add --detach ../tanatl-build 8263a3b8356f20dd19bdf425e9a2f39b77dd14e6
cd ../tanatl-build
npm ci --ignore-scripts
cargo fetch --locked --manifest-path src-tauri/Cargo.toml
cargo fetch --locked --manifest-path crates/explorer-core/Cargo.toml
export SOURCE_DATE_EPOCH=$(git show -s --format=%ct HEAD)
python3 -B packaging/production.py build
python3 -B packaging/test-production.py
out=$(mktemp -d)
bash packaging/deb.sh "$out"
mkdir "$out/arch"
bash packaging/arch/prepare.sh "$out/arch"
```

Se necesita Python 3.11 o posterior, binutils, Git, Node 22+, npm, Rust estable, compilador C y dependencias de desarrollo del [README](../../README.md). El comando de prueba admite un argumento opcional con la ruta de un binario anterior. Se utiliza una copia desechable. El directorio de salida del empaquetador debe estar fuera de las fuentes.

## Controles

1. `packaging/production.py` requiere Git limpio o las fuentes de Arch fijadas por `prepare.sh`. Calcula un SHA-256 ordenado de nombres y contenidos excluyendo los directorios de salida y dependencias descritos en `EXCLUDED`. Rechaza enlaces y comprueba versiones en npm, Tauri y Cargo.
2. Elimina el recibo anterior antes de compilar. `TANATL_BUILD_COMMIT` entra en el binario mediante `option_env!`. Cargo recibe `--locked` y `CARGO_NET_OFFLINE=true`. Cambiar de revisión modifica la entrada de compilación. La versión se consulta sin pantalla.
3. Comprueba otra vez las fuentes, la arquitectura ELF nativa, `DT_NEEDED`, la revisión incrustada y los indicadores QA. Escribe atómicamente `src-tauri/target/release/provenance.json` con la versión, commit, estado, hashes de fuentes, tres lockfiles y ELF, arquitectura, herramientas y dependencias directas. La revisión del árbol de herramientas por separado se obtiene con `cargo tree --locked` y `npm ls`.
4. `stage.sh` rechaza un registro ausente o distinto, coteja el SHA-256 y la identidad incrustada, vuelve a calcular la huella del ejecutable instalado y comprueba las fuentes de nuevo. El recibo instalado queda en `/usr/share/doc/tanatl/provenance.json`. La receta Arch desactiva un segundo strip que cambiaría el hash.
5. `packaging/arch/prepare.sh` incorpora el commit, la huella del árbol y la suma del archivo generado por `git archive` a la receta. `makepkg --verifysource` valida la descarga local. En Arch se prepara la caché en `prepare()`. Usar `makepkg -s` en una instalación desechable con las dependencias disponibles.

```sh
sha256sum -c SHA256SUMS
./tanatl --version
sha256sum tanatl
dpkg-deb -f ./*.deb Version Architecture Depends
tmp=$(mktemp -d)
dpkg-deb -x ./*.deb "$tmp"
cmp tanatl "$tmp/usr/bin/tanatl"
cmp provenance.json "$tmp/usr/share/doc/tanatl/provenance.json"
```

La entrega contiene un `git bundle` de la rama con historia completa. `git clone -b astra/hardening-rc2 tanatl.bundle recuperado` reconstruye el árbol. `git -C recuperado diff --stat 8263a3b HEAD` permite identificar cambios en informes, pruebas y CI después de la compilación. El archivo de fuentes de Arch corresponde al commit de producción. Para repetir las pruebas actualizadas se debe usar la punta del historial recuperado.

## Reconstrucción desde la entrega

Se restauró la rama con Git, se verificó la historia con `git fsck --full` y se seleccionó `8263a3b` en la copia. La huella de fuentes fue `2b406d70dadf94273dc2098fdde44149dde5f2ab9a8543d86f388a85ec481816`. La receta y el archivo de fuentes regenerados para Arch coincidieron byte por byte. Se limpió el paquete Tanatl en modo release, conservando la caché de dependencias, y se volvió a compilar y empaquetar para Debian. Pasaron los siete casos de `packaging/test-production.py`, incluida la sustitución por RC1 con suma recalculada.

La nueva compilación dio `6faf27fc0769defbacb34dfad42f67bdb7f4688ccd1244e36a779fc00b20accf`. El único campo diferente en el manifiesto fue el SHA-256 del ELF. Se observaron rutas absolutas distintas de `crates/explorer-core/src` en las cadenas de ambos binarios y distintos identificadores de enlace. No se atribuyen todas las diferencias a una causa única. La entrega conserva el ELF original `5161ba8b…` y su DEB. El recibo de la recompilación queda en `mediciones/revalidacion/recompilacion.json` para comparación.

## Límites

Esto da trazabilidad local ante mezclas accidentales de artefactos. Las sumas no autentican al productor frente a un atacante capaz de sustituir código, manifiesto y recibos. No se ha firmado la entrega ni se garantiza igualdad bit a bit. El compilador, el enlazador, los paquetes del sistema y el entorno de construcción siguen influyendo. Las comprobaciones de cadenas QA complementan la exclusión en compilación y no prueban propiedades generales del programa. Los módulos cargados en tiempo de ejecución y los programas externos no aparecen necesariamente en `DT_NEEDED`.

Para probar el aislamiento se necesitan las opciones de bubblewrap a partir de 0.10. La lista inicial de paquetes de Ubuntu 24.04 contiene 0.9.0 y carece de `--bind-fd` y `--ro-bind-fd`. Se verificó la incorporación de ambas opciones en la fuente upstream 0.10.0. El índice de Ubuntu 26.04 proporciona 0.11.1 y las bibliotecas de desarrollo de GTK3, WebKitGTK 4.1 y VTE. Los trabajos de núcleo y aplicación utilizan esa imagen y el de núcleo comprueba explícitamente la opción antes de ejecutar la prueba del sistema. En Debian 13 se probó 0.12.0. El DEB se dirige a Debian 13 amd64. No se ha probado su compatibilidad con otras distribuciones.
