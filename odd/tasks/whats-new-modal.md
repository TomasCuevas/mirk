# Feature: Novedades tras una actualización

Status: done — release 0.8.0 publicada; fix de tamaño compacto y reapertura en curso (L8)
Created: 2026-12-30
Branch: `feat/whats-new-modal`
Design: `design/v2-screens/` (Ajustes board 11 y Novedades boards 22–25; ver `design/README.md`)

## Specs

**S1 — Modal al actualizar.** Al abrir Mirk después de una actualización, si la versión actual es mayor que la última versión registrada en la app, se muestra una sola vez un modal de «Novedades de Mirk» sobre la pantalla. Al cerrarlo con «Entendido», Escape o el botón de cerrar, se guarda la versión actual como vista. Si la app se cierra sin cerrar el modal, vuelve a mostrarse en el siguiente arranque.

**S2 — Todas las versiones intermedias.** El modal lista los cambios de todas las versiones publicadas posteriores a la versión anterior del usuario e iguales o anteriores a la actual. Ejemplo exacto del usuario: «si el usuario estaba en 0.2.0 y habia salido 0.3.0, 0.4.0, 0.5.0 y recien actualizo cuando ya estaba 0.6.0, tiene que mostrarle todas las cosas que se agregaron en todas las versiones». Se muestran de la más nueva a la más vieja, agrupadas por versión con su fecha.

**S3 — Primera vez y datos existentes.** En una instalación nueva vacía no se muestra el modal; se registra la versión actual. Si la app ya tenía datos (biblioteca o configuración inicial completada) pero no hay versión registrada —la primera versión con esta función— se muestran todos los cambios disponibles hasta la versión actual. Si la versión registrada es igual o mayor que la actual (sin actualización o downgrade), no se muestra.

**S4 — Lenguaje simple.** «Los cambios deben ser descriptos facilmente, para que lo entiendan todo tipo de usuarios, nada de tecnisimos complejos.» Cada entrada es una frase breve en español neutro impersonal y en inglés, sin nombres de tecnologías, tablas, archivos ni detalles internos; se describen los cambios que el usuario nota.

**S5 — Contenido de todas las versiones publicadas.** El catálogo incluye 0.1.0, 0.3.0, 0.4.0, 0.5.0, 0.6.0, 0.6.1, 0.7.0 y 0.8.0 con los cambios aprobados en el banco de contenido de `design/v2-screens/25-novedades-contenido.html`. Las versiones futuras agregan su entrada al catálogo y sus textos es/en siguiendo la guía de `CONTRIBUTING.md` › «What's new after an update»; un test exige que la versión vigente (`CARGO_PKG_VERSION`) exista en `RELEASES`.

**S6 — Diseño aprobado.** Modal centrado sobre el fondo atenuado (544 px original; 480 px en ventana y 816 px en maximizado según S8); encabezado con ícono de destellos, etiqueta de versión, título serif «Novedades de Mirk» y subtítulo que nombra la versión actual y desde cuál se actualiza; lista desplazable con versiones y viñetas; pie fijo con «Podés cerrar con Esc» y botón principal «Entendido»; con una sola versión nueva el modal se adapta al contenido sin scroll. Texto del subtítulo: «Estás en la 0.7.0. Estos son todos los cambios desde la 0.4.0 — 4 versiones nuevas.» / «Estás en la 0.7.0. Estos son los cambios de esta versión.» / «Estos son todos los cambios que incorporó Mirk hasta la 0.7.0.»

**S7 — Accesibilidad y cierre.** El diálogo atrapa el foco al abrir; Escape y el clic en el fondo lo cierran; el botón de cerrar tiene etiqueta accesible; la lista tiene foco propio para desplazarse con teclado; el cierre no interpreta Enter/Space fuera de sus controles.

**S8 — Tamaño compacto en ventana y reapertura.** En ventana no maximizada (`window.is_maximized() == false`, aunque la ventana restaurada sea ancha) el modal mide 480 px de ancho y como máximo 620 px de alto, con el pie fijo y la lista desplazándose; en maximizado mide 816 px de ancho (50% más que el ancho original de 544 px), acotado al ancho disponible, y conserva el alto disponible. Ajustes → Aplicación agrega una fila «Novedades de Mirk» debajo de Versión con detalle «Volvé a ver los cambios de las últimas versiones.» y botón «Ver novedades» que reabre el modal con todas las versiones hasta la actual, sin depender de si ya se cerró antes; al cerrarlo se conserva la última versión guardada.

## Tasks

| ID | Specs | Task | Route | Commit |
| --- | --- | --- | --- | --- |
| T1 | S2, S5 | Modelo de novedades bilingüe (`mirk-ui-model`): catálogo de versiones, filtrado por versión previa/actual, fechas y pruebas | inline | `c36d247` |
| T2 | S1, S3 | Persistencia de la última versión vista y detección de actualización al arrancar (`mirk-app` commands + `mirk-ui` state) con pruebas | inline | `47a0791` |
| T3 | S1, S4, S6, S7 | Modal de Novedades en `mirk-ui`, copys i18n es/en y pruebas de UI | inline | `47a0791` |
| T4 | S1-S7 | Verificación: fmt, clippy, tests workspace, build x11, app de prueba y evidencia | inline | `47a0791` |
| T5 | S6, S8 | Fix aprobado: modal compacto en ventana, fila Ver novedades en Ajustes → Aplicación, copys es/en y tests | inline | `d7306d1` |
| T6 | S8 | Limpiar y reorganizar mockups en `design/v2-screens/` (Ajustes 11 y Novedades 22–25) y verificar el fix | inline | `79696c7` |

## Log

