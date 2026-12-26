import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";
import { language } from "./locale/plugin.ts";

export default defineConfig({
  plugins: [language(), react()],
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**"] } },
  build: { target: "safari16" },
});
