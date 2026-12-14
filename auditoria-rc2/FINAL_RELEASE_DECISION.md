# Decisión final de RC2: Tanatl 0.12.0-rc.2

Revisión auditada: `d418228` (compilación de producción `8263a3b8356f20dd19bdf425e9a2f39b77dd14e6`). Fecha: 14 de diciembre de 2026.

## Dictamen 1: validación física controlada

**APTA.**

Motivos:
- RC2 corrige o mitiga los 14 hallazgos de RC1. Diez se comprobaron dinámicamente o con pruebas aprobadas, tres están resueltos parcialmente con limitaciones documentadas y uno no es verificable en este entorno. Ninguno queda sin resolver.
- No se encontraron regresiones P0/P1 en el código de producción.
- El extractor falla cerrado en todos los casos probados: sin bwrap, sin espacios de nombres, cancelación, cuota y rutas, enlaces y objetos especiales.
- Con SSHFS 3.7.3 nunca se sobrescribe ni se pierde el origen.
- El binario se corresponde verificablemente con el commit y el empaquetador rechaza binarios sustituidos o alterados.

Condiciones para la validación física:

1. Instalar el DEB o la receta generados con `production.py`. Comprobar `sha256sum -c SHA256SUMS`, `tanatl --version` y `/usr/share/doc/tanatl/provenance.json`.
2. Usar bubblewrap con `--bind-fd`: 0.10 o posterior, o el retroporte de Ubuntu `0.9.0-1ubuntu0.3`. Confirmar que la extracción integrada funciona como usuario normal (no root).
3. Para escribir en SSHFS, usar un cliente ≥3.7.7. Con 3.7.3 (Debian 13), confirmar que el montaje es de sólo lectura y que el aviso es claro.
4. Instalar `gstreamer1.0-libav` (o el equivalente de la distribución) para probar el visor de vídeo. Probar también sin él y anotar qué ve el usuario.
5. Respaldar `~/.config/fluent-explorer-tauri/` antes de probar. No volver a RC1 sin ese respaldo (R-08).

## Dictamen 2: publicación estable

**NO APTA TODAVÍA. Se cierra sin otra ronda de desarrollo.**

### Bloqueante

| ID | Motivo | Cierre |
| --- | --- | --- |
| RC2-01 (P2) | El CI de la punta `d418228` está **rojo**: el smoke nativo se queda sin decodificador H.264 en ubuntu-26.04. Por eso nunca se ejecutaron en CI ≈160 comprobaciones del smoke ni `production.py build`, `test-production.py` y `prepare.sh`. El criterio de publicación de AUD-07 no se cumple. | Añadir `gstreamer1.0-libav` en `.github/workflows/ci.yml:99` (cambio de CI, no de producción) y obtener un run verde de los cinco jobs. El auditor ya verificó localmente que, con ese paquete, el smoke pasa (206/206 sin nube ni LibreOffice). |

### Validación física obligatoria antes de estable

Lista de `PHYSICAL_TEST_CHECKLIST.md`, con prioridad en:
- Escritura SSHFS 3.7.7 contra el NAS real, incluida una prueba de colisión de nombres en carpetas (R-06).
- Secret Service real: secreto presente, ausente y bloqueado; cambio de contraseña y borrado de perfil (AUD-08).
- GVfs/SMB con cancelación tardía (AUD-03).
- `makepkg -s` en Arch/DVG OS limpio (AUD-06), clonando con `git clone`, no con worktree (RC2-02).
- Extracción integrada como usuario sin privilegios en DVG OS.
- Smoke ampliado de 277 comprobaciones en el equipo de prueba.

### Correcciones menores recomendadas (no bloqueantes)

- **RC2-02:** excluir `.git` también cuando es un archivo, en `packaging/production.py:39-46`, o cambiar `BUILD_PROVENANCE.md:6` a `git clone`.
- **RC2-03:** documentar en `NETWORK_CRASH_RECOVERY.md` que Conexiones también queda bloqueado.
- **RC2-04:** precisar el mensaje cuando bwrap no admite `--bind-fd` y documentar el requisito.
- **RC2-05:** recorrido `O_NOFOLLOW` de la salida del trabajador antes de publicar.
- **RC2-06:** envolver con `publication_error` el resto de puntos de publicación.
- **R-13:** firmar `SHA256SUMS` si se distribuye a terceros.

## Respuesta a las preguntas de la fase 5

- **¿Hay respaldo inseguro del extractor?** No. En producción siempre se usa bwrap. Sin bwrap o sin espacios de nombres, la extracción falla cerrada sin publicar nada (verificado).
- **¿SSHFS antiguo permite leer y navegar, pero no publicar de forma insegura?** Sí. Verificado con 3.7.3 real: montaje `ro`, `moveTo` rechazado y origen intacto.
- **¿Puede una petición obsoleta recrear un perfil eliminado?** No. Lo impiden el cierre `valid()`, la época y la cancelación por actividad; verificado con eliminación durante el handshake.
- **¿Se pierden credenciales válidas?** No en la lógica (pruebas con fallos inyectados). Con un llavero real queda pendiente de validación física.
- **¿Coinciden código y binario?** Sí como trazabilidad: huella de fuentes, PKGBUILD y tarball idénticos byte a byte con la entrega de Astra. No es reproducible bit a bit.
- **¿El paquete rechaza un binario de RC1 o bytes alterados?** Sí (verificado).
- **¿RUSTSEC-2024-0429 bloquea?** No. Ninguna ruta llama al código afectado y Clippy lo impide en el código propio.
- **¿La carrera de vídeo se corrigió en producción o en el arnés?** Sólo en el arnés, y es lo correcto: el visor no depende de las dimensiones. La espera es condicional y acotada (150 × 50 ms), no artificial. No se reprodujo en 150 aperturas.
- **¿El CI lo confirma?** No: el CI de la punta está rojo por el entorno de codecs (RC2-01).

## Firma del auditor

Auditoría diferencial independiente: no se modificó código de producción, ni se hizo push, merge, despliegue o publicación. Los entregables están en `auditoria-rc2/`, sin confirmar en Git hasta que David lo autorice.
