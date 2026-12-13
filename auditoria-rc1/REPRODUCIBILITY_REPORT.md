# Reproducibilidad de RC1

## Referencias

| Referencia | Commit | Comprobación |
| --- | --- | --- |
| Base | `269df5639dfe4c90c6da6f9f7c2f8efa18811533` | Existe en `main` |
| Build RC1 | `a66260d6b1dc6ce3e4c9bd5708699fcee5051a42` | Existe; es ancestro de `079fd07` |
| Final | `079fd071b69b20801255041473d8cc36ac333d5c` | Es `origin/main` hoy |
| Rama `astra/stabilization-v0.12` | — | **No existe en el remoto** (AUD-13) |

## Diferencias entre commits

### `752608f` → `a66260d`

Astra afirma que el código del build es el de `752608f` salvo la versión, y la afirmación queda **confirmada**. `git diff --stat` muestra 6 archivos y 7 líneas, todas de versión:

- `package.json`
- `package-lock.json`
- `src-tauri/Cargo.toml`
- `src-tauri/Cargo.lock` (sólo el paquete `tanatl`)
- `src-tauri/tauri.conf.json`
- `packaging/arch/PKGBUILD` (`pkgver`)

### `a66260d` → `079fd07`

**Confirmado:** sólo cambia documentación en `docs/stabilization-v0.12/`.
- CHANGELOG
- FINAL_REPORT
- NATIVE_SMOKE_REPORT
- NETWORK_CONNECTIONS_FIX
- PERFORMANCE_REPORT
- RC1_VALIDATION
- REGRESSION_TESTS
- RELEASE_CHECKLIST

El binario de RC1 representa, por lo tanto, todo el código final.

## Versiones

| Manifiesto | Valor |
| --- | --- |
| `package.json` / `package-lock.json` | `0.12.0-rc.1` |
| `src-tauri/tauri.conf.json` | `0.12.0-rc.1` |
| `src-tauri/Cargo.toml` / `Cargo.lock` | `0.12.0-rc.1` |
| `crates/explorer-core/Cargo.toml` | `0.6.1` (crate interno, versión propia; correcto) |
| PKGBUILD | `pkgver=0.12.0rc.1`, `pkgrel=0.1`. `prepare.sh` exige que coincida con `package.json` |
| DEB (`deb.sh`) | `0.12.0~rc.1-0~qa<N>`. Se ordena antes de `0.12.0` (verificado por Astra con dpkg/vercmp; no lo repetí) |

## Compilación independiente de `a66260d`

- **Entorno:** worktree desechable, Ubuntu 24.04, rustc 1.97.0, Node 22.23.5 y WebKitGTK 2.52.6 de los repositorios de Ubuntu.
- **Comandos:** `npm ci --ignore-scripts` y luego `npm run build`.

| Dato | Resultado |
| --- | --- |
| Duración | 5 min 12 s |
| Tamaño | 19.226.440 bytes (Astra: 19.301.184 en Debian 13) |
| SHA-256 | `d6e6927e3ea19472f70898557e2232c0586415a86580e0edcdc5ebe10bbfc8d0` (Astra: `3348e9da…5e1c47`) |
| Lockfiles tras compilar | Sin cambios (`git status` limpio) |
| Marcas del arnés QA (`FLUENT_SMOKE_ROOT`, `smoke_report`, `qa-duration`, texto del smoke de CI) | **0 coincidencias** |
| Símbolo glibc máximo | `GLIBC_2.39` |
| Cadena de versión en el ELF | No aparece (AUD-05/AUD-14) |

**Conclusión:** el código compila desde las fuentes fijadas y no lleva el arnés QA. La compilación **no es reproducible bit a bit** entre distribuciones o toolchains (cambian el tamaño y el hash). Astra lo reconoce en `RELEASE_CHECKLIST.md:38`. Con un toolchain y unas bibliotecas distintas no puedo verificar ni refutar sus SHA-256 de binario y DEB: sólo valen como huella de *su* build.

## Dependencias dinámicas frente a los `Depends` del DEB

`readelf -d` sobre mi binario:

| NEEDED | Paquete Debian 13 en `Depends` |
| --- | --- |
| libvte-2.91.so.0 | libvte-2.91-0 ✔ |
| libgtk-3.so.0, libgdk-3.so.0 | libgtk-3-0t64 ✔ |
| libgdk_pixbuf-2.0.so.0 | libgdk-pixbuf-2.0-0 ✔ |
| libcairo.so.2 | libcairo2 ✔ |
| libglib/gobject/gio-2.0.so.0 | libglib2.0-0t64 ✔ |
| libdbus-1.so.3 | libdbus-1-3 ✔ |
| libwebkit2gtk-4.1.so.0 | libwebkit2gtk-4.1-0 ✔ |
| libjavascriptcoregtk-4.1.so.0 | libjavascriptcoregtk-4.1-0 ✔ |
| libsoup-3.0.so.0 | libsoup-3.0-0 ✔ |
| libarchive.so.13 | libarchive13t64 ✔ |
| libsqlite3.so.0 | libsqlite3-0 ✔ |
| libgcc_s.so.1 | libgcc-s1 ✔ |
| libc/libm/ld-linux | libc6 (>= 2.39) ✔ para mi build |

