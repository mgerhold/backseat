/**
 * Smoke tests of the bundled extension (`dist/extension.js`), which `npm test` builds before
 * running the tests. The bundle is loaded in Node with a stub for the `vscode` module, which only
 * VS Code provides; this checks that it loads and needs no other packages at runtime, because the
 * packaged extension contains no `node_modules/`.
 */

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire, isBuiltin } from "node:module";
import { dirname, join } from "node:path";
import { describe, it } from "node:test";
import { compileFunction } from "node:vm";

/** The directory of the extension; the compiled test runs from `out/test/`. */
const EXTENSION_DIR = join(__dirname, "..", "..");

/** Loads Node's built-in modules for the bundle. */
const nodeRequire = createRequire(__filename);

/** The signature of a CommonJS module body, as Node wraps it. */
type ModuleBody = (
    exports: Record<string, unknown>,
    require: (name: string) => unknown,
    module: { exports: Record<string, unknown> },
    filename: string,
    dirname: string,
) => void;

/**
 * Returns a stub of the `vscode` module: an object with every class, enum, namespace, constant
 * and function that the API types (`@types/vscode`) declare, each a stub class. Code of
 * `vscode-languageclient` extends classes of the API (such as `vscode.CompletionItem`) while
 * loading, and TypeScript's module interop copies only the module's own properties.
 */
function vscodeStub(): Record<string, unknown> {
    const types = readFileSync(nodeRequire.resolve("@types/vscode/index.d.ts"), "utf8");
    const stub: Record<string, unknown> = {};
    for (const [, name] of types.matchAll(/^\s*export (?:class|enum|namespace|const|let|function) (\w+)/gm)) {
        stub[name] = class {
            /** The name of the stubbed API element. */
            readonly stubOf = name;
        };
    }
    return stub;
}

/** The module exports of the loaded bundle and the modules it required while loading. */
interface LoadedBundle {
    /** The exports of the bundle. */
    exports: Record<string, unknown>;
    /** The names of the modules the bundle required, in order. */
    required: string[];
}

/** Returns the path of the bundle that the manifest (`package.json`) names as its `main`. */
function bundlePath(): string {
    const manifest = JSON.parse(readFileSync(join(EXTENSION_DIR, "package.json"), "utf8")) as { main: string };
    return join(EXTENSION_DIR, manifest.main);
}

/**
 * Loads the bundle as a CommonJS module. `require("vscode")` returns a stub; Node's
 * built-in modules are loaded as usual; any other module fails to load.
 */
function loadBundle(): LoadedBundle {
    const filename = bundlePath();
    const required: string[] = [];
    const vscode = vscodeStub();
    const requireStub = (name: string): unknown => {
        required.push(name);
        if (name === "vscode") {
            return vscode;
        }
        if (isBuiltin(name)) {
            return nodeRequire(name) as unknown;
        }
        throw new Error(`the bundle requires the module "${name}", which is not part of it`);
    };
    const module = { exports: {} as Record<string, unknown> };
    const body = compileFunction(readFileSync(filename, "utf8"), ["exports", "require", "module", "__filename", "__dirname"], {
        filename,
    }) as ModuleBody;
    body(module.exports, requireStub, module, filename, dirname(filename));
    return { exports: module.exports, required };
}

describe("bundle", () => {
    it("is the main entry point of the manifest", () => {
        assert.equal(bundlePath(), join(EXTENSION_DIR, "dist", "extension.js"));
    });

    it("loads with a stubbed vscode module and exports activate and deactivate", () => {
        const { exports } = loadBundle();
        assert.equal(typeof exports.activate, "function");
        assert.equal(typeof exports.deactivate, "function");
    });

    it("requires only the vscode module and Node's built-in modules", () => {
        const { required } = loadBundle();
        assert.ok(required.includes("vscode"), `the bundle did not require vscode: ${required.join(", ")}`);
        assert.deepEqual(
            required.filter((name) => name !== "vscode" && !isBuiltin(name)),
            [],
        );
    });
});
