import { readFileSync } from "node:fs";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vitest/config";

// The installed version has one source: the root `package.json`, which `scripts/version-sync.sh`
// keeps equal to `Cargo.toml` and `tauri.conf.json`. Reading it here is what lets Aplicación say
// which version is running instead of inventing one.
const { version } = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8")) as {
  version: string;
};

// Run from the repository root (`bun run build`), because `root` is resolved relative to the
// working directory. The output has to land where `crates/mirk-desktop/tauri.conf.json` says the
// frontend dist is, since Tauri embeds it at compile time.
export default defineConfig({
  // Stamped at every build and every dev start, so the running application can say which frontend it is.
  // Three failed fixes were chased on a machine running an older bundle; this line makes that question
  // answerable instead of arguable.
  define: {
    __BUILD_STAMP__: JSON.stringify(new Date().toISOString()),
    __APP_VERSION__: JSON.stringify(version),
  },
  root: "web",
  plugins: [svelte()],
  build: {
    outDir: "dist",
    emptyOutDir: true,
    target: "es2022",
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
  },
  test: {
    // Two projects, because the suite tests two kinds of thing.
    //
    // Most files test pure string/state decisions and need no DOM at all. The click tests need a
    // browser: they mount a component and press a button, which the server-side render used elsewhere
    // cannot do — and under `environment: node` Svelte resolves to its server build, so `mount` is not
    // even available. Keeping them apart means neither borrows a capability it does not need (L64).
    projects: [
      {
        extends: true,
        test: {
          name: "node",
          environment: "node",
          include: ["src/**/*.test.ts"],
          exclude: ["src/**/*.dom.test.ts"],
        },
      },
      {
        extends: true,
        resolve: { conditions: ["browser"] },
        test: {
          name: "dom",
          environment: "happy-dom",
          include: ["src/**/*.dom.test.ts"],
        },
      },
    ],
  },
});
