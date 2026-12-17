import type { BioJsValue } from "./values.js";
import type { BioLangSessionBuiltinMethods } from "./generated-session-builtins.js";
import type {
  Builtin, BioLangSource, BioValueOptions,
  LanguageCompletion, LanguageDiagnostic, PackageBundle, RunResult, VariableExportOptions,
  VariableInspectionOptions, WasmBuildInfo,
} from "./session.js";

export { BioLangError } from "./session.js";

/** How `BioLangWorker.create()` sets up the worker. */
export interface BioLangWorkerOptions {
  /** Whether BioLang may send requests, for files by address and to databases; true by default. */
  network?: boolean;
  /**
   * The most memory BioLang may hold, in bytes; `defaultMemoryLimit()` when left out, 0 for no
   * limit but WebAssembly's own 4 GB. Past it a step fails with a MemoryError, or, when one
   * allocation would pass it, the worker starts again and the waiting calls fail with a MemoryError.
   */
  memoryLimit?: number;
  /** Receives what BioLang prints, as it prints it; console.log by default. */
  onOutput?: (text: string) => void;
  /** Receives each file BioLang writes, when it is closed. */
  onFile?: (path: string, blob: Blob) => void;
  /** Told when a new worker starts: after cancel(), or after running out of memory. */
  onRestart?: (reason: "cancelled" | "memory" | "stopped") => void;
  /** Where worker-runtime.js is served, for bundlers that move it. */
  workerUrl?: string | URL;
  /** Where bl_wasm.js is served, for a host that serves the module itself. */
  wasmUrl?: string | URL;
}

/** Each builtin as a method that returns a Promise. */
export type BioLangWorkerBuiltins = {
  [K in keyof BioLangSessionBuiltinMethods]: BioLangSessionBuiltinMethods[K] extends (...args: infer A) => infer R
    ? (...args: A) => Promise<Awaited<R>>
    : never;
};

/** A package's functions, each returning a Promise. */
export type BioLangWorkerPackage = {
  readonly name: string;
  functions(): Promise<string[]>;
} & { [fn: string]: (...args: unknown[]) => Promise<BioJsValue> };

/** 512 MB on phones and tablets, 1.5 GB elsewhere. */
export function defaultMemoryLimit(): number;

export interface BioLangWorker extends BioLangWorkerBuiltins {}

/**
 * BioLang in a Web Worker: a session's methods, each returning a Promise, with the page
 * responsive meanwhile.
 *
 * ```ts
 * import { BioLangWorker } from "biolang/worker";
 *
 * const bl = await BioLangWorker.create({ onOutput: (text) => log.append(text) });
 * await bl.mountFile("reads.fastq.gz", input.files[0]);   // read a piece at a time
 * const result = await bl.run(`read_fastq("reads.fastq.gz") |> count()`);
 * stopButton.onclick = () => bl.cancel();
 * ```
 */
export class BioLangWorker {
  static create(options?: BioLangWorkerOptions): Promise<BioLangWorker>;
  /** The limit in bytes this worker keeps to, or 0 for none. */
  readonly memoryLimit: number;
  /** Whether BioLang is working on something. */
  readonly busy: boolean;
  /** How many times a new worker was started. */
  readonly restarts: number;
  /** The files BioLang wrote, by path. */
  readonly files: Map<string, Blob>;
  /** A file BioLang wrote. */
  file(path: string): Blob | undefined;

  /** Make a File or Blob readable at `path`, a piece at a time. Gives the path as BioLang sees it. */
  mountFile(path: string, file: Blob): Promise<string>;
  unmountFile(path: string): Promise<void>;
  /** Stop what BioLang is doing now; a new worker starts with the same modules, packages and files, but no variables. */
  cancel(): Promise<void>;
  /** What BioLang holds now and may hold, in bytes. */
  memory(): Promise<{ held: number | null; limit: number }>;

  run(source: BioLangSource): Promise<RunResult>;
  evalValue(source: BioLangSource, options?: BioValueOptions): Promise<BioJsValue>;
  callValue(name: string, args?: unknown[], options?: BioValueOptions): Promise<BioJsValue>;
  callNamed(name: string, positional?: unknown[], named?: Record<string, unknown>, options?: BioValueOptions): Promise<BioJsValue>;
  getValue(name: string, options?: BioValueOptions): Promise<BioJsValue>;
  setValue(name: string, value: unknown): Promise<unknown>;
  reset(): Promise<void>;
  builtins(): Promise<Builtin[]>;
  supports(name: string): Promise<boolean>;
  variables(): Promise<unknown>;
  inspectVariable(name: string, options?: VariableInspectionOptions): Promise<unknown>;
  exportVariable(name: string, options?: VariableExportOptions): Promise<Uint8Array>;
  registerModule(path: string, source: string): Promise<void>;
  registerPackage(bundle: string | PackageBundle): Promise<string>;
  registerFile(path: string, bytes: Uint8Array | ArrayBuffer): Promise<void>;
  unregisterFile(path: string): Promise<void>;
  clearFiles(): Promise<void>;
  runtimeVersion(): Promise<string | null>;
  buildInfo(): Promise<WasmBuildInfo | null>;
  formatSource(source: string, indent?: number): Promise<string>;
  tokenize(source: string): Promise<unknown>;
  keywords(): Promise<string[]>;
  diagnostics(source: string): Promise<LanguageDiagnostic[]>;
  completions(prefix?: string): Promise<LanguageCompletion[]>;
  signature(name: string): Promise<string | null>;
  /** A package by name; each function returns a Promise. */
  use(name: string): BioLangWorkerPackage;
  /** End the worker. */
  dispose(): void;
}
