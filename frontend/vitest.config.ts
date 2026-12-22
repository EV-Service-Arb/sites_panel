import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";

// Logic-level tests in Node, like the other Service-Arb fronts: the rules the
// screens obey live in plain modules (`model/`, `lib/`), so no DOM is needed.
export default defineConfig({
  resolve: {
    alias: {
      "@": fileURLToPath(new URL("./src", import.meta.url)),
      "@evinvest/sites-contract/checks": fileURLToPath(new URL("../ts/sites-contract/src/checks/index.ts", import.meta.url)),
      "@evinvest/sites-contract": fileURLToPath(new URL("../ts/sites-contract/src/index.ts", import.meta.url)),
      // sites-contract's own dependency, resolved from here: its sources are imported by path.
      "@evinvest/experiments": fileURLToPath(new URL("./node_modules/@evinvest/experiments", import.meta.url)),
    },
  },
  test: {
    environment: "node",
    include: ["tests/**/*.test.ts"],
    setupFiles: ["tests/setup.ts"],
  },
});
