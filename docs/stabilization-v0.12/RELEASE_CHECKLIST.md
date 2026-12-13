# Preparación para distribución

## Reproducir localmente

Usar una sesión Linux con Rust y Cargo, pkg-config, Node 22 o superior, npm y las dependencias de desarrollo de [README.md](../../README.md). El ejecutable usa GTK 3, WebKitGTK 4.1 y JavaScriptCore, VTE 2.91, GLib, libsoup 3, Cairo, GdkPixbuf, D-Bus, SQLite 3 y **libarchive**, incluso si se instala Ark.

```sh
npm ci
npm test
cargo test --locked --manifest-path src-tauri/Cargo.toml
npm run build:debug
python3 -B scripts/smoke-network.py
npm run test:smoke
npm run build
ldd src-tauri/target/release/tanatl
./src-tauri/target/release/tanatl
```

Para instalar por usuario tras la compilación, `python3 scripts/install-local.py` sustituye el binario local y crea el lanzador. Para usar autoinicio, el comando `tanatl` debe estar en el PATH de la sesión. Evitar mezclar instalaciones del usuario y del sistema.

Se mantienen opcionales GVfs y sus módulos SMB, NFS, SFTP y WebDAV, smbclient, Avahi, SSHFS con OpenSSH y FUSE3, secret-tool y Secret Service, rclone, wl-clipboard, FFmpeg, ImageMagick, Poppler, bubblewrap, LibreOffice, Git y Ark. Para publicar sin reemplazo en SSHFS, consultar la [compatibilidad](NETWORK_CONNECTIONS_FIX.md). La creación de comprimidos usa Ark.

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
