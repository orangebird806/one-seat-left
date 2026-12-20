import { defineConfig } from "vite";
export default defineConfig({
  build: { manifest: true, rollupOptions: { input: ["index.html", "lessons.html"] } },
  server: { proxy: { "/api": "http://127.0.0.1:3000" } },
});
