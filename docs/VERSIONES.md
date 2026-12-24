# Política de versiones

Registro: 2026-12-07, rama `fix/auditoria-consolidacion` (base `976f3ea`).

## Aplicación

- La versión de Tanatl se declara en cuatro lugares que deben coincidir: `package.json`
  (y su `package-lock.json`), `src-tauri/Cargo.toml` (y la entrada `tanatl` de
  `src-tauri/Cargo.lock`) y `src-tauri/tauri.conf.json`.
- Una versión publicada identifica un único estado del código. Un cambio de código
  posterior a una etiqueta exige una versión nueva; no se reutiliza un número ya
  distribuido.
- Las candidatas usan SemVer con sufijo: `0.13.0-rc.1`, `0.13.0-rc.2`… La versión final
  elimina el sufijo cuando la candidata se acepta sin cambios de código.
- Pacman no admite `-` en `pkgver`: el PKGBUILD de DVG OS traduce `0.13.0-rc.1`
  como `pkgver=0.13.0rc.1`, como ya hizo con `0.12.0rc.3` (pacman ordena
  `0.13.0rc.1` antes de `0.13.0`).
- Las etiquetas existentes no se mueven ni se reescriben.

## Identificación del binario

- `src-tauri/build.rs` incrusta el commit (`git rev-parse --short=12 HEAD`) en
  `TANATL_COMMIT`. Si el árbol tenía cambios de archivos versionados al compilar, se
  añade `-modificado`. Fuera de Git, el empaquetador puede fijar `TANATL_COMMIT`; si
  no lo hace, el binario informa `desconocido`.
- `tanatl --version` imprime versión, commit, versión del núcleo y perfil. El diálogo
  Ajustes muestra la misma información. Inclúyela en cualquier informe de error.

## Núcleo `explorer-core`

- `crates/explorer-core` tiene versión propia (`0.9.0` en desarrollo: añade `phone_link`, `desktop_link` y
  `tmux`, y las terminales SSH entran a `tmux` cuando el servidor lo tiene; `0.8.0` añadió estado, registros,
  reinicios y terminal de servidores SSH, `netSpace` y `cloudUsage`; `0.7.0` añadió
  `ExplorerCore::for_network_login` y `explorer_core::VERSION`). Solo lo
  consume `src-tauri` mediante ruta local y no se publica en crates.io, así que su
  versión describe cambios de su API interna, no de la aplicación.
- Se incrementa el menor cuando cambia la API pública que usa `src-tauri` y el parche
  cuando cambia el comportamiento sin cambiar la API. Su valor aparece en los
  diagnósticos (`núcleo …`) para distinguir compilaciones.
