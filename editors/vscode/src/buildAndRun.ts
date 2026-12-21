/**
 * The parts of the command "Backseat: Build and Run" that do not need VS Code: the shell command
 * line that builds a Backseat file with the `backseat` executable and runs the result. This
 * module does not import `vscode`, so Node's test runner can test it.
 *
 * The command line is meant for a POSIX shell (decision 0018 targets x86-64 Linux only).
 */

import * as path from "node:path";

/** The name of the terminal in which the command runs. */
export const TERMINAL_NAME = "Backseat";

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
 * Returns the name of the executable that `backseat build <file name>` writes into the working
 * directory: the file name without its extension (`hi.bs` → `hi`).
 */
export function executableName(fileName: string): string {
    return path.posix.parse(fileName).name;
}

/**
 * Returns the argument for a file in the working directory. A name that starts with `-` gets the
 * prefix `./`, so that it is not taken for an option.
 */
function fileArgument(fileName: string): string {
    return fileName.startsWith("-") ? `./${fileName}` : fileName;
}

/**
 * Returns the command line `<binary> build <file name> && ./<stem>` that builds the file
 * `fileName` in the working directory with the executable `binary` and runs the result. Each
 * word is quoted for a POSIX shell.
 */
export function buildAndRunCommandLine(binary: string, fileName: string): string {
    const build = `${shellQuote(binary)} build ${shellQuote(fileArgument(fileName))}`;
    const run = shellQuote(`./${executableName(fileName)}`);
    return `${build} && ${run}`;
}

/**
 * Returns the command line that first changes to the folder `directory` and then runs
 * `commandLine`. It is sent to a reused terminal, whose working directory may have changed.
 */
export function inDirectory(directory: string, commandLine: string): string {
    return `cd ${shellQuote(directory)} && ${commandLine}`;
}
