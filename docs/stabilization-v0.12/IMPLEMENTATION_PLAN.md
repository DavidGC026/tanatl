# Plan de estabilización

Base local 269df5639dfe4c90c6da6f9f7c2f8efa18811533. Antes de los cambios pasaron 230 pruebas del núcleo (9 omitidas), 8 del shell, el verificador web y la compilación de depuración. Se midió la ventana con 1.000 entradas en Xvfb.

1. P0. Reproducir el guardado involuntario de montajes. Separar perfiles, accesos heredados, llavero y actividad. Probar cancelación, conflictos, persistencia y actualización entre vistas.
2. P0. Revisar publicación, retiro del origen, restauración y diario. Ejecutar las pruebas con temporales locales y volúmenes distintos.
3. P1. Aislar carreras de notify y del planificador. Verificar repeticiones. Limitar el extractor y comprobar que no publica resultados parciales.
4. P1. Reducir trabajo innecesario, repetir mediciones en el mismo invitado y declarar límites.
5. P2 y P3. Revisar permisos, separación de módulos, interfaz, automatización de pruebas y empaquetado. Mantener la versión actual hasta validar la candidata.

Solo commits locales. No usar cuentas, carpetas o servidores personales. Cada fase conserva los fallos observados en el informe correspondiente.
