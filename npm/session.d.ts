import type { BioExpression, BioProgram, BioStatement } from "./dsl.js";
import type { SomerExecutor } from "./somer.js";
import type { BioMatrix, BioSequence, BioTable } from "./objects.js";
import type { BioLangSessionBuiltinMethods } from "./generated-session-builtins.js";
import type { BioJsValue, BioValueHandle } from "./values.js";

export interface RunResult {
  ok: boolean;
  value: string | null;
  type: string | null;
  output: string;
  structured: unknown | null;
  results: unknown[];
  trace: Array<{ line: number; text: string }>;
  error: string | null;
}

/** What a WASM module was built with, from `buildInfo()`. */
export interface WasmBuildInfo {
  /** The runtime version compiled into the module. */
  version: string;
  /** Builtin groups compiled in, such as "omics". */
  groups: string[];
  /** Optional parts compiled in: "import", "format", "qc", "language". */
  extras: string[];
  /** How many builtins the module has. */
  builtins: number;
}

export interface Builtin {
  name: string;
  arity: string;
}

export interface LanguageDiagnostic {
  severity: "error" | "warning" | "information";
  message: string;
  start: number;
  end: number;
  line: number;
  column: number;
  endLine: number;
  endColumn: number;
}

export interface LanguageCompletion {
  label: string;
  kind: "function" | "keyword";
  detail: string;
  insertText: string;
}

export interface VariableInspectionOptions {
  offset?: number;
  limit?: number;
}

export interface VariableExportOptions {
  format?: "json" | "csv" | "tsv" | "text";
  maximumBytes?: number;
}

export interface SomerConnectionOptions {
  baseUrl?: string;
  token?: string;
  fetch?: typeof fetch;
  client?: unknown;
}

export interface BioValueOptions {
  /** Maximum copied payload before the value remains in Rust as a handle. */
  maximumInlineBytes?: number;
}

export type BioCallbackType = "Any" | "Nil" | "Bool" | "Boolean" | "Str" | "String"
  | "Int" | "Integer" | "Float" | "Number" | "Numeric" | "List" | "Record"
  | "Table" | "Matrix" | "SparseMatrix" | "DNA" | "RNA" | "Protein"
  | "Sequence" | "Quality";

export interface BioHostFunctionOptions {
  parameters?: BioCallbackType[];
  returns?: BioCallbackType;
  minimumArguments?: number;
  maximumArguments?: number;
  variadic?: boolean;
}

export type BioLangSource = string | BioExpression | BioStatement | BioProgram;

export declare const WASM_API_COVERAGE: Readonly<Record<string, string>>;

/**
 * The trap (a WebAssembly.RuntimeError) that stopped this WebAssembly module,
 * or null. After a trap no session on the module can run again.
 */
export declare function wasmTrap(wasm: object | null | undefined): Error | null;

export interface BioLangSession extends BioLangSessionBuiltinMethods {}

