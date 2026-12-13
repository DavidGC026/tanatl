# Preparación para distribución

Estado de trabajo, **sin candidata validada**. Los manifiestos de la aplicación continúan en 0.11.0. El núcleo sigue su versión propia 0.6.1. No se creó una etiqueta, paquete publicado ni despliegue.

## Reproducir localmente

Instalar las dependencias de [README.md](../../README.md), incluidas las de compilación de GTK 3, WebKitGTK 4.1, VTE 2.91, SQLite 3, libarchive, Rust/Cargo, pkg-config y Node 22 o superior. Comprobar las bibliotecas vinculadas en el sistema de destino.

```sh
npm ci
npm test
cargo test --locked --manifest-path src-tauri/Cargo.toml
npm run build:debug
python3 -B scripts/smoke-network.py
npm run test:smoke
npm run build
ldd src-tauri/target/release/tanatl
```

Para probar directamente, ejecutar `./src-tauri/target/release/tanatl`. La instalación opcional con `python3 scripts/install-local.py` sustituye el ejecutable del usuario y crea el lanzador. No se ejecutó como parte de la auditoría. Para autoinicio se necesita que la sesión pueda localizar `tanatl` en PATH.

En este entorno el ELF x86-64 optimizado ocupa 19.259.224 bytes. SHA-256 observado en la compilación de esta rama:

```
17a7bbc0404598497e0bf12777105547bb360c0a1b7aa217a92f40ec2c5fbe1d
```

Se inspeccionaron `file`, `ldd`, los guardas de compilación en `src-tauri/src/main.rs` y cadenas exclusivas del smoke. No se encontraron dependencias de Electron ni las marcas del arnés en producción. El hash identifica esa compilación, no garantiza reproducción bit a bit.

## Viabilidad por formato

| Destino | Preparación necesaria |
| --- | --- |
| PKGBUILD para Arch y DVG OS | Viable con bibliotecas del sistema, Rust, Node y bloqueo de dependencias. Añadir libarchive, webkit2gtk-4.1, vte3, gtk3 y sqlite. Instalar binario, iconos, lanzador, servicio D-Bus y licencia MIT. Falta construcción limpia con makepkg. |
| DEB | Viable con receta Debian y dependencias detectadas con dpkg-shlibdeps. Verificar libarchive13 o libarchive13t64 según distribución, VTE y WebKitGTK. Falta prueba de instalación y desinstalación en Debian y Ubuntu. |
| AppImage | Posponer hasta verificar ABI de WebKitGTK, proceso auxiliar, sandbox, GStreamer y portales. No se garantiza compatibilidad. |

`src-tauri/tauri.conf.json` mantiene bundle desactivado y npm usa --no-bundle. No hay paquete generado. Dependencias de funciones opcionales incluyen GVfs y smbclient, Avahi, sshfs, OpenSSH, FUSE3, secret-tool con Secret Service, rclone, wl-clipboard, FFmpeg, ImageMagick, Poppler, bubblewrap, LibreOffice, Git y Ark. Ningún proveedor de nube es necesario para explorar archivos locales.

## Puertas de salida

- [x] Verificación de activos, núcleo, frontend, Tauri, formato, Clippy, compilación optimizada y prueba nativa de perfiles.
- [x] Auditar los dos Cargo.lock y npm, registrar advertencias.
- [ ] Completar smoke general en un escritorio compatible y resolver o delimitar el fallo del sondeo de vídeo.
- [ ] Verificar transferencias con desconexión real y las cinco integraciones especiales restantes. Incluir llavero, montaje ocupado e inicio de sesión.
- [ ] Validar compositor, escalado, teclado, tareas, memoria prolongada y rendimiento en equipos objetivo.
- [ ] Repetir CI con los cambios, validar empaquetado e instalación limpia, decidir sobre avisos de bibliotecas.
- [ ] Una vez aceptados los resultados, sincronizar package.json, package-lock.json, src-tauri/Cargo.toml, src-tauri/Cargo.lock y tauri.conf.json. Reconstruir y revisar el binario. Publicar únicamente con autorización.
