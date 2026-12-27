/**
 * The parts of starting the Backseat language server that do not need VS Code: reading the
 * setting `backseat.server.path`, resolving a relative path against a workspace folder, the
 * command line of the server and the error message when it cannot be started. This module does
 * not import `vscode`, so Node's test runner can test it.
 */

import * as path from "node:path";

/** The section of the extension's settings. */
export const CONFIGURATION_SECTION = "backseat";

/** The key of the server path within {@link CONFIGURATION_SECTION}. */
export const SERVER_PATH_KEY = "server.path";

/** The full name of the setting with the path of the `backseat` executable. */
export const SERVER_PATH_SETTING = `${CONFIGURATION_SECTION}.${SERVER_PATH_KEY}`;

/** The executable used when the setting is empty: `backseat`, looked up on the `PATH`. */
export const DEFAULT_SERVER_PATH = "backseat";

/** A command line that starts the language server. */
export interface ServerCommand {
    /** The executable: a path, or a name looked up on the `PATH`. */
    readonly command: string;
    /** The arguments; the language client appends `--stdio`, which the server ignores. */
    readonly args: readonly string[];
}

/**
 * Returns the executable to start for a value of the setting. A missing, non-string or blank
 * value falls back to {@link DEFAULT_SERVER_PATH}; other values are used without the surrounding
 * whitespace.
 */
export function serverPath(configured: unknown): string {
    if (typeof configured !== "string") {
        return DEFAULT_SERVER_PATH;
    }
    const path = configured.trim();
    return path === "" ? DEFAULT_SERVER_PATH : path;
}

/**
 * Resolves the executable `executable` (a value returned by {@link serverPath}) against the
 * workspace folder `workspaceFolder`, so that the language server and "Build and Run" find the
 * same file:
 *
 * - an absolute path is used as it is;
 * - a name without a slash, such as the default `backseat`, stays as it is and is looked up on
 *   the `PATH`;
 * - any other path, such as `target/debug/backseat`, is relative to the workspace folder. Without
 *   a workspace folder it stays as it is.
 */
export function resolveServerPath(executable: string, workspaceFolder: string | undefined): string {
    if (path.posix.isAbsolute(executable) || !executable.includes("/") || workspaceFolder === undefined) {
        return executable;
    }
    return path.posix.join(workspaceFolder, executable);
}

/** Returns the command line `<path> lsp` that starts the language server. */
export function serverCommand(path: string): ServerCommand {
    return { command: path, args: ["lsp"] };
}

/** Returns a readable description of the reason why a start failed. */
function describeReason(reason: unknown): string {
    if (reason instanceof Error) {
        return reason.message;
    }
    if (typeof reason === "string") {
        return reason;
    }
    return String(reason);
}

/**
 * Returns whether the reason of a failed start says that the executable does not exist. Node
 * reports this as an error with the code `ENOENT`; the language client passes it on either as
 * that error or as a text that contains `ENOENT`.
 */
function isNotFound(reason: unknown): boolean {
    if (reason instanceof Error && "code" in reason && reason.code === "ENOENT") {
        return true;
    }
    return /\bENOENT\b/.test(describeReason(reason));
}

/**
 * Returns the error message shown when the language server cannot be started with the
 * configured path. If the executable does not exist, the message says so: a name without a
 * slash was not found on the `PATH`, any other path does not exist. Otherwise it names the
 * reason.
 */
export function startFailureMessage(path: string, reason: unknown): string {
    if (isNotFound(reason)) {
        const where = path.includes("/") ? "" : " on the PATH";
        return `The backseat executable "${path}" was not found${where}, so the Backseat language server could not be started. Install backseat, or set ${SERVER_PATH_SETTING} to the path of the backseat executable.`;
    }
    const description = describeReason(reason).trim();
    const details = description === "" ? "" : ` (${description})`;
    return `The Backseat language server could not be started with "${path}"${details}. Set ${SERVER_PATH_SETTING} to the path of the backseat executable.`;
}
