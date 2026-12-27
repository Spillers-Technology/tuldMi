import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

export default defineConfig({
  root: "mobile/web",
  base: "./",
  plugins: [react()],
  build: { target: ["chrome100", "safari17"], sourcemap: false },
  test: { environment: "jsdom", include: ["*.test.{ts,tsx}"] },
});
