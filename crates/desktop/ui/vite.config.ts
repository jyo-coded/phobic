import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import solid from "vite-plugin-solid";

export default defineConfig({
  plugins: [solid()],
  // the types come straight from the Rust core (cargo test writes them)
  resolve: { alias: { "@core": fileURLToPath(new URL("../../core/bindings/core.ts", import.meta.url)) } },
  server: { port: 5178, strictPort: true, fs: { allow: ["../../.."] } }, // the repository: types of the core, optional packages
  build: { target: "chrome120", cssMinify: true, chunkSizeWarningLimit: 400 },
});
