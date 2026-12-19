import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// @ts-expect-error process is a nodejs global
const host = process.env.TAURI_DEV_HOST;
// @ts-expect-error Vite runs this configuration in Node.
const storeBuild = process.env.VITE_MOUZI_MSIX_STORE === "1" || process.env.VITE_MOUZI_MSIX_TEST === "1";

// https://vite.dev/config/
export default defineConfig(async () => ({
  plugins: [react(), storeBuild && {
    name: "mouzi-store-locale-filter",
    enforce: "pre",
    transform(source, id) {
      if (!id.includes("/src/i18n/locales/") || !id.endsWith(".json")) return;
      const locale = JSON.parse(source);
      delete locale.settings.about.support;
      delete locale.settings.about.supportDesc;
      return JSON.stringify(locale);
    },
  }],

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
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
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
}));
