# Procedencia de compilación de Tanatl

La revisión de compilación de RC2 es `bd05afb6f09f635107b5e3c81b8b00fa0aaab5d1`. Los informes posteriores se pueden consultar en la punta de `astra/hardening-rc2`. Para rehacer el artefacto de referencia, usar un árbol separado en esa revisión. Para compilar cualquier otra revisión, generar un manifiesto nuevo desde esa revisión.

```sh
git worktree add --detach ../tanatl-build bd05afb6f09f635107b5e3c81b8b00fa0aaab5d1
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

La entrega contiene un `git bundle` de la rama con historia completa. `git clone -b astra/hardening-rc2 tanatl.bundle recuperado` reconstruye el árbol. `git -C recuperado diff --stat bd05afb HEAD` permite identificar cambios de documentación después de la compilación.

## Límites

Esto da trazabilidad local ante mezclas accidentales de artefactos. Las sumas no autentican al productor frente a un atacante capaz de sustituir código, manifiesto y recibos. No se ha firmado la entrega ni se garantiza igualdad bit a bit. El compilador, el enlazador, los paquetes del sistema y el entorno de construcción siguen influyendo. Las comprobaciones de cadenas QA complementan la exclusión en compilación y no prueban propiedades generales del programa. Los módulos cargados en tiempo de ejecución y los programas externos no aparecen necesariamente en `DT_NEEDED`.
