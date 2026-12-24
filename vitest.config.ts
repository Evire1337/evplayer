import path from "node:path";
import { defineConfig } from "vitest/config";

export default defineConfig({
  resolve: { alias: { "@": path.resolve(__dirname, "src") } },
  // a page around every test file took most of the time: a file that needs one says so in its
  // first line (// @vitest-environment jsdom)
  test: { environment: "node", include: ["src/**/*.test.ts"] },
});
