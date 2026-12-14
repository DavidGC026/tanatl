# Preparación para distribución

## Cierre de RC2

- [ ] Verificar que la rama y el recibo pertenecen a la revisión elegida. Mantener `0.12.0-rc.2` mientras se revisa el diferencial.
- [ ] Exigir **cinco trabajos verdes en GitHub Actions** para el commit que se integrará. Comprobar Frontend, Núcleo, App y los dos trabajos RustSec. En App revisar el decodificador, ambos smokes, producción, los controles de procedencia, el DEB y las fuentes de Arch. Un resultado local o de otro SHA no cierra este punto.
- [ ] Revisar los avisos de GLib y bibliotecas sin mantenimiento según [seguridad](SECURITY_REVIEW.md). Mantener el veto de Clippy a `array_iter_str`.
- [ ] Completar las [comprobaciones físicas](PHYSICAL_TEST_CHECKLIST.md) y confirmar el contrato del servidor SFTP y su sistema de archivos.
- [ ] Antes de distribuir a terceros, firmar las sumas de los artefactos finales y comprobar la firma independientemente.

## Actualización y vuelta atrás

Antes de actualizar desde 0.11 o RC1, termina las transferencias, desactiva el montaje automático, desmonta normalmente los recursos libres y cierra todas las instancias. Haz el [respaldo privado](NETWORK_CRASH_RECOVERY.md#diario-ilegible) y conserva el paquete anterior. Comprueba el recibo y `tanatl --version` tras instalar. Verifica en dos aperturas los perfiles conservados, las bajas, los marcadores y las políticas de inicio antes de reactivar el autoinicio.

Para volver atrás, conserva por separado el estado de RC2 y usa sólo una copia compatible y coherente con las bajas confirmadas. RC1 ignora la generación de la credencial y puede dejar una clave huérfana. Vuelve a introducir la contraseña en la versión elegida con el llavero desbloqueado y confirma la cuenta y el servidor. No limpies claves por host ni retires una credencial sin confirmar que ninguna cuenta activa la referencia. Si faltan pruebas de las bajas, mantén la red desactivada y revisa el registro antes de restaurar.

## Firma previa a la distribución

En un directorio que contenga únicamente los artefactos revisados y el manifiesto, genera las sumas y firma con una clave de publicación ya autorizada. Define `HUELLA` con su huella completa. Mantén la clave privada fuera del repositorio, de los paquetes y de CI.

```sh
find . -type f ! -name SHA256SUMS ! -name SHA256SUMS.asc -print0 | LC_ALL=C sort -z | xargs -0 sha256sum > SHA256SUMS
gpg --local-user "$HUELLA" --armor --detach-sign --output SHA256SUMS.asc SHA256SUMS
gpg --verify SHA256SUMS.asc SHA256SUMS
sha256sum -c SHA256SUMS
```

El destinatario debe cotejar la huella del firmante por un canal independiente, verificar la firma y después las sumas. La trazabilidad local por sí sola no autentica a quien compiló el paquete ni garantiza igualdad bit a bit.

## Requisitos

En RC2, [el proceso de producción](BUILD_PROVENANCE.md) requiere un árbol limpio, Python 3.11+, binutils y las dependencias del README. El DEB requiere bubblewrap para el extractor integrado. Antes de instalar verificar `sha256sum -c SHA256SUMS` y contrastar el commit con el manifiesto. Conservar una copia de las configuraciones de red antes de probar una versión anterior. RC1 desconoce los identificadores de contraseña por generación.

## Reproducir localmente

Usar una sesión Linux con Rust y Cargo, pkg-config, Node 22 o superior, npm y las dependencias de desarrollo de [README.md](../../README.md). El ejecutable usa GTK 3, WebKitGTK 4.1 y JavaScriptCore, VTE 2.91, GLib, libsoup 3, Cairo, GdkPixbuf, D-Bus, SQLite 3 y **libarchive**, incluso si se instala Ark.

```sh
npm ci
npm test
cargo test --locked --manifest-path src-tauri/Cargo.toml
npm run build:debug
gst-inspect-1.0 avdec_h264
python3 -B scripts/smoke-network.py
npm run test:smoke
cargo fetch --locked --manifest-path src-tauri/Cargo.toml
python3 -B packaging/production.py build
python3 -B packaging/test-production.py
ldd src-tauri/target/release/tanatl
./src-tauri/target/release/tanatl
```

Para instalar por usuario tras la compilación, `python3 scripts/install-local.py` sustituye el binario local y crea el lanzador. Para usar autoinicio, el comando `tanatl` debe estar en el PATH de la sesión. Evitar mezclar instalaciones del usuario y del sistema.

Se mantienen opcionales GVfs y sus módulos SMB, NFS, SFTP y WebDAV, smbclient, Avahi, SSHFS con OpenSSH y FUSE3, secret-tool y Secret Service, rclone, wl-clipboard, FFmpeg, ImageMagick, Poppler, LibreOffice, Git y Ark. Para publicar sin reemplazo en SSHFS, consultar la [compatibilidad](NETWORK_CONNECTIONS_FIX.md). La creación de comprimidos usa Ark.

## Recetas locales

```sh
out=$(mktemp -d)
bash packaging/deb.sh "$out" 1
dpkg-deb --info "$out"/*.deb
mkdir "$out/arch"
bash packaging/arch/prepare.sh "$out/arch"
(cd "$out/arch" && makepkg --verifysource)
```

En Debian 13 amd64 se puede instalar la compilación local con `sudo apt install "$out"/*.deb`. Para retirarla usar `sudo apt remove tanatl`. El PKGBUILD se genera con los archivos del commit local y su SHA-256. Para compilarlo desde Arch o DVG OS ejecutar `makepkg -s` en el directorio preparado. Verificar las dependencias contra la distribución elegida. AppImage queda aplazado hasta confirmar ABI de WebKitGTK, proceso auxiliar, sandbox, GStreamer y portales. No se publicó ningún paquete.

## Ensayos de ciclo de vida

- El binario de fase 2 con los manifiestos originales 0.11.0 ocupa 19.301.184 bytes y tiene SHA-256 `84717e288226ea8529107da5eff28aab21483c08cc538c5270a1c98f94fd6ea6`. La revisión de dependencias y marcas exclusivas del smoke no encontró Electron ni el arnés QA. Es una huella de esta compilación. La reproducción bit a bit del compilador queda fuera de lo medido.
- Se construyeron dos revisiones internas, una con el binario de e713ce1 y otra con el de fase 2. El DEB `0.11.0-0~qa2` produjo dos veces el mismo SHA-256 `ff5ebf3bd2cb0a8bf8ecd635cf0640d6b4a3133e3fcafc20a7abe5b6330b6f6c` con el mismo binario y SOURCE_DATE_EPOCH. Los primeros entornos mínimos carecían de lsb-base y de proveedor de bus de sesión. Con el espejo de Debian firmado, debootstrap, dbus-x11 y las bibliotecas del sistema en un chroot efímero se instalaron qa1 y qa2 por orden, se revisaron ldd y la ejecución sin perfiles de `--mount-network-at-login`. dpkg retiró el binario y el lanzador. La purga posterior indicó que ya no estaba instalado. Se comprobaron un archivo personal y un ajuste del usuario al finalizar.
- Se validaron el checksum del código de 62ef451 con makepkg y dos revisiones de paquete con los mismos ELF. La instalación, actualización y retirada con pacman en una raíz temporal preservaron ambos testigos. El entorno era Debian con herramientas de Arch, `makepkg --repackage --nodeps` y dependencias asumidas en pacman. El bootstrap oficial de Arch devolvió HTTP 403. No acredita compilación ni resolución de dependencias sobre Arch, DVG OS o Ubuntu.
- Se verificó con dpkg y vercmp que `0.12.0~rc.1` y `0.12.0rc.1` respectivamente ordenan antes de 0.12.0. Los manifiestos usan la notación semántica de Tauri y npm.

## Revisión candidata local

Se sincronizaron los manifiestos en a66260d. `npm run build` terminó en 3 min 17 s. El binario Linux x86-64 ocupa 19.301.184 bytes y se inspeccionaron sus dependencias y las marcas de QA. Se probó `scripts/install-local.py` en directorios XDG temporales con los binarios de e713ce1 y RC1 en orden. El ejecutable instalado coincide byte a byte con la candidata y se conservó el tema guardado. Se repitió el empaquetado con `SOURCE_DATE_EPOCH=$(git show -s --format=%ct 88d6cc2)` exportado y el mismo ELF. La comparación de ambos DEB fue idéntica.

| Archivo | SHA-256 |
| --- | --- |
| tanatl | `3348e9da5bb2f7e42b95e4f3b39dbe6531e649ac1ff291ad13ea36693f5e1c47` |
| tanatl_0.12.0~rc.1-0~qa1_amd64.deb | `8616b4d12158135de2df6fd9e78400861e749516be5f810d23901ea12dcefd98` |

La segunda instalación desechable de Debian 13 recorrió las tres revisiones desde cero en orden, qa1, qa2 y `0.12.0~rc.1-0~qa1`. Se verificaron las dependencias dinámicas y el comando de inicio de sesión en las tres. Tras retirar RC1 se comprobaron la ausencia del ejecutable y el lanzador y la conservación de la configuración y el archivo personal sintéticos. No se ejecutó el escritorio completo dentro de ese chroot.

En la receta fijada a a66260d se comprobó el SHA-256 de los fuentes, se reempaquetó la candidata como `0.12.0rc.1-0.1` y se verificaron instalación y retirada con los mismos testigos bajo pacman. La primera generación de BUILDINFO avisó de que no podía crear la base de ALPM. Se repitió con un directorio de metadatos escribible por el usuario de compilación en el invitado y desapareció el error. Se mantuvo la limitación de usar dependencias asumidas. Se entregan la receta y los fuentes, sin presentar el paquete de ensayo como una compilación nativa de Arch.
