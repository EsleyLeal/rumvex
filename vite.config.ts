/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
// @ts-expect-error tipo ausente sem o pacote @types/node
import process from "node:process";

const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
export default defineConfig(() => ({
  plugins: [react()],

  // Opções para o Tauri (só valem em `tauri dev` / `tauri build`)
  // 1. não esconder erros do Rust
  clearScreen: false,
  // 2. o Tauri espera porta fixa; falha se ocupada
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    // 3. não observar o backend Rust
    watch: { ignored: ["**/src-tauri/**", "**/crates/**", "**/target/**"] },
  },

  test: {
    include: ["src/**/*.test.{ts,tsx}"],
    environment: "node",
  },
}));
