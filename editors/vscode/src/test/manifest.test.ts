/** Unit tests of the extension manifest (`package.json`). */

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, it } from "node:test";

/** The parts of the manifest that these tests check. */
interface Manifest {
    /** The activation events listed explicitly, if any. */
    activationEvents?: string[];
    /** The contribution points. */
    contributes: {
        /** The contributed languages. */
        languages: { id: string; extensions: string[] }[];
    };
}

/** Reads the manifest; the compiled test runs from `out/test/`. */
function readManifest(): Manifest {
    return JSON.parse(readFileSync(join(__dirname, "..", "..", "package.json"), "utf8")) as Manifest;
}

describe("manifest", () => {
    it("contributes the backseat language for .bs files", () => {
        const languages = readManifest().contributes.languages;
        assert.deepEqual(
            languages.map((language) => [language.id, language.extensions]),
            [["backseat", [".bs"]]],
        );
    });

    it("lists no onLanguage activation event, which VS Code derives from the contributed languages", () => {
        const events = readManifest().activationEvents ?? [];
        assert.deepEqual(
            events.filter((event) => event.startsWith("onLanguage:")),
            [],
        );
    });
});
