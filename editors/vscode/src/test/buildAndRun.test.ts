/** Unit tests of the command line of "Backseat: Build and Run". */

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { describe, it } from "node:test";

import { buildAndRunCommandLine, executableName, inDirectory, shellQuote, TERMINAL_NAME } from "../buildAndRun";
import { serverPath } from "../server";

describe("shellQuote", () => {
    it("leaves words of safe characters as they are", () => {
        assert.equal(shellQuote("backseat"), "backseat");
        assert.equal(shellQuote("/opt/backseat-0.1/bin/backseat"), "/opt/backseat-0.1/bin/backseat");
        assert.equal(shellQuote("./hi"), "./hi");
    });

    it("puts words with spaces or shell characters in single quotes", () => {
        assert.equal(shellQuote("my program.bs"), "'my program.bs'");
        assert.equal(shellQuote("a$b`c\"d\\e;f&g|h*i"), "'a$b`c\"d\\e;f&g|h*i'");
        assert.equal(shellQuote("~/backseat"), "'~/backseat'");
    });

    it("writes a single quote as '\\''", () => {
        assert.equal(shellQuote("it's.bs"), "'it'\\''s.bs'");
    });

    it("quotes the empty word", () => {
        assert.equal(shellQuote(""), "''");
    });

    it("gives the shell back the original word", () => {
        const words = ["hi.bs", "my program.bs", "it's.bs", "a$b`c\"d\\e;f&g|h*i", "~/x", " lead", "", "-x"];
        for (const word of words) {
            const echoed = execFileSync("sh", ["-c", `printf '%s' ${shellQuote(word)}`], { encoding: "utf8" });
            assert.equal(echoed, word);
        }
    });
});

describe("executableName", () => {
    it("removes the extension", () => {
        assert.equal(executableName("hi.bs"), "hi");
        assert.equal(executableName("my program.bs"), "my program");
        assert.equal(executableName("v1.2.bs"), "v1.2");
    });
});

describe("buildAndRunCommandLine", () => {
    it("builds and runs a file with the default path", () => {
        assert.equal(buildAndRunCommandLine(serverPath(""), "hi.bs"), "backseat build hi.bs && ./hi");
    });

    it("uses a configured absolute path", () => {
        assert.equal(
            buildAndRunCommandLine(serverPath(" /home/me/backseat/target/debug/backseat "), "hi.bs"),
            "/home/me/backseat/target/debug/backseat build hi.bs && ./hi",
        );
    });

    it("quotes a configured path with spaces", () => {
        assert.equal(
            buildAndRunCommandLine("/home/me/my tools/backseat", "hi.bs"),
            "'/home/me/my tools/backseat' build hi.bs && ./hi",
        );
    });

    it("quotes a file name with spaces and the executable", () => {
        assert.equal(
            buildAndRunCommandLine("backseat", "my program.bs"),
            "backseat build 'my program.bs' && './my program'",
        );
    });

    it("quotes a file name with a single quote", () => {
        assert.equal(buildAndRunCommandLine("backseat", "it's.bs"), "backseat build 'it'\\''s.bs' && './it'\\''s'");
    });

    it("keeps a file name that starts with a dash from being read as an option", () => {
        assert.equal(buildAndRunCommandLine("backseat", "-x.bs"), "backseat build ./-x.bs && ./-x");
    });
});

describe("inDirectory", () => {
    it("changes to the quoted folder first", () => {
        assert.equal(
            inDirectory("/home/me/my programs", "backseat build hi.bs && ./hi"),
            "cd '/home/me/my programs' && backseat build hi.bs && ./hi",
        );
        assert.equal(inDirectory("/tmp/x", "true"), "cd /tmp/x && true");
    });
});

describe("TERMINAL_NAME", () => {
    it("is Backseat", () => {
        assert.equal(TERMINAL_NAME, "Backseat");
    });
});
