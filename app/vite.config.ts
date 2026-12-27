import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [svelte()],
  // Phones that haven't updated their WebView in a while, and older WebKitGTK.
  build: { target: ["chrome105", "safari16"] },
  clearScreen: false,
  // TAURI_DEV_HOST is set when running on a phone, which has to reach this machine.
  server: { port: 1420, strictPort: true, host: process.env.TAURI_DEV_HOST || "127.0.0.1" },
});
