# Tanatl · Resultado de la fase de estabilización

**Recomendación de ingeniería — aplazar la candidata 0.12.0.** Se corrigió el problema principal de persistencia y se verificó en dos ventanas nativas con perfiles de prueba. Siguen abiertos el smoke general, integraciones con montajes y credenciales reales, y la validación de rendimiento en los equipos objetivo. Se mantiene 0.11.0 en los manifiestos de aplicación.

Los cambios permanecen en `astra/stabilization-v0.12`, con base `269df5639dfe4c90c6da6f9f7c2f8efa18811533`. Para identificar la revisión, los archivos y los commits desde la raíz se puede ejecutar

```sh
git rev-parse HEAD
git diff --name-status 269df56..HEAD
git log --oneline --reverse 269df56..HEAD
```

## Balance

| Área | Resultado de la rama | Referencia |
| --- | --- | --- |
| Red | Se eliminan perfiles y accesos heredados sin borrar contenido remoto. Se verificó cancelar, cerrar, abrir de nuevo y conservar otra cuenta. | [Red](NETWORK_CONNECTIONS_FIX.md) |
| Archivos | Revalidación en papelera y deshacer, verificación de reanudación y publicación, cuotas en el extractor integrado. | [Auditoría](AUDIT_REPORT.md) |
| Automatización | Cinco repeticiones bajo presión con observador real y política controlada. Pendiente confirmar la causa exacta en CI. | [Diagnóstico](ROOT_CAUSE_ANALYSIS.md) |
| Pruebas | 237 del núcleo y 9 de Tauri aprobadas. Cuatro de las nueve omitidas se probaron por separado. Frontend y smoke de red aprobados. El smoke general venció a 90 s. | [Matriz](REGRESSION_TESTS.md) |
| Seguridad | Bloqueos actualizados. Quedan advertencias de GLib y paquetes sin mantenimiento. | [Revisión](SECURITY_REVIEW.md) |
| Rendimiento | 200 → 51 llamadas de paginación simulada. RSS de producción de 377,57 y 410,25 MiB en el invitado. No se cumplieron las metas en estas muestras. | [Rendimiento](PERFORMANCE_REPORT.md) |
| Interfaz | Se mantiene el diseño de Windows 11 y DVG. Falta revisión física de compositor, accesibilidad y periféricos. | [UX](UX_AUDIT.md) |

El [plan](IMPLEMENTATION_PLAN.md), la [arquitectura](ARCHITECTURE_REVIEW.md), el [registro de cambios](CHANGELOG.md) y la [lista de salida e instalación local](RELEASE_CHECKLIST.md) completan la entrega. El ejecutable se compiló sin empaquetado ni arnés QA. No se instaló la aplicación, no se publicaron cambios ni se modificó main.
