/**
 * The parts of the command "Backseat: Build and Run" that do not need VS Code (decision 0028
 * §15): the shell command line `<backseat> run <path>`, the folder it runs in, the documents
 * saved before it, the answer of the language server's request `backseat/project` and the error
 * messages when the server cannot answer it. This module does not import `vscode`, so Node's
 * test runner can test it; the extension passes the VS Code side in as a {@link BuildAndRunHost}.
 *
 * The command line is meant for a POSIX shell (decision 0018 targets x86-64 Linux only).
 */

import * as path from "node:path";
import { fileURLToPath } from "node:url";

/** The name of the terminal in which the command runs. */
export const TERMINAL_NAME = "Backseat";

/** The request that asks the language server for the project of a document (decision 0028 §12). */
export const PROJECT_REQUEST = "backseat/project";

/** How long Build and Run waits for the answer to {@link PROJECT_REQUEST}, in milliseconds. */
export const PROJECT_TIMEOUT_MS = 5000;

/** The action of the error message that restarts the language server. */
export const RESTART_SERVER = "Restart Language Server";

/** The action of the error message that opens the setting `backseat.server.path`. */
export const OPEN_SETTINGS = "Open Settings";

/** The JSON-RPC error code of a request that the server does not know. */
const METHOD_NOT_FOUND = -32601;

/** The error code with which the language client rejects a request while it is not running. */
const CONNECTION_INACTIVE = -32096;

/** Words made only of these characters need no quoting in a POSIX shell. */
const SAFE_WORD = /^[A-Za-z0-9_./,:=+@%-]+$/;

/**
 * Quotes a word for a POSIX shell. Words that contain only safe characters stay as they are;
 * all others are put in single quotes, in which a single quote is written as `'\''`.
 */
export function shellQuote(word: string): string {
    if (SAFE_WORD.test(word)) {
        return word;
    }
    return `'${word.replaceAll("'", "'\\''")}'`;
}

/**
 * Returns the argument for a file in the working directory. A name that starts with `-` gets the
 * prefix `./`, so that it is not taken for an option.
 */
function fileArgument(fileName: string): string {
    return fileName.startsWith("-") ? `./${fileName}` : fileName;
}

/**
 * Returns the command line `<binary> run <target>` that builds and runs the file or the project
 * directory `target` with the executable `binary`. Each word is quoted for a POSIX shell.
 */
export function runCommandLine(binary: string, target: string): string {
    return `${shellQuote(binary)} run ${shellQuote(target)}`;
}

/**
 * Returns the command line that first changes to the folder `directory` and then runs
 * `commandLine`. It is sent to a reused terminal, whose working directory may have changed.
 */
export function inDirectory(directory: string, commandLine: string): string {
    return `cd ${shellQuote(directory)} && ${commandLine}`;
}

/** What Build and Run sends to the terminal: a command line and the folder it runs in. */
export interface RunPlan {
    /** The absolute path of the folder in which the command line runs. */
    readonly directory: string;
    /** The command line, quoted for a POSIX shell. */
    readonly commandLine: string;
}

/**
 * Returns the plan for the project in the folder `projectDirectory` (an absolute path):
 * `<binary> run <project directory>`, run in the project directory.
 */
export function projectRun(binary: string, projectDirectory: string): RunPlan {
    return { directory: projectDirectory, commandLine: runCommandLine(binary, projectDirectory) };
}

/**
 * Returns the plan for the single file `filePath` (an absolute path): `<binary> run <file name>`,
 * run in the file's folder.
 */
export function fileRun(binary: string, filePath: string): RunPlan {
    return {
        directory: path.posix.dirname(filePath),
        commandLine: runCommandLine(binary, fileArgument(path.posix.basename(filePath))),
    };
}

/**
 * Reads the answer to {@link PROJECT_REQUEST}: `null` for a document in no project, otherwise
 * the absolute path of the project directory, taken from the `file:` URI in `directory`. The
 * fields `name` and `executable` are not used: `backseat run` finds both itself and reports a
 * project without a valid declaration. Any other answer is `undefined`.
 */
export function projectDirectoryOfAnswer(answer: unknown): string | null | undefined {
    if (answer === null) {
        return null;
    }
    if (typeof answer !== "object" || !("directory" in answer) || typeof answer.directory !== "string") {
        return undefined;
    }
    try {
        return fileURLToPath(answer.directory);
    } catch {
        return undefined;
    }
}

