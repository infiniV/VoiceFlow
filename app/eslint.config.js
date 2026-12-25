import js from "@eslint/js";
import globals from "globals";
import reactHooks from "eslint-plugin-react-hooks";
import tseslint from "typescript-eslint";

export default tseslint.config(
  { ignores: ["dist", "src-tauri", "src/lib/bindings.ts"] },
  {
    extends: [js.configs.recommended, ...tseslint.configs.recommended],
    files: ["**/*.{ts,tsx}"],
    languageOptions: { ecmaVersion: 2023, globals: globals.browser },
    plugins: { "react-hooks": reactHooks },
    rules: {
      ...reactHooks.configs.recommended.rules,
      "@typescript-eslint/no-unused-vars": ["error", { argsIgnorePattern: "^_", varsIgnorePattern: "^_" }],
      // Shipped code reports through the UI or console.warn/error, never leftover debug logging.
      "no-console": ["error", { allow: ["warn", "error"] }],
      "no-debugger": "error",
      // Actions are written, not drawn (DESIGN.md, Words not icons). A separate rule so the test and mock block below keeps it.
      "no-restricted-imports": ["error", { patterns: [{ group: ["lucide-react", "lucide-react/*"], message: "Write the action as a word. See DESIGN.md." }] }],
      // Backend calls go through the generated bindings (src/lib/bindings.ts) and src/lib/platform.ts.
      "@typescript-eslint/no-restricted-imports": [
        "error",
        { patterns: [{ group: ["@tauri-apps/api", "@tauri-apps/api/*"], allowTypeImports: true, message: "Call the backend through @/lib/bindings or @/lib/platform." }] },
      ],
      "no-restricted-syntax": [
        "error",
        { selector: "ImportExpression[source.value=/^@tauri-apps\\/api/]", message: "Call the backend through @/lib/bindings or @/lib/platform." },
      ],
    },
  },
  {
    // The IPC layer, the browser mock of it, and test setup may use the Tauri API directly.
    files: ["src/lib/**", "src/mock/**", "src/test/**", "**/*.test.{ts,tsx}"],
    rules: { "@typescript-eslint/no-restricted-imports": "off", "no-restricted-syntax": "off" },
  },
);
