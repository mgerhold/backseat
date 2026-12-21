/**
 * The entry point of the Backseat extension: starts the Backseat language server
 * (`backseat lsp`) for Backseat files, restarts it on request or when its path changes, and
 * builds and runs the active Backseat file in a terminal.
 */

import { basename, dirname } from "node:path";

import * as vscode from "vscode";
import {
    type Executable,
    LanguageClient,
    type LanguageClientOptions,
    type ServerOptions,
    TransportKind,
} from "vscode-languageclient/node";

import { buildAndRunCommandLine, inDirectory, TERMINAL_NAME } from "./buildAndRun";
import {
    CONFIGURATION_SECTION,
    resolveServerPath,
    SERVER_PATH_KEY,
    SERVER_PATH_SETTING,
    serverCommand,
    serverPath,
    startFailureMessage,
} from "./server";

/** The language ID of Backseat files. */
const LANGUAGE_ID = "backseat";

/** The action of the error message that opens the setting. */
const OPEN_SETTINGS = "Open Settings";

/** The running language client, if the server was started successfully. */
let client: LanguageClient | undefined;

/**
 * The last queued start, stop or restart. Each operation waits for the previous one, so that
 * restarts triggered in quick succession never run concurrently.
 */
let pending: Promise<void> = Promise.resolve();

/** Queues an operation after the previously queued ones. */
function enqueue(operation: () => Promise<void>): Promise<void> {
    pending = pending.then(operation, operation);
    return pending;
}

/** Shows the start error with the configured path and an action that opens the setting. */
async function showStartError(path: string, reason: unknown): Promise<void> {
    const choice = await vscode.window.showErrorMessage(startFailureMessage(path, reason), OPEN_SETTINGS);
    if (choice === OPEN_SETTINGS) {
        await vscode.commands.executeCommand("workbench.action.openSettings", SERVER_PATH_SETTING);
    }
}

/**
 * Returns the configured path of the `backseat` executable, with a relative path resolved against
 * the workspace folder `workspaceFolder` (see {@link resolveServerPath}).
 */
function configuredServerPath(workspaceFolder: vscode.WorkspaceFolder | undefined): string {
    const configured = serverPath(vscode.workspace.getConfiguration(CONFIGURATION_SECTION).get(SERVER_PATH_KEY));
    return resolveServerPath(configured, workspaceFolder?.uri.fsPath);
}

/**
 * Starts the language server with the configured path. The extension starts one server for the
 * window, so a relative path is resolved against the first workspace folder.
 */
async function startClient(): Promise<void> {
    const path = configuredServerPath(vscode.workspace.workspaceFolders?.[0]);
    const { command, args } = serverCommand(path);
    const executable: Executable = { command, args: [...args], transport: TransportKind.stdio };
    const serverOptions: ServerOptions = { run: executable, debug: executable };
    const clientOptions: LanguageClientOptions = {
        documentSelector: [{ language: LANGUAGE_ID }],
    };
    const candidate = new LanguageClient(LANGUAGE_ID, "Backseat Language Server", serverOptions, clientOptions);
    try {
        await candidate.start();
        client = candidate;
    } catch (reason) {
        // The message is shown without waiting, so that a later restart is not blocked by it.
        void showStartError(path, reason);
        await candidate.dispose().catch(() => undefined);
    }
}

/** Stops the running language server, if there is one. */
async function stopClient(): Promise<void> {
    const running = client;
    client = undefined;
    if (running !== undefined) {
        await running.dispose().catch(() => undefined);
    }
}

/** Stops the running language server and starts it again with the current setting. */
function restartClient(): Promise<void> {
    return enqueue(async () => {
        await stopClient();
        await startClient();
    });
}

/**
 * Returns the document to build: the one whose editor title bar was clicked (its URI is the
 * argument `resource`), otherwise the document of the active editor.
 */
function documentToBuild(resource: unknown): vscode.TextDocument | undefined {
    if (resource instanceof vscode.Uri) {
        const uri = resource.toString();
        return vscode.workspace.textDocuments.find((document) => document.uri.toString() === uri);
    }
    return vscode.window.activeTextEditor?.document;
}

/**
 * Saves the active Backseat file and builds and runs it in the terminal "Backseat", whose
 * working directory is the file's folder.
 */
async function buildAndRun(resource?: unknown): Promise<void> {
    const document = documentToBuild(resource);
    if (document?.languageId !== LANGUAGE_ID) {
        void vscode.window.showInformationMessage("Build and Run needs an active Backseat (.bs) file.");
        return;
    }
    if (document.isUntitled || document.uri.scheme !== "file") {
        void vscode.window.showInformationMessage("Save the Backseat file to a folder before building and running it.");
        return;
    }
    // `save()` of a document without changes may report `false`, so only changed documents are saved.
    if (document.isDirty && !(await document.save())) {
        void vscode.window.showInformationMessage("The Backseat file could not be saved, so it was not built.");
        return;
    }
    const directory = dirname(document.uri.fsPath);
    const binary = configuredServerPath(vscode.workspace.getWorkspaceFolder(document.uri));
    const commandLine = buildAndRunCommandLine(binary, basename(document.uri.fsPath));
    const existing = vscode.window.terminals.find(
        (terminal) => terminal.name === TERMINAL_NAME && terminal.exitStatus === undefined,
    );
    const terminal = existing ?? vscode.window.createTerminal({ name: TERMINAL_NAME, cwd: directory });
    terminal.show();
    // A reused terminal may be in another folder, so it changes to the file's folder first.
    terminal.sendText(existing === undefined ? commandLine : inDirectory(directory, commandLine));
}

/** Activates the extension when a Backseat file is opened. */
export async function activate(context: vscode.ExtensionContext): Promise<void> {
    context.subscriptions.push(
        vscode.commands.registerCommand("backseat.restartServer", restartClient),
        vscode.commands.registerCommand("backseat.buildAndRun", buildAndRun),
        vscode.workspace.onDidChangeConfiguration((event) => {
            if (event.affectsConfiguration(SERVER_PATH_SETTING)) {
                void restartClient();
            }
        }),
    );
    await enqueue(startClient);
}

/** Stops the language server when the extension is deactivated. */
export function deactivate(): Promise<void> {
    return enqueue(stopClient);
}
