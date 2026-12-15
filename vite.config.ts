import { defineConfig } from "vite";
// @ts-expect-error type error without @types/node package
import process from "node:process";
const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
export default defineConfig(() => ({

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

  // 4. окна = HTML-страницы (бар, Control Center, лаунчер)
  build: {
    rollupOptions: {
      input: {
        main: "index.html",
        "control-center": "control-center.html",
        launcher: "launcher.html",
        dock: "dock.html",
        calendar: "calendar.html",
        "tray-popup": "tray-popup.html",
        weather: "weather.html",
        music: "music.html",
        clipboard: "clipboard.html",
        dashboard: "dashboard.html",
        settings: "settings.html",
        "dock-preview": "dock-preview.html",
      },
    },
  },
}));
