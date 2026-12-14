# Pruebas de campo pendientes

Estas comprobaciones están pendientes. Las pruebas de procesos, VMs y servicios locales se registran en [la matriz](REGRESSION_TESTS.md). Usar cuentas, equipos, volúmenes y archivos desechables. Guardar las huellas de los originales y del resto de perfiles fuera del sistema bajo prueba. Anotar commit, distribución, kernel, sistema de archivos, firmware, memoria, compositor y versión de los auxiliares.

## Persistencia y red

- [ ] En un equipo de laboratorio con SSD y otro con HDD, registrar los puntos de [recuperación](NETWORK_CRASH_RECOVERY.md). Interrumpir físicamente la alimentación en distintas fronteras de sincronización. Tras cada ciclo abrir Red dos veces, cotejar las cuentas ajenas y los favoritos, comprobar el diario y ejecutar el autoinicio. Una intención confirmada obliga a terminar la baja. Antes de la confirmación solo se admite un estado coherente.
- [ ] Hacer la misma comprobación con un volumen lleno, solo lectura o con errores de E/S. Recuperar la capacidad de escritura y verificar la operación pendiente. No editar ni eliminar el diario.
- [ ] Iniciar sesiones reales en Hyprland, Plasma y XFCE con Secret Service bloqueado y desbloqueado. Eliminar una de dos cuentas SSHFS, mantener un montaje abierto y comprobar la lista, el administrador, dos ventanas y las nuevas sesiones. Verificar con el gestor de contraseñas los avisos de credencial residual. Confirmar que las llaves compartidas siguen intactas.
- [ ] En una subred de laboratorio, probar descubrimiento SMB y montar SMB, SSHFS, SFTP, NFS y WebDAV TLS con identidades diferentes. Incluir certificado rechazado, huella sustituida, pérdida de red durante reconexión, acceso por mDNS y servidor apagado. Repetir NFS desde sesión ordinaria con una política de exportación compatible. No cambiar la seguridad del servidor para conseguir un resultado positivo.
- [ ] Con un fichero de prueba grande y la cola activa, eliminar el perfil, solicitar desconexión segura y cortar el enlace. Verificar por hash origen, temporal y destino tras recuperar la red. Un archivo incierto debe quedar en revisión. No forzar desmontajes ni volver a enviar una copia publicada.

## Interfaz, rendimiento y paquetes

- [ ] Repetir el [smoke](NATIVE_SMOKE_REPORT.md) y un trabajo cancelado con GPU Intel, AMD y NVIDIA disponibles. Comprobar reproducción tras búsqueda, dispositivos denegados y retorno a CPU. Registrar proveedor, controlador y salida de FFmpeg sin datos privados.
- [ ] Repetir la [serie de rendimiento](PERFORMANCE_REPORT.md) en 2 núcleos y 4 GiB, 4 núcleos y 8 GiB, y una estación de trabajo. Medir arranque con cachés frías y calientes, reposo, miniaturas y 60 minutos de trabajo local y remoto por versión. Incluir un trabajo largo de transferencia con reglas activas. Comparar siempre el mismo escritorio, resolución, perfil y hardware.
- [ ] Comprobar foco de teclado, lector de pantalla, arrastre entre aplicaciones, ventanas pequeñas, dos paneles, temas y escalado fraccional. Verificar la presentación de avisos de recursos y de error de red.
- [ ] Construir e instalar en Arch y DVG OS sin simular dependencias. Repetir instalación y actualización en Ubuntu compatible, revisar permisos y verificar que desinstalar conserva datos personales. Revisar los avisos del sistema y de RustSec y, separadamente, los dos casos OAuth en cuentas desechables si se habilita ese proveedor.

## Requisitos adicionales de RC2

- [ ] Confirmar en Debian 13 el montaje restringido con 3.7.3. Repetir en Arch y DVG OS con 3.7.7 o posterior, servidor SFTP de laboratorio y colisión concurrente. Comparar los hashes de origen y destino. Verificar que las carpetas en conflicto y ambos orígenes quedan intactos. Usar sólo recursos desechables del mismo tipo que el NAS objetivo.
- [ ] Probar ZIP/TAR con ACL, máscara 077, NAS SMB y SSHFS, suspensión y desconexión durante la extracción. Bloquear los espacios de nombres y verificar el aviso, ausencia de publicación y conservación de los datos.
- [ ] Eliminar durante la autenticación desde dos sesiones. Repetir con un lector externo, una transferencia y un montaje de otro usuario. Comprobar el llavero antes y después de la recuperación sin copiar secretos al informe.
- [ ] Probar la receta completa en Arch y DVG OS limpios, incluyendo preparación de dependencias, compilación y actualización. Verificar el manifiesto instalado y el lanzador en Hyprland, Plasma y XFCE.
- [ ] Repetir el recorrido de ventana secundaria bajo carga y la medición de arranque en hardware comparable. Registrar fallos, versiones de WebKitGTK y tiempos de respuesta sin cambiar los límites de las pruebas.
- [ ] Verificar el aviso de imposibilidad de decodificar vídeo sin decodificador H.264 y luego la reproducción con libav. Comprobar mensajes distintos para bubblewrap ausente, capacidades incompletas y espacios de nombres bloqueados sin rebajar la política del equipo.
