/** Unit tests of "Backseat: Build and Run": its command lines, folders, saving rule and errors. */

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { describe, it } from "node:test";

import {
    buildAndRun,
    type BuildAndRunHost,
    documentsToSave,
    fileRun,
    inDirectory,
    isBelow,
    NO_BACKSEAT_FILE,
    noAnswerMessage,
    NOT_A_FILE,
    NOT_SAVED,
    OPEN_SETTINGS,
    type OpenDocument,
    PROJECT_REQUEST,
    PROJECT_TIMEOUT_MS,
    projectDirectoryOfAnswer,
    projectRun,
    RESTART_SERVER,
    runCommandLine,
    ServerNotRunning,
    shellQuote,
    TERMINAL_NAME,
    tooOldMessage,
} from "../buildAndRun";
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

describe("runCommandLine", () => {
    it("runs a target with the default path", () => {
        assert.equal(runCommandLine(serverPath(""), "hi.bs"), "backseat run hi.bs");
    });

    it("uses a configured absolute path", () => {
        assert.equal(
            runCommandLine(serverPath(" /home/me/backseat/target/debug/backseat "), "/home/u/shapes_demo"),
            "/home/me/backseat/target/debug/backseat run /home/u/shapes_demo",
        );
    });

    it("quotes a configured path and a target with spaces", () => {
        assert.equal(
            runCommandLine("/home/me/my tools/backseat", "/home/me/my projects/demo"),
            "'/home/me/my tools/backseat' run '/home/me/my projects/demo'",
        );
    });
});

describe("projectRun", () => {
    it("runs the project directory in the project directory", () => {
        assert.deepEqual(projectRun("backseat", "/home/u/shapes_demo"), {
            directory: "/home/u/shapes_demo",
            commandLine: "backseat run /home/u/shapes_demo",
        });
    });

    it("quotes a project directory with a space and a single quote", () => {
        assert.deepEqual(projectRun("backseat", "/home/u/Joe's demo"), {
            directory: "/home/u/Joe's demo",
            commandLine: "backseat run '/home/u/Joe'\\''s demo'",
        });
    });
});

describe("fileRun", () => {
    it("runs the file name in the file's folder", () => {
        assert.deepEqual(fileRun("backseat", "/home/u/examples/hi.bs"), {
            directory: "/home/u/examples",
            commandLine: "backseat run hi.bs",
        });
    });

    it("quotes a file name with spaces or a single quote", () => {
        assert.equal(fileRun("backseat", "/x/my program.bs").commandLine, "backseat run 'my program.bs'");
        assert.equal(fileRun("backseat", "/x/it's.bs").commandLine, "backseat run 'it'\\''s.bs'");
    });

    it("keeps a file name that starts with a dash from being read as an option", () => {
        assert.equal(fileRun("backseat", "/x/-x.bs").commandLine, "backseat run ./-x.bs");
    });
});

describe("inDirectory", () => {
    it("changes to the quoted folder first", () => {
        assert.equal(
            inDirectory("/home/me/my programs", "backseat run hi.bs"),
            "cd '/home/me/my programs' && backseat run hi.bs",
        );
        assert.equal(inDirectory("/tmp/x", "true"), "cd /tmp/x && true");
    });
});

describe("projectDirectoryOfAnswer", () => {
    it("is null for a document in no project", () => {
        assert.equal(projectDirectoryOfAnswer(null), null);
    });

    it("is the path of the directory URI, whatever the name and the executable", () => {
        const answer = {
            directory: "file:///home/u/shapes_demo",
            name: "shapes_demo",
            executable: "file:///home/u/shapes_demo/build/shapes_demo",
        };
        assert.equal(projectDirectoryOfAnswer(answer), "/home/u/shapes_demo");
        assert.equal(projectDirectoryOfAnswer({ directory: "file:///p", name: null, executable: null }), "/p");
    });

    it("decodes the percent escapes of the server's URIs", () => {
        assert.equal(projectDirectoryOfAnswer({ directory: "file:///home/u/my%20demo%27s" }), "/home/u/my demo's");
    });

    it("is undefined for any other answer", () => {
        for (const answer of [undefined, 1, "file:///p", {}, { directory: 1 }, { directory: "untitled:x" }, { directory: "/p" }]) {
            assert.equal(projectDirectoryOfAnswer(answer), undefined, JSON.stringify(answer));
        }
    });
});

describe("isBelow", () => {
    it("holds for files in the folder and in its subfolders", () => {
        assert.ok(isBelow("/p", "/p/project.bs"));
        assert.ok(isBelow("/p", "/p/src/main.bs"));
        assert.ok(isBelow("/p", "/p/tests/deep/a.bs"));
        assert.ok(isBelow("/p", "/p/..a.bs"));
    });

    it("does not hold for the folder itself, its parents, or folders that share its prefix", () => {
        assert.ok(!isBelow("/p", "/p"));
        assert.ok(!isBelow("/p/src", "/p/project.bs"));
        assert.ok(!isBelow("/p", "/project.bs"));
        assert.ok(!isBelow("/p", "/p2/src/main.bs"));
    });
});

