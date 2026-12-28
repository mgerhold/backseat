// ESLint configuration of the Backseat extension: the recommended JavaScript rules and the
// type-checked recommended rules of typescript-eslint for the TypeScript sources.

import js from "@eslint/js";
import { defineConfig } from "eslint/config";
import tseslint from "typescript-eslint";

export default defineConfig(
    { ignores: ["out/", "dist/", "node_modules/"] },
    js.configs.recommended,
    {
        files: ["src/**/*.ts"],
        extends: [tseslint.configs.strictTypeChecked, tseslint.configs.stylisticTypeChecked],
        languageOptions: {
            parserOptions: {
                projectService: true,
                tsconfigRootDir: import.meta.dirname,
            },
        },
    },
    {
        // `describe` and `it` of Node's test runner return promises that the runner awaits itself.
        files: ["src/test/**/*.ts"],
        rules: {
            "@typescript-eslint/no-floating-promises": [
                "error",
                {
                    allowForKnownSafeCalls: [{ from: "package", package: "node:test", name: ["describe", "it"] }],
                },
            ],
        },
    },
);
