# Mirk landing page

Sitio estático en [Astro](https://astro.build) que implementa el tablero `design/landing/01-volver-a-leer.html`. Vive separado de la aplicación GPUI: no modifica el binario de escritorio ni requiere Rust para compilarse. Publicado en [tomascuevas.github.io/mirk](https://tomascuevas.github.io/mirk/).

## Requisitos

- Node.js 22.12 o superior (Astro 6).
- npm 9.6.5 o superior.

## Comandos

```bash
cd site
npm install
npm run dev       # servidor local con recarga
npm run build     # genera dist/ estático
npm run preview   # sirve dist/ localmente
npm run check     # chequeo de tipos y de componentes Astro
```

El resultado de `npm run build` queda en `site/dist/` y se puede publicar en cualquier hosting estático (GitHub Pages, Cloudflare Pages, Netlify, un servidor propio).

## Descargas

Los botones de descarga enlazan a los artefactos publicados en GitHub Releases usando la versión de `[workspace.package]` en `Cargo.toml`:

- `https://github.com/TomasCuevas/mirk/releases/latest/download/Mirk_<version>_amd64.deb`
- `https://github.com/TomasCuevas/mirk/releases/latest/download/Mirk-<version>-1.x86_64.rpm`
- `https://github.com/TomasCuevas/mirk/releases/latest/download/Mirk_<version>_amd64.AppImage`

Si el repositorio o los nombres de los artefactos cambian, hay que actualizar `src/components/Download.astro`.

## Fuentes y contenido

- La fuente Inter se copia de `crates/mirk-ui/assets/fonts/` a `public/fonts/` con su licencia OFL. Los títulos usan Georgia, igual que los mockups.
- Los tokens visuales están en `src/styles/global.css`, alineados con `design/system.md`.
- Las portadas de ejemplo, la biblioteca interactiva y las demos de funciones futuras son datos de demostración; no representan progreso real de lectura.
- Las animaciones de entrada se activan una sola vez por elemento y se desactivan con `prefers-reduced-motion: reduce`.
