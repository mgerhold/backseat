/** Unit tests of the virtual document of the core library that do not need VS Code. */

import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
    CORE_DOCUMENT_REQUEST,
    CORE_SCHEME,
    coreDocumentText,
    DOCUMENT_SELECTOR,
    LANGUAGE_ID,
} from "../coreDocument";

/** The URI of the virtual document of `core`, as the language server names it. */
const CORE_URI = "backseat-core:/core.bs";

describe("DOCUMENT_SELECTOR", () => {
    it("selects Backseat files and the scheme of the virtual document", () => {
        assert.equal(LANGUAGE_ID, "backseat");
        assert.equal(CORE_SCHEME, "backseat-core");
        assert.deepEqual(DOCUMENT_SELECTOR, [{ language: "backseat" }, { scheme: "backseat-core" }]);
        assert.ok(CORE_URI.startsWith(`${CORE_SCHEME}:`));
    });
});

describe("coreDocumentText", () => {
    it("asks the server for the text of the document with backseat/coreDocument", async () => {
        const requests: [string, unknown][] = [];
        const text = await coreDocumentText(CORE_URI, (method, params) => {
            requests.push([method, params]);
            return Promise.resolve({ text: "export class I32;\n" });
        });
        assert.equal(text, "export class I32;\n");
        assert.equal(CORE_DOCUMENT_REQUEST, "backseat/coreDocument");
        assert.deepEqual(requests, [["backseat/coreDocument", { uri: CORE_URI }]]);
    });

    it("rejects an unknown document and a malformed answer", async () => {
        for (const answer of [null, undefined, {}, { text: 42 }, "text"]) {
            await assert.rejects(
                coreDocumentText("backseat-core:/other.bs", () => Promise.resolve(answer)),
                { message: "the language server has no document `backseat-core:/other.bs`" },
            );
        }
    });

    it("passes on a failed request", async () => {
        await assert.rejects(
            coreDocumentText(CORE_URI, () => Promise.reject(new Error("server stopped"))),
            { message: "server stopped" },
        );
    });
});
