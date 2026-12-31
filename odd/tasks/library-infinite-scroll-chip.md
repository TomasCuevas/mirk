# Feature: Biblioteca con scroll infinito y chip de versión actual

Status: in_progress — mockup aprobado (L4), implementación pendiente
Created: 2026-12-30
Branch: `feat/library-infinite-scroll-chip`
Design: `design/v2-screens/` (03/04 Biblioteca, 01/02 Inicio, 15 barra/chip)

## Specs

**S1 — Biblioteca con scroll infinito.** Quitar el paginador de Biblioteca (botones anterior/siguiente y rango de páginas). La grilla muestra un lote inicial y agrega automáticamente el siguiente lote cuando el lector llega cerca del final del scroll; al final del contenido cargado aparece una fila discreta «Cargando más libros…» mientras queden libros por mostrar. El usuario nunca tiene que tocar un botón para ver más libros.

**S2 — Biblioteca conserva el resto del comportamiento.** Se mantienen las columnas por layout (3 en ventana 634, 7 en maximizado), búsqueda, filtros, orden, tarjetas y acciones existentes, estados vacíos y de error. Cambiar búsqueda, filtro, orden o layout reinicia el lote mostrado al inicial; hacer scroll no pierde el foco ni duplica u omite libros; el indicador de cantidad (si existe) y las pruebas existentes siguen siendo coherentes.

**S3 — Chip de versión en la barra superior.** En el mismo lugar de la barra superior donde aparece el chip de actualización, cuando no hay actualización disponible (inactivo, verificando, al día o con error) se muestra la versión instalada en un chip neutro con el texto exacto `v<version>` (por ejemplo `v0.8.1`), sin ícono y no interactivo; tiene etiqueta accesible «Versión instalada v0.8.1». Cuando hay actualización disponible se conserva el chip interactivo actual («Actualizar a …»), mientras se instala se conserva el progreso, y el chip se oculta con el chrome en concentración como antes.

**S4 — Copys es/en.** Los textos nuevos siguen en español e inglés con paridad de claves y placeholders; la versión visible del chip es `v{version}`. El usuario pidió: «en la parte superior, en la barra, la version actual instalada, en el mismo chip que aparece para actualizar, cuando no haya actualizaciones debe decir la version actual». Comentario de diseño aplicado: «No me gusta el icono utilizado, en su lugar deberias sacar el icono y solo dejar "v0.8.1"».

**S5 — Estructura de diseño única.** Los mockups actuales viven en `design/v2-screens/` (25 tableros en orden lógico); `design/README.md` documenta las reglas y `design/system.md` la fuente actual de tokens. No se crean carpetas de diseño por feature.

## Tasks

| ID | Specs | Task | Route | Commit |
| --- | --- | --- | --- | --- |
| T1 | S3, S4 | Modelo `update_chip` con variante de versión actual y tests | inline | |
| T2 | S3, S4 | Render del chip en `window_bar.rs` sin ícono para versión actual, i18n y tests | inline | |
| T3 | S1, S2 | Biblioteca: estado de lotes, scroll infinito, quitar paginador, fila de carga y tests | inline | |
| T4 | S1-S5 | Verificación fmt/clippy/tests/x11/app de prueba y evidencia | inline | |

## Log

- **L1 — Pedido original (verbatim):** «Me gusta mucho mas que en biblioteca sea un infine scroll antes que una paginacion. Se me hace muy molesto tener que ir cambiando de pagina cada rato con un boton. Tambien, tienes que agregar en la parte superior, en la barra, la version actual instalada, en el mismo chip que aparece para actualizar, cuando no haya actualizaciones debe decir la version actual».
- **L2 — Mockup inicial:** creados tableros en `design/biblioteca-infinita/`; el owner pidió ajustar el chip de versión actual: «No me gusta el icono utilizado, en su lugar deberias sacar el icono y solo dejar "v0.8.1"». Aplicado solo en el tablero de estados; luego se consolidó como `design/v2-screens/15-barra-chip-estados.html`.
- **L3 — Estructura de diseño:** el owner señaló choque con `v2-screens` y proliferación de tableros sueltos/v1; se consolidaron todos los tableros actuales en `design/v2-screens/` (25), se eliminó v1 y carpetas por feature, y se documentó en `design/README.md`; commit `330b110`.
- **L4 — Aprobación:** el owner aprobó los boards de Biblioteca infinita y chip de versión dentro de `v2-screens` y autorizó implementar en la app.
