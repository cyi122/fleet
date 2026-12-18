import { readFileSync } from "node:fs";
import { defineConfig } from "vite";

const host = process.env.TAURI_DEV_HOST;

// Single source of truth for the app version shown in the UI: package.json,
// which is bumped in sync with tauri.conf.json / Cargo.toml every release.
// Injected at build time so the frontend can never carry a stale hardcoded
// version (0.3.2 shipped with APP_VERSION still "0.3.0", causing a false
// "new version 0.3.1 (current 0.3.0)" prompt on startup).
const pkg = JSON.parse(
  readFileSync(new URL("./package.json", import.meta.url), "utf-8"),
) as { version: string };

export default defineConfig({
  clearScreen: false,
  define: {
    __APP_VERSION__: JSON.stringify(pkg.version),
  },
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
});
