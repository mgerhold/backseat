/**
 * The entry point of the Backseat extension: starts the Backseat language server
 * (`backseat lsp`) for Backseat files, restarts it on request or when its path changes, shows the
 * read-only virtual document of the core library, and builds and runs the project of the active
 * Backseat file, or the file alone, in a terminal.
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
    buildAndRun as planBuildAndRun,
    type BuildAndRunHost,
    inDirectory,
    OPEN_SETTINGS,
    type OpenDocument,
    PROJECT_REQUEST,
    RESTART_SERVER,
    type RunPlan,
    ServerNotRunning,
    TERMINAL_NAME,
} from "./buildAndRun";
import { CORE_SCHEME, coreDocumentText, DOCUMENT_SELECTOR, LANGUAGE_ID } from "./coreDocument";
import {
    CONFIGURATION_SECTION,
    resolveServerPath,
    SERVER_PATH_KEY,
    SERVER_PATH_SETTING,
    serverCommand,
    serverPath,
    startFailureMessage,
} from "./server";

/** The running language client, if the server was started successfully. */
let client: LanguageClient | undefined;

/** The path with which the running language server was started. */
let clientPath = "";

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
        await openSettings();
    }
}

/** Opens the settings at `backseat.server.path`. */
async function openSettings(): Promise<void> {
    await vscode.commands.executeCommand("workbench.action.openSettings", SERVER_PATH_SETTING);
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
        documentSelector: [...DOCUMENT_SELECTOR],
    };
    const candidate = new LanguageClient(LANGUAGE_ID, "Backseat Language Server", serverOptions, clientOptions);
    try {
        await candidate.start();
        client = candidate;
        clientPath = path;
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

/** An open document as Build and Run sees it, with the VS Code document it stands for. */
interface BuildDocument extends OpenDocument {
    /** The VS Code document. */
    readonly document: vscode.TextDocument;
}

/** Returns what Build and Run needs to know about the VS Code document `document`. */
function buildDocument(document: vscode.TextDocument): BuildDocument {
    return {
        document,
        isBackseat: document.languageId === LANGUAGE_ID,
        isFile: !document.isUntitled && document.uri.scheme === "file",
        path: document.uri.fsPath,
        // Read when it is needed: the document may change while the server is asked.
        get isDirty() {
            return document.isDirty;
        },
    };
}

/**
 * Sends `backseat/project` for `document` to the language server, after the queued starts and
 * restarts. Rejects with {@link ServerNotRunning} if there is no running server; aborting
 * `signal` cancels the request.
 */
async function requestProject(document: vscode.TextDocument, signal: AbortSignal): Promise<unknown> {
    await pending.catch(() => undefined);
    const running = client;
    if (running?.isRunning() !== true) {
        throw new ServerNotRunning();
    }
    const cancellation = new vscode.CancellationTokenSource();
    const cancel = (): void => {
        cancellation.cancel();
    };
    signal.addEventListener("abort", cancel);
    try {
        const params = { textDocument: { uri: document.uri.toString() } };
        return await running.sendRequest(PROJECT_REQUEST, params, cancellation.token);
    } finally {
        signal.removeEventListener("abort", cancel);
        cancellation.dispose();
    }
}

/**
 * Provides the text of the read-only virtual document of `core` (`backseat-core:/core.bs`) from
 * the language server, after the queued starts and restarts (decision 0033 §13).
 */
const coreDocumentProvider: vscode.TextDocumentContentProvider = {
    async provideTextDocumentContent(uri: vscode.Uri, token: vscode.CancellationToken): Promise<string> {
        await pending.catch(() => undefined);
        const running = client;
        if (running?.isRunning() !== true) {
            throw new ServerNotRunning();
        }
        return coreDocumentText(uri.toString(), (method, params) => running.sendRequest(method, params, token));
    },
};

/**
 * Sends the plan's command line to the terminal "Backseat", which is opened in the plan's folder
 * or reused.
 */
function runInTerminal(plan: RunPlan): void {
    const existing = vscode.window.terminals.find(
        (terminal) => terminal.name === TERMINAL_NAME && terminal.exitStatus === undefined,
    );
    const terminal = existing ?? vscode.window.createTerminal({ name: TERMINAL_NAME, cwd: plan.directory });
    terminal.show();
    // A reused terminal may be in another folder, so it changes to the plan's folder first.
    terminal.sendText(existing === undefined ? plan.commandLine : inDirectory(plan.directory, plan.commandLine));
}

/**
 * Builds and runs the project of the active Backseat file, or the file alone, with `backseat run`
 * in the terminal "Backseat" (decision 0028 §15; the rules are those of `buildAndRun.ts`).
 */
async function buildAndRun(resource?: unknown): Promise<void> {
    const active = documentToBuild(resource);
    const host: BuildAndRunHost<BuildDocument> = {
        requestProject: (signal) =>
            active === undefined ? Promise.reject(new ServerNotRunning()) : requestProject(active, signal),
        openDocuments: () => vscode.workspace.textDocuments.map(buildDocument),
        save: (open) => open.document.save(),
        binary: active === undefined ? "" : configuredServerPath(vscode.workspace.getWorkspaceFolder(active.uri)),
        // Read after the answer: a restart while waiting may change it.
        get serverPath() {
            return clientPath;
        },
    };
    const outcome = await planBuildAndRun(active === undefined ? undefined : buildDocument(active), host);
    switch (outcome.kind) {
        case "run":
            runInTerminal(outcome.plan);
            return;
        case "information":
            void vscode.window.showInformationMessage(outcome.message);
            return;
        case "error": {
            const choice = await vscode.window.showErrorMessage(outcome.message, outcome.action);
            if (choice === RESTART_SERVER) {
                await restartClient();
            } else if (choice === OPEN_SETTINGS) {
                await openSettings();
            }
            return;
        }
    }
}

/** Activates the extension when a Backseat file is opened. */
export async function activate(context: vscode.ExtensionContext): Promise<void> {
    context.subscriptions.push(
        vscode.commands.registerCommand("backseat.restartServer", restartClient),
        vscode.commands.registerCommand("backseat.buildAndRun", buildAndRun),
        vscode.workspace.registerTextDocumentContentProvider(CORE_SCHEME, coreDocumentProvider),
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
