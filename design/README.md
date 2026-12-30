# Mirk design boards

This directory is the visual record of Mirk. The current canonical set is indexed here; old
per-feature folders and superseded boards are not kept in the working tree.

## Canonical sets

### `design/v2-screens/` — current app screens and overlays (25 boards)

Manifest: `design/v2-screens/design.json` · feature: `odd/tasks/mirk-v2.md`

| Group | Boards |
| --- | --- |
| Inicio | `01-inicio-windowed.html`, `02-inicio-maximized.html` |
| Biblioteca | `03-biblioteca-windowed.html`, `04-biblioteca-maximized.html` (scroll infinito, sin controles de página) |
| Lector | `05-lector-windowed.html`, `06-lector-maximized.html`, `07-lector-concentracion.html`, `08-lector-titulo-hover.html`, `09-lector-opciones-hover.html`, `10-lector-opciones-hover-max.html` |
| Ajustes | `11-ajustes-windowed.html`, `12-ajustes-maximized.html` |
| Editor | `13-editor-documento.html` |
| Estados | `14-estados.html` |
| Barra y chip | `15-barra-chip-estados.html` |
| Historial | `16-historial-windowed.html`, `17-historial-maximizado.html`, `18-historial-menu.html`, `19-historial-copias.html`, `20-historial-confirmaciones.html`, `21-historial-paginas.html` |
| Novedades | `22-novedades-windowed.html`, `23-novedades-una-version.html`, `24-novedades-maximizado.html`, `25-novedades-contenido.html` |

`design/v2-screens/comments.json` keeps historical review comments for the board names they were
filed against; its content is untouched by renumbering.

### Other legitimate sets

- `design/v2-onboarding/` — first-run onboarding, 10 boards (windowed 634 × 844 and maximized
  1440 × 900), manifest `design/v2-onboarding/design.json`, feature `odd/tasks/mirk-v2.md`.
- `design/mirk-iconos/` — Vigía app mark, manifest `design/mirk-iconos/design.json`.
- `design/landing/` — accepted product landing, manifest `design/landing/design.json`.

### Shared system

- `design/system.md` and `design/system.html` — tokens, typography, geometry and component rules.
  Current token source of truth: `crates/mirk-ui/src/theme.rs`.

## Rules

- New UI changes update the canonical boards in `design/v2-screens/` directly (and the relevant set
  above when the change belongs to onboarding, the icon, or the landing). Do not create per-feature
  folders for new screenshots or mockups.
- Remove superseded or duplicate boards when a board is replaced; keep one logical current set.
- Keep board visuals and copy reviewable: one HTML board per state, width/height recorded in its
  manifest, and manifest artboards ordered logically.
- Current app layouts are 634 × 844 windowed and 1440 × 900 maximized. Compact/old 2–4-column modes
  are retired.

## History

The V1 boards and the older per-feature folders (Biblioteca infinita, Lector barra, Historial,
Novedades and the pre-SVG-backup zip) were consolidated into `design/v2-screens/` and removed from the
working tree. Their records remain preserved in git history; do not recreate separate feature folders.
