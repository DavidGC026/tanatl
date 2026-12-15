# Decisión de liberación · Tanatl 0.12.0-rc.1

## Dictamen

> ## **2. Aprobado con correcciones menores** para la validación física.
>
> **No apto para publicación estable** hasta cerrar las condiciones de la sección «Antes de distribuir».

## Por qué no es el dictamen 1 («Aprobado para validación física»)

Hay una regresión visible para el usuario que Astra no detectó:

- **AUD-02:** la extracción integrada deja todo en 0600/0700 y quita el bit de ejecución.

Los probadores la encontrarían de inmediato, y contaminaría los resultados de campo sobre extracción. La corrección es pequeña y local.

## Por qué no es el dictamen 3 («Requiere correcciones antes de continuar»)

- **No hay P0.** No encontré pérdida ni corrupción de datos, sobrescrituras ni fugas de credenciales.
- **El diseño crítico resiste el análisis y las pruebas:**
  - diario durable e idempotente;
  - publicación sin reemplazo;
  - identidad de papelera;
  - límites de extracción durante la escritura real.
- **El único P1 (AUD-01, SSHFS < 3.7.7):**
  - es preexistente (0.2.0);
  - falla en cerrado y conserva el original;
  - Astra ya lo documentó.
  - En la validación física se controla incluyéndolo en el plan de pruebas (probar con 3.7.7 y con 3.7.3). No debe frenar la validación de lo demás.
- **Los P2 restantes no ponen en riesgo los datos de los probadores:**
  - AUD-03: montaje residual en una carrera estrecha;
  - AUD-04: endurecimiento y cobertura;
  - AUD-05: proceso de empaquetado.

## Condiciones

### Antes de entregar RC1 a probadores (corrección menor)

1. **AUD-02:** aplicar los permisos del archivo comprimido, filtrados por la umask y sin setuid, setgid ni sticky, al terminar cada archivo y directorio. Añadir una prueba del núcleo con un ZIP 0755/0644.
2. **AUD-05:** el DEB de prueba debe salir de un build hecho en el mismo paso (o verificado contra un manifiesto de build con commit y SHA-256). No reutilizar un `target/release` arbitrario.
3. **Plan de validación física:** añadir explícitamente:
   - SSHFS 3.7.3 frente a 3.7.7 (AUD-01): escritura, renombrado, deshacer y extracción;
   - eliminación de un perfil durante una conexión lenta (AUD-03);
   - extracción con Ark ausente y presente;
   - medición en hardware físico con 5 o más repeticiones y 60 min en las dos revisiones.

### Antes de distribuir (estable)

1. **AUD-01:**
   - declarar SSHFS ≥ 3.7.7 para escritura, en el README y en la descripción del DEB y del PKGBUILD;
   - detectar la versión al montar;
   - mostrar un mensaje en español en lugar del errno;
   - **sin** ningún recurso que pueda sobrescribir.
2. **AUD-03:** compensar el montaje creado cuando la época cambió, o como mínimo avisar.
3. **AUD-04:**
   - documentar el trabajador como aislamiento de recursos;
   - añadir una prueba del trabajador real en el CI ordinario;
   - valorar Landlock y `no_new_privs`.
4. **AUD-06 / AUD-07:**
   - PKGBUILD hermético y validado en Arch real;
   - `cargo audit` en cada push;
   - smoke nativo periódico.
5. **Avisos de terceros:** mantener el seguimiento de RUSTSEC-2024-0429 y añadir `disallowed-methods` para `array_iter_str`.
6. **AUD-13:** actualizar `FINAL_REPORT.md` con el estado real de `main`.
7. Los P3 restantes (AUD-08 a AUD-12 y AUD-14) se pueden planificar para la versión siguiente.

## Sobre el trabajo de Astra

### Lo que hizo bien y verifiqué

- Separó con honestidad lo comprobado de lo no comprobado: energía, NAS físico, Arch real, objetivos de rendimiento sin alcanzar.
- Las pruebas de caída por etapa con SIGKILL y ENOSPC están bien diseñadas.
- El análisis de `sshfs_rename` en 3.7.3 era correcto.
- La cuenta de avisos (5/8) coincide con la mía.
- La afirmación «RC1 = 752608f + versión» es exacta.

### Lo que no detectó o dejó por cerrar

- **AUD-02:** regresión de permisos.
- **AUD-03:** su prueba de carrera sólo cubre un saludo que falla.
- **AUD-04:** el CI ordinario no prueba el trabajador real, y llamarlo «aislar» sobrestima la protección.
- **AUD-05:** el DEB no está ligado al binario.
- **AUD-13:** el informe final ya no refleja el estado de `main`.

## Trazabilidad

- **Hallazgos:** [CRITICAL_FINDINGS.md](CRITICAL_FINDINGS.md).
- **Avisos de dependencias:** [SECURITY_ADVISORIES.md](SECURITY_ADVISORIES.md).
- **Build y pruebas repetidas:** [REPRODUCIBILITY_REPORT.md](REPRODUCIBILITY_REPORT.md).
- **Informe completo:** [INDEPENDENT_AUDIT_REPORT.md](INDEPENDENT_AUDIT_REPORT.md).
- **Pruebas de confirmación:** las escribí en un worktree desechable (sin commit ni push). Su código está en [pruebas-confirmacion.patch](pruebas-confirmacion.patch) como referencia, no para integrarlo, y su salida está copiada en CRITICAL_FINDINGS.md.
