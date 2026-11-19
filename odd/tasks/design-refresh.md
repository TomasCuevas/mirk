# Design refresh — every screen, one language

Objective: mockups for the screens that have none, and one unified language across the app and the reader. Branch: `feat/reader-0.2.0`. Delivery: design only (`design/`), no source changes.

## Specs

- S1 — (owner, verbatim) "Tambien tienes que crear mockups en /design para las pantallas que aun no tiene mockups. Tienes que hacer mockup para 2 por fila, 3 por fila, 4 por fila y pantalla completa. Tambien, tienes que aplicar mejoras a esos diseños, no unicamente aplicar el mismo diseño que ya tiene la app"
- S2 — (owner, verbatim) "Tienes que hacer Inicio/Biblioteca/Ajustes, tambien todas las subpantallas de ajustes y tambien refinar los mockups que hay sobre el lector de pdf, unificar todos correctamente"

## Tasks

- [ ] D1 (S1, S2): **One group per screen.** Biblioteca at 430, 634, 838 and 1920 plus its four worst states (`design/library/`); Ajustes (index) at 430 and 1920 (`design/settings/`); and every settings sub-screen its own group with its own canvas URL: `design/settings-reading/`, `design/settings-library/`, `design/settings-window/` (430 and 1920, because it is where the four modes are chosen) and `design/settings-app/`. Every board improves on what the running application draws today and names that improvement in its `tradeoff`. Route: delegated.
- [ ] D2 (S2): **One reader group.** `design/pdf-reader-responsive/` becomes the only reader design: its four boards take the bar the owner chose (`design/reader-chrome/01-merged-back.html`, implemented) and gain the concentration board (`03-concentration.html`), so 2/3/4/fullscreen and concentration share one chrome. `design/reader-chrome/` is then retired, recorded in the log. Route: delegated.
- [x] D5 (S3): **Ajustes, again from the structure.** The first settings attempt was rejected whole — its structure, its copy and the way a setting is shown — so `design/settings/` is rewritten as four boards carrying three genuinely different structures (one page with no sub-screens, a persistent two-pane, rows that open a sheet) at the two extreme widths, each naming its tradeoff. The four rejected sub-screen groups stay on disk as the rejected first version. Route: delegated.
- [ ] D3 (S1): Canvas open with both groups, owner review. Route: inline.
- [ ] D4: Implementation of whatever the owner approves, in slices. Blocked on D3.

## Log

L1 — "Tambien tienes que crear mockups en /design para las pantallas que aun no tiene mockups. Tienes que hacer mockup para 2 por fila, 3 por fila, 4 por fila y pantalla completa. Tambien, tienes que aplicar mejoras a esos diseños, no unicamente aplicar el mismo diseño que ya tiene la app"
L2 — "Tienes que hacer Inicio/Biblioteca/Ajustes, tambien todas las subpantallas de ajustes y tambien refinar los mockups que hay sobre el lector de pdf, unificar todos correctamente"

L3 — "Hermano, estas haciendo todos los mockups sobrea /apps-screens. Tienes que separar la URL por pantalla, no meter todos los mockups en un mismo grupo. Me entiendes?" The group was one folder and therefore one canvas URL; it is now six, one per screen: `design/library/` (four modes plus the four worst states), `design/settings/` (the index, 430 and 1920), `design/settings-reading/`, `design/settings-library/`, `design/settings-window/` (430 and 1920) and `design/settings-app/`. The reader keeps its own `design/pdf-reader-responsive/`. `design/app-screens/` is gone; the boards themselves did not change, only where they live and which manifest lists them. The reason is review, not the canvas: a screen is a thing to judge on its own, and eleven boards behind one address is a gallery, not a decision.

L4 — "Todos los mockups relacionados a ajsutes no me gustan. Mejora su estructura, su copy y la forma en si que se muestran los ajustes". Rejected wholesale, and rightly: the first attempt kept the application's own shape — an index of four cards that each push a full screen — and dressed it up. Three things were wrong and they are separable. **The structure** drills in and out for settings that are only a dozen rows in total, so every change costs a navigation in both directions and the index is never on screen when the setting is. **The copy** explains the section ("De dónde puede leer Mirk su posición", "Cuatro secciones, un tema cada una") instead of stating what the setting is now, so the screen answers a question nobody asked and hides the one that matters. **The presentation** makes every setting a panel with a summary sentence, which is the same visual weight for "idioma" and for "carpeta vigilada", so nothing is scannable.

The replacement is three structures, not three skins: one page where every setting is a row and the sub-screens disappear; a persistent two-pane where the section list is always visible and the right side changes; and compact rows that open a sheet over the index instead of pushing a screen. Each board states its tradeoff, and the copy rule for all three is the same — the row says what the setting *is now*, in one line, and the section title is a word, not a thesis. The four rejected sub-screen groups stay on disk so the rejection has a record, not so it can be restored.
