# Evaluación de RC1

Punto de partida de fase 2 en `astra/stabilization-v0.12`, `e713ce11d44d8d85f3c757315b862994558baa76`. Se conservaron los 18 commits anteriores. La comparación detallada de cambios y decisiones está en [auditoría](AUDIT_REPORT.md).

| Criterio | Evidencia y alcance |
| --- | --- |
| 1. Baja recuperable | [Seis fronteras](NETWORK_CRASH_RECOVERY.md) con SIGKILL y error inyectado, tmpfs lleno, doble reapertura y ocho escritores. Falta el ensayo de alimentación física. |
| 2. Sin perfiles fantasma | Se conservaron la cuenta SSHFS ajena y el montaje activo en los casos aplicables. La respuesta anterior a una baja y recreación se descartó. Las vistas de dos ventanas y la reapertura pasaron. |
| 3. Protocolos y credenciales | [Montajes reales](NETWORK_CONNECTIONS_FIX.md) en red de laboratorio, llavero bloqueado y desbloqueado, credencial ausente, duplicados y autoinicio por comando. El ensayo positivo NFS con GVfs necesitó privilegios en la VM. No se usó un NAS físico. |
| 4. Interfaz y vídeo | [Smoke nativo](NATIVE_SMOKE_REPORT.md), con pruebas separadas de bloqueo, múltiples ventanas y servidores. |
| 5. Automatizaciones | [Pruebas adversas](ROOT_CAUSE_ANALYSIS.md) con notify, límite de recursos, desactivación, reanudación y dos reglas. No se autoriza saltarse la protección cuando no se pueden comprobar escritores. |
| 6. Comprimidos | [Pruebas del lector](SECURITY_REVIEW.md), presupuesto real, rechazo de enlaces, bloqueo, cancelación, publicación y limpieza. Las garantías del extractor integrado no cubren Ark. |
| 7. Regresión | [Matriz ejecutada](REGRESSION_TESTS.md) con 247 casos ordinarios del núcleo, 11 de Tauri y frontend. Las integraciones especiales se contabilizan aparte. |
| 8. Producción | [Binarios y paquetes](RELEASE_CHECKLIST.md) en Linux x86-64. Las comprobaciones de distribución son específicas de cada formato. |
| 9. Dependencias | Ambas auditorías Cargo y npm devolvieron código 0 con las [advertencias documentadas](SECURITY_REVIEW.md). No equivale a ausencia de riesgo de terceros. |
| 10. Rendimiento | [Series reproducibles](PERFORMANCE_REPORT.md) con datos reales y simulados separados. Los objetivos de arranque y memoria siguen sin acreditarse. |
| 11. Hardware | [Plan de validación física](PHYSICAL_TEST_CHECKLIST.md) separado de los resultados obtenidos. |

### Resultado

Se preparó localmente `0.12.0-rc.1` en `a66260d` para validación controlada. El código ejecutable coincide con 752608f salvo el ajuste de versión en los manifiestos y archivos de bloqueo. También se ajustó el PKGBUILD. Las pruebas prolongadas, las 277 comprobaciones con servidores y la inyección de fallos se ejecutaron durante la preparación en los commits que introdujeron los cambios, antes de ajustar la versión. Las pruebas ordinarias del núcleo y la aplicación, los cuatro casos especiales de bind, PDF, embeddings y WebDAV, el frontend, formato, Clippy, comprobación de compilación, auditorías y compilaciones optimizada y de depuración se repitieron con los manifiestos finales.

La candidata permite comenzar pruebas de campo. No se recomienda publicar una versión estable con estos datos. Faltan la validación de energía y NAS físicos, escritorios y GPU, y la verificación de las distribuciones de destino. Se deben revisar las advertencias de terceros antes de distribuir. No se creó una etiqueta, fusión, despliegue ni publicación.

En la candidata recompilada también finalizaron correctamente las 212 comprobaciones de WebKitGTK con 12.000 entradas y las 9 + 2 de eliminación y reapertura. En Debian 13 se actualizaron dos revisiones internas de 0.11.0 hasta RC1 y se retiró el paquete sin borrar los testigos del usuario. Véanse los [límites de las pruebas con pacman](RELEASE_CHECKLIST.md).