- **L1 — Pedido original del usuario (verbatim):** «Quiero que desarrolles un modal que se muestre cada vez que el usuario actualiza la aplicacion, esto para informar de los cambios que se han introducido en las versiones nuevas.

  - Tiene que listar todos los cambios de todas las versiones. Por ejemplo, si el usuario estaba en 0.2.0 y habia salido 0.3.0, 0.4.0, 0.5.0 y recien actualizo cuando ya estaba 0.6.0, tiene que mostrarle todas las cosas que se agregaron en todas las versiones.
  - Los cambios deben ser descriptos facilmente, para que lo entiendan todo tipo de usuarios, nada de tecnisimos complejos.»
- **L2 — Mockup aprobado (2026-12-30):** el owner aprobó los 4 tableros iniciales de Novedades, hoy consolidados en `design/v2-screens/` (22 ventana multi-versión, 23 ventana una versión, 24 maximizado y 25 banco de copy 0.1.0–0.7.0, ampliado luego a 0.8.0), y autorizó implementar. Textos aprobados: título «Novedades de Mirk», botón «Entendido», aviso «Podés cerrar con Esc», etiqueta «Versión actual»; entradas simples por versión.
- **L3 — Decisión de datos:** el catálogo de cambios vive en la app (es/en) para funcionar sin red y sin límites de API; las notas de GitHub no se consultan en tiempo de ejecución. El modal no usa el aviso de actualización disponible en Ajustes ni reemplaza el flujo de instalación.
- **L4 — Decisión de primera vez:** una instalación nueva sin datos no ve el modal (no hubo actualización); un usuario con datos existentes sin versión registrada ve todo el historial disponible hasta la versión actual, para cubrir la primera versión que introduce esta función.
- **L5 — Implementación y verificación (2026-12-30):** T1 en `c36d247` (47 claves `whatsNew.*`, catálogo 0.1.0–0.7.0, helpers semánticos, setting `last_seen_version`, fix R2-001 de artboards). T2–T3 en `47a0791` (detección al cargar, persistencia al cerrar, modal GPUI accesible, seed del capturador para que el modal no tape capturas existentes). Evidencia: `cargo fmt --all --check` ok; `cargo clippy --workspace --all-targets -- -D warnings` ok; `cargo test --workspace` 1107 passed / 0 failed; `cargo check -p mirk-ui --features x11` ok; `scripts/version-sync.sh --check` ok; checks de UI 211, modelo whats_new 8, i18n 11. Límite: el entorno no tiene DISPLAY/Wayland para abrir la ventana de prueba; la verificación visual quedó en el mockup aprobado y los tests estructurales/de estado; `cargo check --features test-support` no aplica porque es feature de dev-dependencia de GPUI (el módulo de captura ya compiló con los tests).
- **L6 — Slice boundary:** tres commits de trabajo para la feature (`a38d90a` diseño/plan, `c36d247` catálogo/setting, `47a0791` modal+estado+capturador). El acumulado supera el tamaño de una revisión única (~2149 líneas HTML/CSS/Rust), por lo que la entrega se revisa/divide por slice en el flujo RDD.
- **L7 — Guía para releases futuros:** `CONTRIBUTING.md` › «What's new after an update» documenta los dos archivos a tocar (`whats_new.rs` y `catalog.rs`), la regla de lenguaje simple, paridad de placeholders y el conteo fijado; `whats_new.rs` agrega el test `the_running_version_has_an_entry_for_the_update_modal` que falla si se bumpea la versión sin entrada en el catálogo.
- **L8 — Pedido de fix del owner (verbatim):** «Un fix que hay que realizar. El modal es demasiado grande cuando no esta maximizada la aplicacion [Image #1] y tambien hay que agregar algun boton en algun lugar para poder ver el modal nuevamente cuando se desee». Aprobación del mockup: «Apruebo, pero ten cuidado, ve eliminando los mockups que no se ocupen mas, que fueron reemplazados por otros, porque si no, se llena de basura. Tambien, reorganiza para mantener un orden logico en los mockups». Decisión: ventana 480×máx 620, maximizado igual; fila «Novedades de Mirk» con botón «Ver novedades» en Ajustes → Aplicación; mockups activos renumerados 01–05 y obsoletos eliminados.
- **L9 — Fix implementado (2026-12-30):** `d7306d1` modal compacto (`modal_max_width`/`modal_max_height` según ancho <900), `AppState::show_whats_new` + acción `show_whats_new` en Ajustes, fila con copys es/en y tests de sizing, reapertura y copy. `79696c7` reorganiza mockups (hoy consolidados en `design/v2-screens/`: 11 ajustes y 22–25 novedades); eliminados los reemplazados. Checks: fmt, clippy `-D warnings`, tests workspace, x11 y version-sync en verde (`ALL_OK`). Slice boundary: dos commits (diseño y fix, ~587 líneas agregadas); la entrega se revisa/divide por slice.
- **L10 — Ancho maximizado (verbatim):** «Cuando esta maximizado la aplicacion, el modal es muy estrecho, tienes que ampliarlo un 50% mas». Mockup `03-modal-maximizado.html` actualizado a 816 px (544 × 1.5); aprobado por el owner. El ancho de ventana no maximizada queda en 480 px.
- **L11 — Corrección R3-001 (revisión nativa):** el sizing usaba ancho de viewport (<900 px) en vez del estado maximizado; una ventana restaurada ancha recibía 816 px y una maximizada en pantalla angosta recibía 480 px. Corregido: `WhatsNewView.maximized` viene de `window.is_maximized()`, `modal_max_width`/`modal_max_height` reciben `maximized` y acotan al ancho disponible; tests cubren ventana ancha restaurada (480/620), maximizado (816/alto disponible) y pantalla angosta maximizada (652).
