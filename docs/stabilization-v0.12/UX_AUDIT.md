# Experiencia de usuario

## Segunda fase

La ejecución normal de WebKitGTK bajo Xvfb completó 209 comprobaciones, incluidas las posteriores al sondeo. Ver [informe nativo](NATIVE_SMOKE_REPORT.md). Se conservaron los temas y la disposición. La reutilización de filas en Detalles exige actualizar rutas, selección e interacción al desplazarse. El banco de Chromium comprueba la coincidencia de todas las filas con el intervalo virtual y la selección mediante clic. El ensayo nativo de 100.000 entradas verifica también las rutas. Los estados de espera de automatización y de error de vídeo se comunican en las vistas existentes.

## Observaciones de la fase anterior

Se preservaron la barra de pestañas, la disposición de comandos, la barra de estado y los tres temas existentes. Los cambios se concentran en `frontend/network-view.js`, `frontend/connections.js`, `frontend/explorer.html` y `frontend/file-tools.js`.

- La acción lateral de eliminar un equipo tiene nombre accesible específico y título. También se encuentra en el menú de contexto y detalles. Se confirma con el diálogo nativo de la interfaz HTML. El mensaje distingue la eliminación del perfil del desmontaje. Los avisos de llavero se presentan después del guardado.
- En pestañas abiertas sobre una raíz eliminada se vuelve a Equipos. En una carpeta montada se conserva el acceso con el límite del montaje. Las entradas de papelera que no se pueden verificar se cuentan y se preservan.
- Se verificaron en Chromium a 800×500 cancelación con Escape, clic secundario, confirmación y refresco entre vistas. Se comprobó además el cierre real de Explorer y Photos y la actualización de la segunda ventana en WebKitGTK con `scripts/smoke-network.py`.
- El diagnóstico del smoke general alcanzó iconos en lista, mosaicos y cuadrícula, temas claro, oscuro y DVG, pestañas, terminal, selección múltiple, teclas de dirección, cambio de foco en doble panel, vista previa y configuración. Se detuvo en la comprobación del codificador. No acredita una pasada gráfica completa.

Pendientes en un escritorio real, comprobar escalado fraccional HiDPI, lectores de pantalla, menús y submenús con teclado, arrastre hacia y desde otra aplicación, foco en la barra de direcciones y progreso de una operación remota. Repetir con compositor Wayland y con XFCE en X11. No hay evidencia suficiente para descartar todas las regresiones visuales.
