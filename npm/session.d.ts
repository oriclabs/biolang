import type { BioExpression, BioProgram, BioStatement } from "./dsl.js";
import type { SomerExecutor } from "./somer.js";
import type { BioMatrix, BioSequence, BioTable } from "./objects.js";
import type { BioLangSessionBuiltinMethods } from "./generated-session-builtins.js";
import type { BioJsValue, BioValueHandle } from "./values.js";

/**
 * What `run()` gives back. A failed run is a result with `ok: false` and the
 * message in `error`; it is not thrown.
 */
export interface RunResult {
  /** True when the code ran to the end without an error. */
  ok: boolean;
  /** The last expression shown as BioLang shows it (a table as text, for one); null on failure. */
  value: string | null;
  /** The BioLang type of the last expression, such as "Int" or "Table"; null on failure. */
  type: string | null;
  /** What the code printed, including before an error. */
  output: string;
  /** The last value as data for display: a table as columns and rows, a record as fields. Null for a value with no such form. */
  structured: unknown | null;
  /** Every table, record or plot the code displayed, as in `structured`, the last value included; on failure, those displayed before the error. */
  results: unknown[];
  /** Each value the code displayed, with its line (from 1) and its short text, for annotating the source. */
  trace: Array<{ line: number; text: string }>;
  /** The error message when `ok` is false, else null. */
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

/** A builtin of the WebAssembly module, from `builtins()`. */
export interface Builtin {
  /** Its BioLang name, in snake_case: "gc_content". */
  name: string;
  /** How many arguments it takes, as the runtime writes it: "Exact(1)", "Range(1, 2)", "AtLeast(1)". */
  arity: string;
}

/** A syntax error or warning in source, from `diagnostics()`. */
export interface LanguageDiagnostic {
  /** How serious it is. */
  severity: "error" | "warning" | "information";
  /** What is wrong. */
  message: string;
  /** Where it starts, as an offset into the source. */
  start: number;
  /** Where it ends, as an offset into the source. */
  end: number;
  /** The line it starts on, counted from 0. */
  line: number;
  /** The column it starts at, counted from 0. */
  column: number;
  /** The line it ends on, counted from 0. */
  endLine: number;
  /** The column it ends at, counted from 0. */
  endColumn: number;
}

/** A completion for an editor, from `completions()`. */
export interface LanguageCompletion {
  /** The name shown in the list. */
  label: string;
  /** Whether it is a builtin or a keyword. */
  kind: "function" | "keyword";
  /** More about it: a builtin signature, such as "gc_content(arg1, arg2?)". */
  detail: string;
  /** The text to insert. */
  insertText: string;
}

/** Which part of a variable `inspectVariable()` reads. */
export interface VariableInspectionOptions {
  /** The first row or item to read, counted from 0; 0 by default. */
  offset?: number;
  /** How many rows or items to read at most; 100 by default. */
  limit?: number;
}

/** How `exportVariable()` writes a variable. */
export interface VariableExportOptions {
  /** The file format; "json" by default. */
  format?: "json" | "csv" | "tsv" | "text";
  /** The most bytes to write; 64 MiB by default. */
  maximumBytes?: number;
}

/**
 * How `connectSomer()` reaches a SOMER service, which runs BioLang jobs away
 * from the page or process. Give `client` to use a client you made, or the
 * rest to make one with the optional `@somer/client` package.
 */
export interface SomerConnectionOptions {
  /** The service URL, such as "https://somer.example.org". */
  baseUrl?: string;
  /** The bearer token the service expects. */
  token?: string;
  /** The fetch function the client uses; the global fetch by default. */
  fetch?: typeof fetch;
  /** A SOMER client already made; the other options are then not used. */
  client?: unknown;
}

/** How a value crosses from BioLang to JavaScript, for `evalValue()`, `callValue()` and `getValue()`. */
export interface BioValueOptions {
  /** Maximum copied payload before the value remains in Rust as a handle. A text is always copied. */
  maximumInlineBytes?: number;
}

/**
 * A BioLang type a JavaScript function registered with `registerFunction()`
 * declares for a parameter or its result; an argument or result of another
 * type is an error. Names are case-insensitive, and "Any" takes anything.
 */
export type BioCallbackType = "Any" | "Nil" | "Bool" | "Boolean" | "Str" | "String"
  | "Int" | "Integer" | "Float" | "Number" | "Numeric" | "List" | "Record"
  | "Table" | "Matrix" | "SparseMatrix" | "DNA" | "RNA" | "Protein"
  | "Sequence" | "Quality";

/** What a JavaScript function registered with `registerFunction()` takes and returns. */
export interface BioHostFunctionOptions {
  /** The type of each parameter, in order; when given, the fewest and most arguments default to its length. */
  parameters?: BioCallbackType[];
  /** The type of the result; "Any" by default. */
  returns?: BioCallbackType;
  /** The fewest arguments; by default the number of parameters (or the function length). */
  minimumArguments?: number;
  /** The most arguments; by default the number of parameters (or the function length). */
  maximumArguments?: number;
  /** Takes any number of arguments from `minimumArguments` on. */
  variadic?: boolean;
}

/**
 * BioLang code to run: source text, or an expression, statement or program
 * built with `biolang/dsl`. Source text is trusted code, not data; put data
 * in with `literal()` or `setValue()`.
 */
export type BioLangSource = string | BioExpression | BioStatement | BioProgram;

/**
 * For each export of the WebAssembly module, the part of this package that
 * covers it. A build check compares it with the module, so a new export
 * cannot go without a JavaScript API.
 */
export declare const WASM_API_COVERAGE: Readonly<Record<string, string>>;

/**
 * The trap (a WebAssembly.RuntimeError) that stopped this WebAssembly module,
 * or null. After a trap no session on the module can run again.
 */
export declare function wasmTrap(wasm: object | null | undefined): Error | null;

/**
 * An error raised by BioLang code or a builtin. `evalValue()`, `callValue()`,
 * the builtin methods and the other session calls throw it; `run()` returns
 * the message in its result instead.
 *
 * ```ts
 * try {
 *   bl.gcContent(42);
 * } catch (error) {
 *   if (error instanceof BioLangError) console.log(error.message);
 *   // "gc_content() requires DNA or RNA, got Int"
 * }
 * ```
 */
export declare class BioLangError extends Error {
  /**
   * Makes an error, as the session does from what the engine reports.
   *
   * @param kind The error kind from the engine, or null when it is not known.
   * @param message What went wrong.
   * @param hint A suggestion for fixing it, or null.
   */
  constructor(kind: string | null, message: string, hint?: string | null, options?: { cause?: unknown });
  /**
   * The error kind from the engine, such as "TypeError" or "DivisionByZero", as
   * the other SDKs give it; null for an error made without one.
   */
  readonly kind: string | null;
  /** The suggestion from the engine for fixing the error, or null. */
  readonly hint: string | null;
  /** "Kind: message", or "BioLangError: message" when the kind is not known. */
  toString(): string;
}

export interface BioLangSession extends BioLangSessionBuiltinMethods {}

/**
 * A BioLang interpreter on the WebAssembly runtime: variables and functions
 * persist from call to call. `BioLang.create()` opens one. Every builtin is
 * also a method in camelCase (`session.gcContent(seq)` calls `gc_content`),
 * called with JavaScript values; see `BioLangSessionBuiltinMethods`.
 *
 * Calls are synchronous. A failed `evalValue()`, `callValue()` or builtin
 * method throws a `BioLangError` with the BioLang message; `run()` returns it.
 * A JavaScript argument that cannot be passed throws a TypeError.
 */
export class BioLangSession {
  /**
   * Wraps a loaded WebAssembly module; `BioLang.create()` calls this, and an
   * embedder with its own loader may too. `session` is a `WasmSession` of the
   * module (a new one by default); `activateBridge` installs the file reader
   * of this session before each call; `options.onOutput` receives printing.
   */
  constructor(wasm: unknown, session?: unknown, activateBridge?: () => void, options?: { onOutput?: (text: string) => void });
  /**
   * Runs BioLang code and describes the result for display: the last value as
   * text and data, what was printed, and the error if it failed. An error in
   * the code is in the result, not thrown.
   *
   * @param source BioLang source, or an expression, statement or program from `biolang/dsl`.
   */
  run(source: BioLangSource): RunResult;
  /**
   * Runs BioLang code and returns its last value as JavaScript data (see
   * `BioJsValue`): an Int is a number, or a bigint past 2 to the 53rd; a
   * table is a `BioTableValue`. A value larger than `maximumInlineBytes`
   * (1 MiB by default) stays in the session as a `BioValueHandle`, unless it
   * is a text. Printing goes to `onOutput`.
   *
   * @throws BioLangError with the BioLang message when the code fails.
   */
  evalValue(source: BioLangSource, options?: BioValueOptions): BioJsValue;
  /**
   * Calls a builtin, or a function the session defined, with JavaScript
   * values, as the builtin methods do. A JavaScript function among the
   * arguments is passed as a callback: `callValue("map", [[1, 2], (x) => x * 2])`.
   *
   * @param name The function name in BioLang, such as "gc_content".
   * @param args The arguments, in order.
   * @throws BioLangError with the BioLang message when the call fails.
   */
  callValue(name: string, args?: unknown[], options?: BioValueOptions): BioJsValue;
  /**
   * Calls a builtin or session function with positional and named arguments,
   * as `name(a, b, key: value)` in BioLang.
   *
   * @throws BioLangError with the BioLang message when the call fails.
   */
  callNamed(name: string, positional?: unknown[], named?: Record<string, unknown>, options?: BioValueOptions): BioJsValue;
  /**
   * Calls a function that `transpileJavaScript()` produced with BioLang named
   * arguments, put in place by its parameter names.
   *
   * @throws TypeError for a function without BioLang parameter names, or an unknown name.
   */
  callNamedFunction(callable: (...args: unknown[]) => unknown, positional?: unknown[], named?: Record<string, unknown>): unknown;
  /** The `+` of BioLang: lists join, strings join, numbers add (Ints exactly), and two sequences of one kind join. */
  addValues(left: unknown, right: unknown): unknown;
  /** The `++` of BioLang: two lists, two strings, or two sequences of one kind, joined. */
  concatValues(left: unknown, right: unknown): unknown;
  /** The `==` of BioLang: equal by value, through lists, records, sets and tables, not by identity. */
  equalValues(left: unknown, right: unknown): boolean;
  /** The `*` of BioLang: numbers (Ints stay exact), or a string repeated n times. */
  multiplyValues(left: unknown, right: unknown): unknown;
  /** The `/` of BioLang: as in JavaScript, except that dividing by zero is an error, not Infinity. */
  divide(left: number | bigint, right: number | bigint): number;
  /** The `-` of BioLang: numbers only; Ints stay exact, and past 64 bits it is an error. */
  subtractValues(left: number | bigint, right: number | bigint): number | bigint;
  /** The `%` of BioLang: an error for an Int modulo 0, where JavaScript gives NaN. */
  moduloValues(left: number | bigint, right: number | bigint): number | bigint;
  /** The `**` of BioLang: an Int to a power of 0 or more is an exact Int. */
  powerValues(left: number | bigint, right: number | bigint): number | bigint;
  /** The `&`, `^`, `<<` and `>>` of BioLang, on 64-bit Ints (the JavaScript operators use 32 bits). */
  bitwiseValues(operator: "&" | "^" | "<<" | ">>", left: number | bigint, right: number | bigint): number | bigint;
  /** The `<`, `>`, `<=` and `>=` of BioLang: anything compared with nil is false. */
  compareValues(operator: "<" | ">" | "<=" | ">=", left: unknown, right: unknown): boolean;
  /** The items `[...value]` puts in a list: those of a List, Set or Range. */
  spreadItems(value: unknown): unknown[];
  /** The `in` of BioLang: list items by value, substrings, record keys, range members. */
  containsValue(container: unknown, item: unknown): boolean;
  /** Whether BioLang counts a value as true (an empty list, record or string is false). */
  truthy(value: unknown): boolean;
  /**
   * `target[index]` as in BioLang: a negative index counts from the end, a
   * table gives a row (as a record) by number or a column by name, and a
   * record gives a field by name.
   *
   * @throws RangeError for an index past either end.
   */
  indexValue(target: unknown, index: unknown): unknown;
  /** A value as a BioLang f-string field shows it: `formatValue(x, ".2f")` is the text of `f"{x:.2f}"`. */
  formatValue(value: unknown, spec?: string): string;
  /**
   * Defines a session variable from a JavaScript value, without writing it
   * into source code: `session.setValue("counts", rows)`.
   *
   * @returns An expression naming the variable, for code built with `biolang/dsl`.
   */
  setValue(name: string, value: unknown): BioExpression;
  /**
   * A session variable as JavaScript data, or as a `BioValueHandle` when it is
   * larger than `maximumInlineBytes`.
   *
   * @throws BioLangError when no variable has that name.
   */
  getValue(name: string, options?: BioValueOptions): BioJsValue;
  /**
   * Makes a synchronous JavaScript function callable from BioLang code in this
   * session under `name`, which cannot be the name of a builtin. It cannot
   * call back into this session.
   *
   * @returns The function as a BioLang value, to pass to `callValue()`.
   */
  registerFunction(
    name: string,
    callback: (...args: BioJsValue[]) => unknown,
  ): BioValueHandle;
  registerFunction(
    name: string,
    options: BioHostFunctionOptions,
    callback: (...args: BioJsValue[]) => unknown,
  ): BioValueHandle;
  /**
   * Runs `let name = value`, with `value` written as BioLang source.
   *
   * @returns An expression naming the variable.
   * @throws BioLangError when the definition fails.
   */
  define(name: string, value: import("./dsl.js").BioArgument): BioExpression;
  /** An expression naming the variable `name`, for code built with `biolang/dsl`; nothing runs. */
  ref(name: string): BioExpression;
  /** Runs `name(args...)`, with each argument written as BioLang source. */
  invoke(name: string, ...args: import("./dsl.js").BioArgument[]): RunResult;
  /** A lazy table for `read_csv(path, options)`; nothing is read until it runs. */
  csvExpression(path: string, options?: Record<string, import("./dsl.js").BioArgument>): BioTable;
  /** A lazy table for `table(rows)`; nothing runs until it does. */
  tableExpression(rows: import("./dsl.js").BioArgument[]): BioTable;
  /** A lazy DNA, RNA or protein sequence (DNA by default); nothing runs until it does. */
  sequence(value: string, kind?: "dna" | "rna" | "protein"): BioSequence;
  /** A lazy matrix for `matrix(value)`; nothing runs until it does. */
  matrixExpression(value: import("./dsl.js").BioArgument): BioMatrix;
  /** Clears the variables and functions of the session, and the JavaScript functions registered in it. */
  reset(): void;
  /** Every builtin of the WebAssembly module, by name, with its arity. */
  builtins(): Builtin[];
  /**
   * Whether the WebAssembly module has the builtin `name` (in snake_case).
   * The database clients (`ncbi_gene`, `uniprot_entry`, ...) are functions of
   * the bundled `apis` package, not builtins, so this is false for them; they
   * are still called as `bl.ncbiGene(...)`, and are listed in
   * PACKAGE_FUNCTION_NAMES (from "biolang/expressions").
   */
  supports(name: string): boolean;
  /**
   * The variables the session code defined, each with its name, type, a short
   * preview, an estimate of its size, and for a table its rows and columns.
   */
  variables(): unknown;
  /**
   * A page of a variable as rows and columns, for a viewer:
   * `{ ok: true, page: { columns, rows, total, nextOffset, ... } }`, or
   * `{ ok: false, error }` when there is no such variable.
   */
  inspectVariable(name: string, options?: VariableInspectionOptions): unknown;
  /**
   * A variable written out as JSON, CSV, TSV or text, as bytes.
   *
   * @throws BioLangError when there is no such variable, or it cannot be written in that format.
   */
  exportVariable(name: string, options?: VariableExportOptions): Uint8Array;
  /** Makes `import "path"` in this session load `source`, as there may be no file system to read it from. */
  registerModule(path: string, source: string): void;
  /**
   * Registers a package bundle (JSON text or an object): `use(name)` and
   * `import` then find it, and its code runs with only the capabilities it
   * declares. Registering the same name again replaces it.
   *
   * @returns The package's name.
   * @throws BioLangError (kind "PackageError") when the bundle is not valid or needs a newer BioLang.
   */
  registerPackage(bundle: string | PackageBundle): string;
  /** A BioLang package, its functions as methods: `session.use("pgx").star(calls)`. */
  use(name: string): BioLangPackage;
  /** Make a file readable at `path` by read_sav, read_dta, read_excel, excel_sheets and read_pzfx. */
  registerFile(path: string, bytes: Uint8Array | ArrayBuffer): void;
  /** Forgets a file `registerFile()` handed over. */
  unregisterFile(path: string): void;
  /** Forgets every file `registerFile()` handed over. */
  clearFiles(): void;
  /** The runtime version compiled into the module, such as "1.9.0"; null for a module too old to say. */
  runtimeVersion(): string | null;
  /** What the WASM module was built with; null for a module older than build_info. */
  buildInfo(): WasmBuildInfo | null;
  /** Source in the canonical layout, as `bl fmt` writes it, indented `indent` spaces (4 by default). */
  formatSource(source: string, indent?: number): string;
  /** The tokens of source, each with its kind and its start and end offsets, for highlighting. */
  tokenize(source: string): unknown;
  /** The reserved words of the language, from the lexer. */
  keywords(): string[];
  /** The syntax errors and warnings in source, found without running it. */
  diagnostics(source: string): LanguageDiagnostic[];
  /** The builtins and keywords that start with `prefix` (all of them by default), for an editor. */
  completions(prefix?: string): LanguageCompletion[];
  /** The signature of a builtin, such as "gc_content(arg1, arg2?)", or null for an unknown name. */
  signature(name: string): string | null;
  /**
   * BioLang source as JavaScript that calls this package, for a page that
   * would rather hold JavaScript.
   *
   * @throws BioLangError when the source cannot be translated.
   */
  transpileJavaScript(source: string): string;
  /**
   * Python, R, a Jupyter notebook or R Markdown converted to BioLang, as
   * `bl import` does: `{ ok: true, result: { content, validation, ... } }`, or
   * `{ ok: false, error }`.
   *
   * @param format "python", "r", "jupyter" (or "ipynb") or "rmarkdown" (or "rmd").
   * @param filename The name the converted file is given in its header; "input" by default.
   */
  import(source: string, format: string, filename?: string): unknown;
  /** Checks converted BioLang, or each BioLang block of a notebook, without running it: `{ valid, unitsChecked, diagnostics }`. */
  validateImport(source: string, options?: { notebook?: boolean }): unknown;
  /** Quality metrics of a FASTQ or VCF preview (`kind` "fastq" or "vcf"), or null when there are none. */
  qcMetrics(kind: string, text: string): unknown;
  /**
   * Connects to a SOMER service, with the optional `@somer/client` package
   * unless `options.client` is given.
   *
   * @returns An executor to run BioLang code on the service.
   */
  connectSomer(options: SomerConnectionOptions): Promise<SomerExecutor>;
  /** The WebAssembly module itself, for what this wrapper does not cover. */
  readonly raw: unknown;
  /** Frees the interpreter. Calls after this throw; disposing again does nothing. */
  dispose(): void;
}

/** A whole package, as `registerPackage` takes it. */
export interface PackageBundle {
  schema: 1;
  name: string;
  version: string;
  /** The BioLang it needs, such as ">=1.10.0". */
  biolang?: string;
  /** What its code may do; absent means not limited. */
  capabilities?: string[];
  /** Import key ("pgx", "pgx/src/alleles") to source. */
  modules: Record<string, string>;
  /** Left to the host: what the registry says about it. */
  registry?: unknown;
}

/** A package from `use(name)`: each of its functions is a method. */
export type BioLangPackage = {
  readonly name: string;
  /** The package's function names. */
  functions(): string[];
} & { [fn: string]: (...args: unknown[]) => unknown };