/** A document for the tests; `name` identifies it in the assertions. */
interface TestDocument extends OpenDocument {
    /** The name of the document in the assertions. */
    readonly name: string;
}

/** Returns a Backseat file at `path`, modified if `isDirty`. */
function file(path: string, isDirty: boolean, overrides: Partial<TestDocument> = {}): TestDocument {
    return { name: path, isBackseat: true, isFile: true, path, isDirty, ...overrides };
}

describe("documentsToSave", () => {
    it("are the modified Backseat files below the project directory", () => {
        const documents = [
            file("/p/project.bs", true),
            file("/p/src/main.bs", true),
            file("/p/src/shapes.bs", false),
            file("/p/tests/scratch.bs", true),
            file("/p/inner/src/a.bs", true),
            file("/p/notes.txt", true, { isBackseat: false }),
            file("/p/src/untitled.bs", true, { isFile: false }),
            file("/q/src/main.bs", true),
            file("/p2/src/main.bs", true),
        ];
        assert.deepEqual(
            documentsToSave(documents, "/p").map((document) => document.name),
            ["/p/project.bs", "/p/src/main.bs", "/p/tests/scratch.bs", "/p/inner/src/a.bs"],
        );
    });
});

describe("messages", () => {
    it("say that the backseat is too old and name its path", () => {
        assert.equal(
            tooOldMessage("/opt/backseat"),
            "This `backseat` (/opt/backseat) is too old for Build and Run; it needs `backseat run`",
        );
    });

    it("say why the server cannot tell the project and that nothing was run", () => {
        assert.equal(
            noAnswerMessage({ kind: "notRunning" }),
            "The Backseat language server is not running, so Build and Run cannot find the project of the file. Nothing was run.",
        );
        assert.equal(
            noAnswerMessage({ kind: "timeout" }),
            "The Backseat language server did not answer within 5 seconds, so Build and Run cannot find the project of the file. Nothing was run.",
        );
        assert.equal(
            noAnswerMessage({ kind: "failed", reason: "boom" }),
            "The Backseat language server could not answer (boom), so Build and Run cannot find the project of the file. Nothing was run.",
        );
    });

    it("wait five seconds for the server and name the request and the terminal", () => {
        assert.equal(PROJECT_TIMEOUT_MS, 5000);
        assert.equal(PROJECT_REQUEST, "backseat/project");
        assert.equal(TERMINAL_NAME, "Backseat");
    });
});

/** A host for the tests that records the documents it saves and the requests it receives. */
class TestHost implements BuildAndRunHost<TestDocument> {
    /** The names of the saved documents, in order. */
    readonly saved: string[] = [];
    /** The signals of the requests, in order. */
    readonly signals: AbortSignal[] = [];
    /** The path of the `backseat` executable for Build and Run. */
    readonly binary = "/opt/my tools/backseat";
    /** The path with which the server was started. */
    readonly serverPath = "/opt/old/backseat";

    /**
     * Creates a host whose request is answered by `answer`, with the open documents `documents`;
     * saving the documents named in `unsavable` fails.
     */
    constructor(
        private readonly answer: () => Promise<unknown>,
        private readonly documents: readonly TestDocument[] = [],
        private readonly unsavable: readonly string[] = [],
    ) {}

    /** Records the signal and answers with {@link answer}. */
    requestProject(signal: AbortSignal): Promise<unknown> {
        this.signals.push(signal);
        return this.answer();
    }

    /** Returns the open documents. */
    openDocuments(): readonly TestDocument[] {
        return this.documents;
    }

    /** Records the document and reports whether it could be saved. */
    save(document: TestDocument): Promise<boolean> {
        this.saved.push(document.name);
        return Promise.resolve(!this.unsavable.includes(document.name));
    }
}

/** The answer of the server for a module of the project `shapes_demo` (decision 0028, Examples). */
const SHAPES_DEMO = {
    directory: "file:///home/u/shapes_demo",
    name: "shapes_demo",
    executable: "file:///home/u/shapes_demo/build/shapes_demo",
};

/** An error as the language client rejects a request with, with a JSON-RPC error code. */
function responseError(code: number, message: string): Error {
    return Object.assign(new Error(message), { code });
}