export class BioLangSession {
  constructor(wasm: unknown, session?: unknown, activateBridge?: () => void, options?: { onOutput?: (text: string) => void });
  run(source: BioLangSource): RunResult;
  evalValue(source: BioLangSource, options?: BioValueOptions): BioJsValue;
  callValue(name: string, args?: unknown[], options?: BioValueOptions): BioJsValue;
  callNamed(name: string, positional?: unknown[], named?: Record<string, unknown>, options?: BioValueOptions): BioJsValue;
  callNamedFunction(callable: (...args: unknown[]) => unknown, positional?: unknown[], named?: Record<string, unknown>): unknown;
  addValues(left: unknown, right: unknown): unknown;
  concatValues(left: unknown, right: unknown): unknown;
  equalValues(left: unknown, right: unknown): boolean;
  /** BioLang's `*`: numbers (Ints stay exact), or a string repeated n times. */
  multiplyValues(left: unknown, right: unknown): unknown;
  /** BioLang's `/`: JavaScript's, except that dividing by zero is an error, not Infinity. */
  divide(left: number | bigint, right: number | bigint): number;
  /** BioLang's `-`: numbers only; Ints stay exact, and past 64 bits it is an error. */
  subtractValues(left: number | bigint, right: number | bigint): number | bigint;
  /** BioLang's `%`: an error for an Int modulo 0, where JavaScript gives NaN. */
  moduloValues(left: number | bigint, right: number | bigint): number | bigint;
  /** BioLang's `**`: an Int to a power of 0 or more is an exact Int. */
  powerValues(left: number | bigint, right: number | bigint): number | bigint;
  /** BioLang's `&`, `^`, `<<` and `>>` on 64-bit Ints (JavaScript's use 32 bits). */
  bitwiseValues(operator: "&" | "^" | "<<" | ">>", left: number | bigint, right: number | bigint): number | bigint;
  /** BioLang's `<`, `>`, `<=` and `>=`: anything compared with nil is false. */
  compareValues(operator: "<" | ">" | "<=" | ">=", left: unknown, right: unknown): boolean;
  /** The items `[...value]` puts in a list: those of a List, Set or Range. */
  spreadItems(value: unknown): unknown[];
  /** BioLang's `in`: list items by value, substrings, record keys, range members. */
  containsValue(container: unknown, item: unknown): boolean;
  /** Whether BioLang counts a value as true (an empty list, record or string is false). */
  truthy(value: unknown): boolean;
  indexValue(target: unknown, index: unknown): unknown;
  formatValue(value: unknown, spec?: string): string;
  setValue(name: string, value: unknown): BioExpression;
  getValue(name: string, options?: BioValueOptions): BioJsValue;
  registerFunction(
    name: string,
    callback: (...args: BioJsValue[]) => unknown,
  ): BioValueHandle;
  registerFunction(
    name: string,
    options: BioHostFunctionOptions,
    callback: (...args: BioJsValue[]) => unknown,
  ): BioValueHandle;
  define(name: string, value: import("./dsl.js").BioArgument): BioExpression;
  ref(name: string): BioExpression;
  invoke(name: string, ...args: import("./dsl.js").BioArgument[]): RunResult;
  csvExpression(path: string, options?: Record<string, import("./dsl.js").BioArgument>): BioTable;
  tableExpression(rows: import("./dsl.js").BioArgument[]): BioTable;
  sequence(value: string, kind?: "dna" | "rna" | "protein"): BioSequence;
  matrixExpression(value: import("./dsl.js").BioArgument): BioMatrix;
  reset(): void;
  builtins(): Builtin[];
  supports(name: string): boolean;
  variables(): unknown;
  inspectVariable(name: string, options?: VariableInspectionOptions): unknown;
  exportVariable(name: string, options?: VariableExportOptions): Uint8Array;
  registerModule(path: string, source: string): void;
  /** Make a file readable at `path` by read_sav, read_dta, read_excel, excel_sheets and read_pzfx. */
  registerFile(path: string, bytes: Uint8Array | ArrayBuffer): void;
  unregisterFile(path: string): void;
  clearFiles(): void;
  runtimeVersion(): string | null;
  /** What the WASM module was built with; null for a module older than build_info. */
  buildInfo(): WasmBuildInfo | null;
  formatSource(source: string, indent?: number): string;
  tokenize(source: string): unknown;
  /** The language's reserved words, from the lexer. */
  keywords(): string[];
  diagnostics(source: string): LanguageDiagnostic[];
  completions(prefix?: string): LanguageCompletion[];
  signature(name: string): string | null;
  transpileJavaScript(source: string): string;
  import(source: string, format: string, filename?: string): unknown;
  validateImport(source: string, options?: { notebook?: boolean }): unknown;
  qcMetrics(kind: string, text: string): unknown;
  connectSomer(options: SomerConnectionOptions): Promise<SomerExecutor>;
  readonly raw: unknown;
  dispose(): void;
}
