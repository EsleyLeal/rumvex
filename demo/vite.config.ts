import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

/** Demonstração no navegador: a tela real do Rumvex com o backend simulado (`mock.ts`). */
export default defineConfig({
  root: "demo",
  base: "./",
  plugins: [react()],
  server: { port: 1430, strictPort: true, fs: { allow: [".."] } },
  build: { outDir: "dist", emptyOutDir: true },
  test: { root: ".", include: ["demo/**/*.test.ts"], environment: "node" },
});
