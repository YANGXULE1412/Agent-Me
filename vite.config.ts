import { defineConfig } from "vite";

const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  clearScreen: false,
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
  build: {
    rollupOptions: {
      input: ["index.html", "muse-card.html"],
      output: {
        manualChunks(id) {
          if (id.includes("/node_modules/@tauri-apps/")) {
            return "vendor-tauri";
          }
          if (id.includes("/src/locales/")) {
            return "locales";
          }
          if (id.includes("/src/views/") && !id.endsWith("Modal.ts") && !id.endsWith("Modals.ts")) {
            return "views";
          }
          if (id.includes("/src/utils/") || id.includes("/src/constants/")) {
            return "app-core";
          }
          return undefined;
        },
      },
    },
  },
});
