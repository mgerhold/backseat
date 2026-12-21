/** Unit tests of the parts of starting the language server that do not need VS Code. */

import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { DEFAULT_SERVER_PATH, SERVER_PATH_SETTING, serverCommand, serverPath, startFailureMessage } from "../server";

describe("serverPath", () => {
    it("uses a configured path as it is", () => {
        assert.equal(serverPath("/opt/backseat/bin/backseat"), "/opt/backseat/bin/backseat");
        assert.equal(serverPath("target/debug/backseat"), "target/debug/backseat");
    });

    it("removes surrounding whitespace", () => {
        assert.equal(serverPath("  /usr/bin/backseat\n"), "/usr/bin/backseat");
    });

    it("falls back to backseat on the PATH for a blank value", () => {
        assert.equal(DEFAULT_SERVER_PATH, "backseat");
        assert.equal(serverPath(""), "backseat");
        assert.equal(serverPath("   "), "backseat");
    });

    it("falls back to backseat on the PATH for a missing or non-string value", () => {
        assert.equal(serverPath(undefined), "backseat");
        assert.equal(serverPath(null), "backseat");
        assert.equal(serverPath(42), "backseat");
    });
});

describe("serverCommand", () => {
    it("starts the lsp subcommand of the configured executable", () => {
        assert.deepEqual(serverCommand("/opt/backseat"), { command: "/opt/backseat", args: ["lsp"] });
    });

    it("keeps spaces in the path inside the command", () => {
        assert.deepEqual(serverCommand("/home/me/my tools/backseat"), {
            command: "/home/me/my tools/backseat",
            args: ["lsp"],
        });
    });
});

describe("startFailureMessage", () => {
    it("names the configured path, the reason and the setting", () => {
        const message = startFailureMessage("/missing/backseat", new Error("spawn /missing/backseat ENOENT"));
        assert.equal(
            message,
            'The Backseat language server could not be started with "/missing/backseat" (spawn /missing/backseat ENOENT). Set backseat.server.path to the path of the backseat executable.',
        );
        assert.ok(message.includes(SERVER_PATH_SETTING));
    });

    it("accepts a string as the reason", () => {
        assert.equal(
            startFailureMessage("backseat", "Launching server using command backseat failed."),
            'The Backseat language server could not be started with "backseat" (Launching server using command backseat failed.). Set backseat.server.path to the path of the backseat executable.',
        );
    });

    it("leaves out an empty reason", () => {
        assert.equal(
            startFailureMessage("backseat", ""),
            'The Backseat language server could not be started with "backseat". Set backseat.server.path to the path of the backseat executable.',
        );
    });

    it("describes other values as text", () => {
        assert.ok(startFailureMessage("backseat", 127).includes("(127)"));
    });
});
