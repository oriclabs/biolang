import { BioLangSession, type BioLangSource, type RunResult } from "./session.js";

export * from "./session.js";
export * from "./somer.js";
export * from "./values.js";

/**
 * How `BioLang.create()` and `run()` set up the engine in a browser or bundler.
 * There is no disk: BioLang reads a path or URL through `fetchSync`, or else a
 * synchronous XMLHttpRequest.
 */
export interface BioLangOptions {
  /**
   * Synchronous reader for the text of a path or URL that BioLang code reads,
   * such as a file in an in-memory workspace. Without it reads are synchronous
   * XMLHttpRequests, which workers do not have. Return the text, or a string
   * starting with "ERROR:" to fail the read.
   */
  fetchSync?: (url: string) => string;
  /** Synchronous reader for binary files (.sav, .dta, .xlsx, .pzfx) not handed over with registerFile. */
  fetchBytesSync?: (url: string) => Uint8Array | string;
  /**
   * Whether BioLang may send requests, for files by their address and to databases; true by
   * default. A `fetchSync` of your own is always asked, and decides for itself.
   */
  network?: boolean;
  /** Where bl_wasm.js is served, for a host that serves the module itself. */
  wasmUrl?: string | URL;
  /** Receives what BioLang prints during evalValue, callValue and direct calls; run() returns its output instead. */
  onOutput?: (text: string) => void;
}

/**
 * The BioLang engine in a browser or bundler: a session on the WebAssembly
 * runtime. The module (about 9 MB) is loaded by the first `create()`, not
 * when the package is imported. Every builtin is also a method.
 *
 * ```ts
 * import { BioLang } from "biolang";
 *
 * const bl = await BioLang.create({ fetchSync: (path) => workspace.read(path) });
 * bl.run("1 + 2").value;   // "3"
 * ```
 */
export class BioLang extends BioLangSession {
  /**
   * Loads the WebAssembly module and opens a session on it.
   *
   * @param options How files are read, and where printing goes.
   * @returns A new session; call `dispose()` when done with it.
   */
  static create(options?: BioLangOptions): Promise<BioLang>;
}

/**
 * Opens a session, runs `source` in it, and disposes of it.
 *
 * @param source BioLang source, or an expression, statement or program built with `biolang/dsl`.
 * @param options As for `BioLang.create()`.
 * @returns The run's result; an error is in `result.error`, not thrown.
 */
export function run(source: BioLangSource, options?: BioLangOptions): Promise<RunResult>;

/** The package's version, which is the engine's, such as "1.9.0". */
export const version: string;
