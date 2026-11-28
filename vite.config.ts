import { defineConfig } from "vitest/config";

export default defineConfig({
  root: "ui",
  cacheDir: "../node_modules/.vite",
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
  },
  build: {
    outDir: "../dist",
    emptyOutDir: true,
    target: "es2022",
  },
  test: {
    include: ["src/**/*.test.ts"],
    environment: "node",
  },
});
