import path from "node:path";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react()],
  resolve: {
    // Mirrors tsconfig.json's own "@/*" -> "./src/*" path mapping — needed
    // once a test transitively imports a module reached only via that
    // alias (as of this test, @/theme/tokens through StatusChip/StatTile);
    // Next.js's own bundler and tsc both already resolve it, Vite didn't.
    alias: {
      "@": path.resolve(__dirname, "./src"),
    },
  },
  test: {
    environment: "jsdom",
    setupFiles: ["./vitest.setup.ts"],
    globals: true,
    css: true,
    exclude: ["e2e/**", "node_modules/**"],
  },
});
