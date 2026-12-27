import { fileURLToPath } from "node:url";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

const path = (relative: string) => fileURLToPath(new URL(relative, import.meta.url));

export default defineConfig({
  root: path("../mobile/web"),
  plugins: [react()],
  define: { "process.env.NODE_ENV": JSON.stringify("production") },
  build: {
    outDir: path("./Resources/Web-build"),
    emptyOutDir: true,
    target: "safari17",
    lib: {
      entry: path("../mobile/web/main.tsx"),
      name: "TuldMiVisits",
      formats: ["iife"],
      fileName: () => "visits.js",
      cssFileName: "visits",
    },
  },
});
