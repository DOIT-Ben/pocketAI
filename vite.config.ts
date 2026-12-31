import { defineConfig } from "vite";
// @ts-expect-error type error without @types/node package
import process from "node:process";
import { fileURLToPath } from "node:url";
const host = process.env.TAURI_DEV_HOST;

export default defineConfig(() => ({
  clearScreen: false,
  build: {
    target: "es2022",
    cssMinify: true,
    rollupOptions: {
      // Five pages: titlebar UI, settings, feedback, system-wide quickbar, and desktop floating orb.
      input: {
        main: fileURLToPath(new URL("./index.html", import.meta.url)),
        settings: fileURLToPath(new URL("./settings.html", import.meta.url)),
        feedback: fileURLToPath(new URL("./feedback.html", import.meta.url)),
        quickbar: fileURLToPath(new URL("./quickbar.html", import.meta.url)),
        orb: fileURLToPath(new URL("./orb.html", import.meta.url)),
      },
    },
  },
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
  },
}));
