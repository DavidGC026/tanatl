# Plan de estabilización

Base local 269df5639dfe4c90c6da6f9f7c2f8efa18811533. Antes de los cambios pasaron 230 pruebas del núcleo (9 omitidas), 8 del shell, el verificador web y la compilación de depuración. Se midió la ventana con 1.000 entradas en Xvfb.

1. P0. Reproducir el guardado involuntario de montajes. Separar perfiles, accesos heredados, llavero y actividad. Probar cancelación, conflictos, persistencia y actualización entre vistas.
2. P0. Revisar publicación, retiro del origen, restauración y diario. Ejecutar las pruebas con temporales locales y volúmenes distintos.
3. P1. Aislar carreras de notify y del planificador. Verificar repeticiones. Limitar el extractor y comprobar que no publica resultados parciales.
4. P1. Reducir trabajo innecesario, repetir mediciones en el mismo invitado y declarar límites.
5. P2 y P3. Revisar permisos, separación de módulos, interfaz, automatización de pruebas y empaquetado. Mantener la versión actual hasta validar la candidata.

Solo commits locales. No usar cuentas, carpetas o servidores personales. Cada fase conserva los fallos observados en el informe correspondiente.

## Segunda fase desde e713ce1

1. Repetir la referencia y abrir una sesión de navegación larga. Revisar las 18 modificaciones anteriores.
2. Proteger las bajas frente a fallos y respuestas tardías. Inyectar fallos, reiniciar procesos y probar servicios de bucle local.
3. Reproducir el fallo de vídeo con un primer sondeo bloqueado. Comprobar procesos, automatizaciones con presión y extracción por flujo.
4. Comparar la misma carga antes y después de reciclar filas. Separar el tiempo de ventana, el de listado y el de desplazamiento.
5. Repetir controles de dependencias, empaquetado y ciclo de instalación. Mantener locales todos los artefactos. Evaluar la candidata en [RC1_VALIDATION.md](RC1_VALIDATION.md).
