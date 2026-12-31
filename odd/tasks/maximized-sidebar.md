# Feature: Sidebar expandida en maximizado

Status: in_progress — mockup aprobado (L3), implementación pendiente
Created: 2026-12-30
Branch: `feat/library-infinite-scroll-chip`
Design: `design/v2-screens/` (02, 04, 12, 17, 24 maximizados)

## Specs

**S1 — Sidebar en maximizado.** Cuando la ventana está maximizada (`state.full_screen() == Some(true)`), la barra lateral izquierda crece de 56 px a **184 px** y cada destino de navegación muestra su ícono a la izquierda y el texto a la derecha: `Inicio`, `Biblioteca`, `Historial`, `Ajustes`. El estado activo conserva el indicador `brand-mid` a la izquierda y la superficie resaltada; `Ajustes` queda al pie.

**S2 — Ventana sin cambios.** En ventana no maximizada la barra lateral sigue compacta de **56 px**, solo íconos, con tooltips y el mismo comportamiento actual; no se muestran etiquetas.

**S3 — Contenido sin desbordes.** El ancho útil de las pantallas normales se calcula restando el ancho real de la sidebar expandida (184 px) cuando está maximizada, de modo que grillas, calendario de Historial, Ajustes y modales siguen entrando sin scroll horizontal ni solapamientos. El lector y onboarding (sin sidebar) no cambian.

**S4 — Accesibilidad y copys.** Las etiquetas visibles usan las claves i18n existentes de navegación es/en (`Inicio`/`Home`, `Biblioteca`/`Library`, `Historial`/`History`, `Ajustes`/`Settings`); se conservan `aria-label`, `aria-selected` y el foco/click actuales. En maximizado las etiquetas visibles hacen redundante el tooltip; en ventana se mantiene.

**S5 — Verificación.** Tests de navbar/width/theme y suite completa; app de prueba en maximizado y ventana.

## Tasks

| ID | Specs | Task | Route | Commit |
| --- | --- | --- | --- | --- |
| T1 | S1, S2, S4 | `navbar.rs` + `theme.rs`: ancho expandido/compacto, botones con label condicional y tests | inline | |
| T2 | S1, S3 | `main.rs`: pasar maximizado a navbar y ajustar ancho efectivo de pantallas para sidebar 184 px; tests | inline | |
| T3 | S1-S5 | Verificación completa, app de prueba, docs y commit | inline | |

## Log

- **L1 — Pedido original (verbatim):** «El sidebar en modo maximizado lo veo demasiado pequeño, tal vez en modo maximizado deberia tener el icono y a la derecha el texto de la opcion».
- **L2 — Mockups:** actualizados los 5 tableros maximizados de `design/v2-screens/` (02 Inicio, 04 Biblioteca, 12 Ajustes, 17 Historial, 24 Novedades) a sidebar de 184 px con etiquetas visibles; ventana compacta sin cambios; calendario de Historial ajustado a celdas de 12 px/gap 2 para entrar junto al panel de día.
- **L3 — Aprobación:** el owner aprobó la sidebar maximizada de 184 px con ícono + texto y autorizó implementar.
