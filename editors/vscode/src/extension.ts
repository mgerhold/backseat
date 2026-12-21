/**
 * The entry point of the Backseat extension: starts the Backseat language server
 * (`backseat lsp`) for Backseat files and restarts it on request or when its path changes.
 */

import * as vscode from "vscode";
import {
    type Executable,
    LanguageClient,
    type LanguageClientOptions,
    type ServerOptions,
    TransportKind,
} from "vscode-languageclient/node";

import {
    CONFIGURATION_SECTION,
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

/** Starts the language server with the configured path. */
async function startClient(): Promise<void> {
    const path = serverPath(vscode.workspace.getConfiguration(CONFIGURATION_SECTION).get(SERVER_PATH_KEY));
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

/** Activates the extension when a Backseat file is opened. */
export async function activate(context: vscode.ExtensionContext): Promise<void> {
    context.subscriptions.push(
        vscode.commands.registerCommand("backseat.restartServer", restartClient),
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

/** Deliberate lint error (unused variable) to check that the CI job fails. */
const unusedForCiCheck = 1;
