import { BioLangSession, type BioLangSource, type RunResult } from "./session.js";

export * from "./session.js";
export * from "./somer.js";
export * from "./values.js";

/** How `BioLang.create()` and `run()` set up the engine under Node. */
export interface BioLangOptions {
  /** The directory relative paths in BioLang code are read from; by default `process.cwd()`. */
  cwd?: string;
  /** Whether BioLang code may read http and https URLs (fetched with curl); true by default. */
  network?: boolean;
  /**
   * Whether BioLang may write files, such as with `writeFasta`; false by default, so
   * that code you did not write changes nothing on your disk unless you allow it.
   */
  write?: boolean;
  /** Receives what BioLang prints during evalValue, callValue and direct calls; run() returns its output instead. */
  onOutput?: (text: string) => void;
}

/**
 * The BioLang engine under Node: a session on the WebAssembly runtime, with
 * files read from disk (relative to `cwd`) and URLs fetched. Every builtin is
 * also a method, called with JavaScript values.
 *
 * ```ts
 * import { BioLang } from "biolang";
 *
 * const bl = await BioLang.create();
 * bl.gcContent(bl.evalValue('dna"ATGCGC"'));   // 0.666...
 * bl.mean([1, 2, 3, 4]);                       // 2.5
 * bl.setValue("counts", [{ gene: "TP53", n: 3 }]);
 * bl.evalValue("len(counts)");                 // 1
 * bl.dispose();
 * ```
 */
export class BioLang extends BioLangSession {
  /**
   * Loads the WebAssembly module (once per process, or again after a trap) and opens a session on it.
   *
   * @param options Where files are read from, whether URLs may be fetched and files written, and where printing goes.
   * @returns A new session; call `dispose()` when done with it.
   */
  static create(options?: BioLangOptions): Promise<BioLang>;
}

/**
 * Opens a session, runs `source` in it, and disposes of it.
 *
 * ```ts
 * const result = await run("1 + 2");   // { ok: true, value: "3", type: "Int", ... }
 * ```
 *
 * @param source BioLang source, or an expression, statement or program built with `biolang/dsl`.
 * @param options As for `BioLang.create()`.
 * @returns The run's result; an error is in `result.error`, not thrown.
 */
export function run(source: BioLangSource, options?: BioLangOptions): Promise<RunResult>;

/** The package's version, which is the engine's, such as "1.9.0". */
export const version: string;