/**
 * Returns whether the file `filePath` lies below the folder `directory`, in it or in one of its
 * subfolders. Both are absolute paths.
 */
export function isBelow(directory: string, filePath: string): boolean {
    const relative = path.posix.relative(directory, filePath);
    return relative !== "" && relative !== ".." && !relative.startsWith("../") && !path.posix.isAbsolute(relative);
}

/** What Build and Run needs to know about an open document. */
export interface OpenDocument {
    /** Whether the document's language is Backseat. */
    readonly isBackseat: boolean;
    /** Whether the document is a saved file on disk (a `file:` URI that is not untitled). */
    readonly isFile: boolean;
    /** The absolute path of the file; only meaningful if {@link isFile} is true. */
    readonly path: string;
    /** Whether the document has changes that are not saved. */
    readonly isDirty: boolean;
}

/**
 * Returns the documents of `documents` that are saved before the project in `projectDirectory`
 * is built: every modified Backseat file below the project directory, since `backseat run`
 * reads the files from disk.
 */
export function documentsToSave<D extends OpenDocument>(documents: readonly D[], projectDirectory: string): D[] {
    return documents.filter(
        (document) =>
            document.isBackseat && document.isFile && document.isDirty && isBelow(projectDirectory, document.path),
    );
}

/** Thrown by {@link BuildAndRunHost.requestProject} when the language server is not running. */
export class ServerNotRunning extends Error {
    /** Creates the error. */
    constructor() {
        super("the language server is not running");
        this.name = "ServerNotRunning";
    }
}

/** Returns the error message shown when the server answers that it does not know the request. */
export function tooOldMessage(serverPath: string): string {
    return `This \`backseat\` (${serverPath}) is too old for Build and Run; it needs \`backseat run\``;
}

/** Why the language server could not tell the project of the document. */
export type NoAnswer =
    | { readonly kind: "notRunning" }
    | { readonly kind: "timeout" }
    | { readonly kind: "failed"; readonly reason: string };

/** Returns the error message shown when the language server cannot tell the project. */
export function noAnswerMessage(cause: NoAnswer): string {
    const consequence = "so Build and Run cannot find the project of the file. Nothing was run.";
    const seconds = String(PROJECT_TIMEOUT_MS / 1000);
    switch (cause.kind) {
        case "notRunning":
            return `The Backseat language server is not running, ${consequence}`;
        case "timeout":
            return `The Backseat language server did not answer within ${seconds} seconds, ${consequence}`;
        case "failed":
            return `The Backseat language server could not answer (${cause.reason}), ${consequence}`;
    }
}

/** The message shown when no Backseat file is active. */
export const NO_BACKSEAT_FILE = "Build and Run needs an active Backseat (.bs) file.";

/** The message shown when the active Backseat file was never saved to a folder. */
export const NOT_A_FILE = "Save the Backseat file to a folder before building and running it.";

/** The message shown when a document could not be saved. */
export const NOT_SAVED = "The Backseat file could not be saved, so it was not built.";

/** The VS Code side of Build and Run. */
export interface BuildAndRunHost<D extends OpenDocument> {
    /**
     * Sends {@link PROJECT_REQUEST} for the active document and returns the answer. Rejects with
     * {@link ServerNotRunning} when there is no running server, or with the error of the request.
     * `signal` is aborted when Build and Run stops waiting; the request is then canceled.
     */
    requestProject(signal: AbortSignal): Promise<unknown>;
    /** Returns the open documents. */
    openDocuments(): readonly D[];
    /** Saves the document; resolves to whether it was saved. */
    save(document: D): PromiseLike<boolean>;
    /** The resolved path of the `backseat` executable for the active document. */
    readonly binary: string;
    /** The path with which the language server was started, named in {@link tooOldMessage}. */
    readonly serverPath: string;
}

/** The result of Build and Run, which the extension shows or sends to the terminal. */
export type Outcome =
    | { readonly kind: "run"; readonly plan: RunPlan }
    | { readonly kind: "information"; readonly message: string }
    | {
          readonly kind: "error";
          readonly message: string;
          readonly action: typeof RESTART_SERVER | typeof OPEN_SETTINGS;
      };

