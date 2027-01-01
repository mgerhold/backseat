/**
 * The read-only virtual document of the core library (decision 0033, §13): `core` is embedded in
 * the compiler, so locations inside it (go-to-definition, the related information of diagnostics)
 * carry the URI `backseat-core:/core.bs`. The extension shows such a document with a text-document
 * content provider for the scheme `backseat-core`, which asks the language server for the text
 * with the request `backseat/coreDocument`; a document from a content provider is read-only. The
 * language client's document selector includes the scheme, so that the server answers the
 * syntax services for the document, such as its document symbols.
 *
 * This module holds the parts that do not need VS Code, so that they can be tested in Node.
 */

/** The language ID of Backseat files. */
export const LANGUAGE_ID = "backseat";

/** The URI scheme of the virtual document of `core`. */
export const CORE_SCHEME = "backseat-core";

/** The request with which the language server serves the text of a virtual document of `core`. */
export const CORE_DOCUMENT_REQUEST = "backseat/coreDocument";

/** A document filter of the language client: by language, or by URI scheme. */
export type DocumentFilter = { readonly language: string } | { readonly scheme: string };

/**
 * The document selector of the language client: Backseat files in any scheme, and the virtual
 * document of `core`, whose scheme is named explicitly.
 */
export const DOCUMENT_SELECTOR: readonly DocumentFilter[] = [{ language: LANGUAGE_ID }, { scheme: CORE_SCHEME }];

/** Sends a request to the language server and resolves with its result. */
export type SendRequest = (method: string, params: unknown) => Promise<unknown>;

/**
 * Returns the text of the virtual document `uri` (the URI as a string), which `sendRequest` asks
 * the language server for with {@link CORE_DOCUMENT_REQUEST}. Rejects if the server answers
 * `null`, as it does for a URI that names no virtual document, or something other than
 * `{ "text": … }`.
 */
export async function coreDocumentText(uri: string, sendRequest: SendRequest): Promise<string> {
    const answer = await sendRequest(CORE_DOCUMENT_REQUEST, { uri });
    if (typeof answer === "object" && answer !== null && "text" in answer && typeof answer.text === "string") {
        return answer.text;
    }
    throw new Error(`the language server has no document \`${uri}\``);
}
