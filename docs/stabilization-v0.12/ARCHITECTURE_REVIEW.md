# Arquitectura y límites

La aplicación distribuida se compone de tres partes. El contrato de `frontend/bridge.js` comunica el DOM con Tauri mediante comandos y eventos. `src-tauri/src/main.rs` mantiene ventanas, tareas y permisos. `crates/explorer-core/src/lib.rs` dirige las operaciones de almacenamiento y red, sin dependencia de una ventana. La interfaz de Claude ya está en la base 269df56.

| Responsabilidad | Decisión de esta fase |
| --- | --- |
| Red | Mover la recarga, el guardado condicional y la retirada de accesos antiguos a `frontend/network-view.js`. Mantener los montajes detectados en `network-management.js`. |
| Navegación, pestañas, paneles y sesión | Conservar las funciones compartidas de `frontend/explorer.html`. Su contrato incluye versiones de carga, historial por pestaña, selección y el único escritor de sesión. La siguiente extracción debería separar serialización y restauración con las pruebas de orden de escrituras. |
| Teclado, menús, selección y portapapeles | Conservar la captura de teclado de los menús y la selección previa al clic contextual. Separar las acciones de selección antes de trasladar sus manejadores. |
| Miniaturas y ajustes | Conservar el presupuesto compartido por ventana, vaciar las referencias del panel al cambiar de carpeta, mantener la invalidación al alterar ajustes. |
| Comprimidos | Encapsular libarchive en `actions/extract.rs`. `actions.rs` decide sobre Ark y publicación. El centro de tareas es propietario de la cancelación del extractor integrado. |
| Legado | `tests/bridge-contract.json` enumera las 68 funciones que se obtenían por expresión regular de preload. `scripts/check-frontend.mjs` comprueba su presencia. El código original permanece en `docs/legacy-electron/`, fuera de `frontendDist`. Se conservan LICENSE y `docs/UPSTREAM.md`. |

No se añadió un framework. El verificador web ejecutó las funciones de ambos HTML con el arranque de Explorer inhibido explícitamente. El número de métodos es una prueba de presencia, sin garantía de equivalencia semántica. Persisten dependencias de variables globales entre los módulos web. La separación restante necesita pruebas de navegación simultánea, foco y restauración antes de mover más código.
