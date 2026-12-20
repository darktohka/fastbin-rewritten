import { fileURLToPath, URL } from "node:url";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: {
      "@": fileURLToPath(new URL("./src", import.meta.url)),
    },
  },
  // pow-captcha-react spawns its solver with `new Worker(new URL("./worker.js",
  // import.meta.url), { type: "module" })`. Vite's dependency pre-bundling does
  // not follow that URL, so the package is served as-is in dev and processed by
  // the regular pipeline (including the worker plugin) in build.
  optimizeDeps: {
    exclude: ["pow-captcha-react"],
  },
  worker: {
    format: "es",
  },
  build: {
    outDir: "../dist",
    emptyOutDir: true,
    assetsDir: "assets",
    target: "es2022",
  },
  server: {
    proxy: {
      "/api": "http://localhost:3000",
      "/captcha": "http://localhost:3000",
      "/raw": "http://localhost:3000",
      "/documents": "http://localhost:3000",
    },
  },
});