Todas las bibliotecas tienen su paquete.

**Riesgo (hipótesis):** `libc6 (>= 2.39)` está escrito a mano. Un build en Debian 13 (glibc 2.41) podría requerir símbolos más nuevos. Conviene generar `Depends` con `dpkg-shlibdeps` en vez de mantenerlo a mano.

`Suggests: sshfs` no indica versión, pero la escritura necesita ≥ 3.7.7 (AUD-01).

## Recetas de paquete

| Receta | Observación | Hallazgo |
| --- | --- | --- |
| `packaging/stage.sh` | Rechaza `/`, un `usr` existente o un symlink. Busca marcas QA. **No verifica que el binario corresponda al commit ni a la versión** | AUD-05 |
| `packaging/deb.sh` | No compila. Versión desde el `package.json` del árbol. `umask`/permisos corregidos en `c910c09`. Usa `--root-owner-group` | AUD-05 |
| `packaging/arch/prepare.sh` | `git archive` del HEAD y sustitución del SHA-256 de fuentes. Exige un directorio de salida vacío. Bien planteado | — |
| `packaging/arch/PKGBUILD` | Red en `build()`, sin `prepare()` ni `--frozen`. `check()` con pruebas de `src-tauri`. Sin validación en Arch real (lo admite Astra) | AUD-06 |
| Arnés QA | Excluido por `#[cfg(not(any(debug_assertions, feature = "qa")))]` (`src-tauri/src/main.rs:627-638`) y verificado por grep en `stage.sh` y en CI. **Confirmado en mi build** | — |
| `.desktop` | `Exec=tanatl %U`, `StartupWMClass` coherente con `set_prgname` | — |

## Pruebas que repetí

| Prueba | Resultado |
| --- | --- |
| `cargo test` en `crates/explorer-core` (`079fd07`) | **247 bien, 0 fallos, 12 ignoradas** |
| `cargo test --locked` en `src-tauri` (`079fd07`) | **11 bien, 0 fallos, 1 ignorada** |
| `automation_watch` ×5, incluida `native_change_open_and_schedule_copy_once_and_stop_on_disable`, que antes era inestable | 5/5 bien. `791a1b9` sustituye la medición del anfitrión por `fixture_memory` |
| `cargo fmt --check` en los dos crates | Bien |
| `cargo clippy --locked --all-targets -- -D warnings` en los dos crates | Bien |
| `scripts/check-{frontend,assets,network-management,quick-preview,transfers-ui}.mjs` | Las 5 bien |
| `cargo audit` en los dos lockfiles | 0 vulnerabilidades; 5/8 advertencias (ver SECURITY_ADVISORIES.md) |
| Smoke nativo (`npm run test:smoke`, `scripts/smoke-network.py`) | **No ejecutado** (sin Xvfb, Samba, SSHFS ni llavero desechables en este entorno). Los conteos de 212/268/277 comprobaciones de Astra no se verificaron |
| Pruebas `#[ignore]` (tmpfs de 256 KiB, Secret Service, SSHFS/SMB de loopback, presión real de VM) | **No ejecutadas.** Dependen de una VM desechable |

## Metodología de rendimiento (revisión crítica)

La metodología de `PERFORMANCE_REPORT.md` es **honesta en sus límites**, y no encontré cifras que contradigan el código. Lo que sí impide sacar conclusiones fuertes:

1. **IPC simulado frente a real.**
   - El banco Chromium excluye el disco, la serialización de Rust y el transporte de Tauri. Sus 51 lecturas sólo prueban el número de peticiones.
   - En WebKitGTK nativo, el listado de 100.000 entradas tarda **22–28 s** en el perfil ligero de la VM. Es lo más relevante para el usuario y no mejora de forma demostrable.
2. **Chromium frente a WebKitGTK.**
   - Los tiempos no se pueden comparar entre motores.
   - La «mejora del desplazamiento» nativa (36→5 y 14→5 ms) se basa en **dos parejas**. La primera carga empeoró en una pareja (566→1.212 ms) y mejoró en la otra.
3. **Equipo físico frente a virtual.**
   - Todo corrió en UML/Xvfb con renderizado por software, en un anfitrión compartido.
   - No hay ninguna medición en hardware físico ni con GPU.
4. **RSS frente a PSS.**
   - Se reportan RSS, PSS y memoria privada del árbol completo (`process_memory.py` suma `smaps_rollup` por PID, incluidos los procesos WebKit), y es correcto.
   - **El objetivo de 250 MiB de RSS no se cumple:** ~410–500 MiB. Astra no lo oculta.
5. **Sesiones de 30 y 60 minutos.**
   - La base se midió 60 min, con una segunda ventana desde el minuto 30. La fase 2 sólo 30 min con una ventana.
   - No se puede afirmar ausencia de fugas en una hora. Sí hay una serie de 30 min sin crecimiento monótono.

**Requisito antes de la versión estable:** repetir en equipo físico, con al menos 5 repeticiones por celda, alternando el orden y con 60 min en ambas revisiones y la misma configuración de ventanas.