/** The result of waiting for the project: the answer, or why there is none. */
type ProjectAnswer = { readonly kind: "answer"; readonly value: unknown } | { readonly kind: "tooOld" } | NoAnswer;

/** Returns whether `reason` is an error with the JSON-RPC error code `code`. */
function hasCode(reason: unknown, code: number): boolean {
    return typeof reason === "object" && reason !== null && "code" in reason && reason.code === code;
}

/** Returns a readable description of the reason why a request failed. */
function describeReason(reason: unknown): string {
    return reason instanceof Error ? reason.message : String(reason);
}

/**
 * Asks the host for the project and waits at most `timeoutMs` milliseconds for the answer. On
 * timeout the request is canceled through the signal.
 */
async function askForProject<D extends OpenDocument>(
    host: BuildAndRunHost<D>,
    timeoutMs: number,
): Promise<ProjectAnswer> {
    const controller = new AbortController();
    let timer: NodeJS.Timeout | undefined;
    const timeout = new Promise<ProjectAnswer>((resolve) => {
        timer = setTimeout(() => {
            controller.abort();
            resolve({ kind: "timeout" });
        }, timeoutMs);
    });
    const answer = host.requestProject(controller.signal).then(
        (value): ProjectAnswer => ({ kind: "answer", value }),
        (reason: unknown): ProjectAnswer => {
            if (reason instanceof ServerNotRunning || hasCode(reason, CONNECTION_INACTIVE)) {
                return { kind: "notRunning" };
            }
            if (hasCode(reason, METHOD_NOT_FOUND)) {
                return { kind: "tooOld" };
            }
            return { kind: "failed", reason: describeReason(reason) };
        },
    );
    try {
        return await Promise.race([answer, timeout]);
    } finally {
        clearTimeout(timer);
    }
}

/**
 * Runs the command "Backseat: Build and Run" for the active document `document` (decision 0028
 * §15): asks the server for its project, saves the documents that `backseat run` reads, and
 * returns what to send to the terminal, or the message to show instead.
 *
 * - For a project: every modified Backseat document below the project directory is saved, and
 *   `<binary> run <project directory>` runs in the project directory.
 * - For no project (`null`): the active file is saved, and `<binary> run <file name>` runs in
 *   its folder.
 * - If the server is not running, does not answer within `timeoutMs`, or fails, an error with
 *   the action "Restart Language Server"; if it does not know the request, the error that the
 *   `backseat` is too old, with the action "Open Settings". Nothing is saved or run then.
 */
export async function buildAndRun<D extends OpenDocument>(
    document: D | undefined,
    host: BuildAndRunHost<D>,
    timeoutMs: number = PROJECT_TIMEOUT_MS,
): Promise<Outcome> {
    if (document?.isBackseat !== true) {
        return { kind: "information", message: NO_BACKSEAT_FILE };
    }
    if (!document.isFile) {
        return { kind: "information", message: NOT_A_FILE };
    }
    const answer = await askForProject(host, timeoutMs);
    if (answer.kind === "tooOld") {
        return { kind: "error", message: tooOldMessage(host.serverPath), action: OPEN_SETTINGS };
    }
    if (answer.kind !== "answer") {
        return { kind: "error", message: noAnswerMessage(answer), action: RESTART_SERVER };
    }
    const projectDirectory = projectDirectoryOfAnswer(answer.value);
    if (projectDirectory === undefined) {
        const reason = `unexpected answer to ${PROJECT_REQUEST}: ${JSON.stringify(answer.value)}`;
        return { kind: "error", message: noAnswerMessage({ kind: "failed", reason }), action: RESTART_SERVER };
    }
    const toSave =
        projectDirectory === null
            ? [document].filter((open) => open.isDirty)
            : documentsToSave(host.openDocuments(), projectDirectory);
    for (const open of toSave) {
        // `save()` of a document without changes may report `false`, so only changed documents are saved.
        if (!(await host.save(open))) {
            return { kind: "information", message: NOT_SAVED };
        }
    }
    const plan =
        projectDirectory === null ? fileRun(host.binary, document.path) : projectRun(host.binary, projectDirectory);
    return { kind: "run", plan };
}