describe("buildAndRun", () => {
    it("saves the modified Backseat documents of the project and runs the project directory", async () => {
        const active = file("/home/u/shapes_demo/src/shapes.bs", true);
        const documents = [
            active,
            file("/home/u/shapes_demo/src/main.bs", false),
            file("/home/u/shapes_demo/project.bs", true),
            file("/home/u/examples/hi.bs", true),
        ];
        const host = new TestHost(() => Promise.resolve(SHAPES_DEMO), documents);
        assert.deepEqual(await buildAndRun(active, host), {
            kind: "run",
            plan: { directory: "/home/u/shapes_demo", commandLine: "'/opt/my tools/backseat' run /home/u/shapes_demo" },
        });
        assert.deepEqual(host.saved, ["/home/u/shapes_demo/src/shapes.bs", "/home/u/shapes_demo/project.bs"]);
    });

    it("runs a project without a valid declaration all the same", async () => {
        const active = file("/p/src/main.bs", false);
        const host = new TestHost(() => Promise.resolve({ directory: "file:///p", name: null, executable: null }), [active]);
        assert.deepEqual(await buildAndRun(active, host), {
            kind: "run",
            plan: { directory: "/p", commandLine: "'/opt/my tools/backseat' run /p" },
        });
        assert.deepEqual(host.saved, []);
    });

    it("saves only the active file and runs it alone in its folder for no project", async () => {
        const active = file("/home/u/examples/hi.bs", true);
        const host = new TestHost(() => Promise.resolve(null), [active, file("/home/u/examples/other.bs", true)]);
        assert.deepEqual(await buildAndRun(active, host), {
            kind: "run",
            plan: { directory: "/home/u/examples", commandLine: "'/opt/my tools/backseat' run hi.bs" },
        });
        assert.deepEqual(host.saved, ["/home/u/examples/hi.bs"]);
    });

    it("does not save an unmodified single file", async () => {
        const active = file("/x/hi.bs", false);
        const host = new TestHost(() => Promise.resolve(null), [active]);
        assert.equal((await buildAndRun(active, host)).kind, "run");
        assert.deepEqual(host.saved, []);
    });

    it("runs nothing when a document cannot be saved", async () => {
        const active = file("/p/src/main.bs", true);
        const other = file("/p/src/other.bs", true);
        const host = new TestHost(() => Promise.resolve({ directory: "file:///p" }), [active, other], [active.name]);
        assert.deepEqual(await buildAndRun(active, host), { kind: "information", message: NOT_SAVED });
        assert.deepEqual(host.saved, [active.name]);
        const single = new TestHost(() => Promise.resolve(null), [active], [active.name]);
        assert.deepEqual(await buildAndRun(active, single), { kind: "information", message: NOT_SAVED });
    });

    it("needs an active Backseat file on disk and asks nothing otherwise", async () => {
        const host = new TestHost(() => Promise.resolve(null));
        assert.deepEqual(await buildAndRun(undefined, host), { kind: "information", message: NO_BACKSEAT_FILE });
        assert.deepEqual(await buildAndRun(file("/x/a.txt", true, { isBackseat: false }), host), {
            kind: "information",
            message: NO_BACKSEAT_FILE,
        });
        assert.deepEqual(await buildAndRun(file("Untitled-1", true, { isFile: false }), host), {
            kind: "information",
            message: NOT_A_FILE,
        });
        assert.deepEqual(host.signals, []);
        assert.deepEqual(host.saved, []);
    });

    it("offers a restart and runs nothing when the server is not running", async () => {
        const active = file("/p/src/main.bs", true);
        for (const reason of [new ServerNotRunning(), responseError(-32096, "Client is not running")]) {
            const host = new TestHost(() => Promise.reject(reason), [active]);
            assert.deepEqual(await buildAndRun(active, host), {
                kind: "error",
                message: noAnswerMessage({ kind: "notRunning" }),
                action: RESTART_SERVER,
            });
            assert.deepEqual(host.saved, []);
        }
    });

    it("offers a restart, cancels the request and runs nothing when the server does not answer in time", async () => {
        const active = file("/p/src/main.bs", true);
        const host = new TestHost(() => new Promise(() => undefined), [active]);
        assert.deepEqual(await buildAndRun(active, host, 10), {
            kind: "error",
            message: noAnswerMessage({ kind: "timeout" }),
            action: RESTART_SERVER,
        });
        assert.equal(host.signals.length, 1);
        assert.ok(host.signals[0].aborted);
        assert.deepEqual(host.saved, []);
    });

    it("does not cancel a request that is answered in time", async () => {
        const active = file("/x/hi.bs", false);
        const host = new TestHost(() => Promise.resolve(null), [active]);
        await buildAndRun(active, host);
        assert.ok(!host.signals[0].aborted);
    });

    it("offers a restart and runs nothing when the request fails or the answer is not understood", async () => {
        const active = file("/p/src/main.bs", true);
        const failed = new TestHost(() => Promise.reject(responseError(-32603, "internal error")), [active]);
        assert.deepEqual(await buildAndRun(active, failed), {
            kind: "error",
            message: noAnswerMessage({ kind: "failed", reason: "internal error" }),
            action: RESTART_SERVER,
        });
        const odd = new TestHost(() => Promise.resolve({ directory: 3 }), [active]);
        assert.deepEqual(await buildAndRun(active, odd), {
            kind: "error",
            message: noAnswerMessage({ kind: "failed", reason: 'unexpected answer to backseat/project: {"directory":3}' }),
            action: RESTART_SERVER,
        });
        assert.deepEqual([...failed.saved, ...odd.saved], []);
    });

    it("says that a backseat without the request is too old, offers the settings and runs nothing", async () => {
        const active = file("/p/src/main.bs", true);
        const host = new TestHost(() => Promise.reject(responseError(-32601, "unknown request")), [active]);
        assert.deepEqual(await buildAndRun(active, host), {
            kind: "error",
            message: tooOldMessage("/opt/old/backseat"),
            action: OPEN_SETTINGS,
        });
        assert.deepEqual(host.saved, []);
    });
});
