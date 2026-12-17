import { call, let_, program, ref, sourceOf } from "./dsl.js";
import { PACKAGE_FUNCTION_NAMES } from "./generated-builtins.js";
import { matrixValue, sequenceValue, tableFromCsv, tableValue } from "./objects.js";
import {
  BioMatrixValue,
  BioQualityValue,
  BioRangeValue,
  BioSequenceValue,
  BioTableValue,
  BioValueHandle,
  decodeBioValue,
  encodeBioValue,
  isPromiseLike,
} from "./values.js";

const DEFAULT_INLINE_BYTES = 1024 * 1024;

/**
 * WebAssembly modules that trapped. A trap (a RuntimeError such as "memory
 * access out of bounds" or "unreachable") abandons Rust code halfway, with
 * its stack pointer, locks and borrows left as they were, so the module's
 * memory can no longer be trusted, and every session on it is stopped.
 */
const trappedModules = new WeakMap();

/** The trap that stopped this WebAssembly module, or null. */
export function wasmTrap(wasm) {
  return (wasm && trappedModules.get(wasm)) ?? null;
}

/** The error for a stopped module, which is asked whether memory ran out. */
function trapError(trap, wasm) {
  if (wasm?.memory_ran_out?.()) {
    return new BioLangError(
      "MemoryError",
      "BioLang ran out of WebAssembly's 4 GB of memory, so no session on this module can run again. "
        + "In Node, BioLang.create() loads a new module; in a browser, reload the page or start a "
        + "new worker. Go through a large file as a stream, or use one of the SDKs without this "
        + "limit (Python, R, C#, Go, Dart).",
      null,
      { cause: trap },
    );
  }
  return new Error(
    `BioLang's WebAssembly module stopped (${trap.name}: ${trap.message}), `
      + "so no session on it can run again; a very deep recursion can cause this. "
      + "In Node, BioLang.create() loads a new module; in a browser, reload the page "
      + "or start a new worker.",
    { cause: trap },
  );
}

/**
 * An error raised by BioLang code or a builtin, as the other SDKs raise one:
 * `kind` is the engine's error kind (such as "TypeError"), `message` its
 * message, and `hint` its suggestion (null when it has none). The
 * WebAssembly module throws an Error carrying `kind` and `hint`.
 */
export class BioLangError extends Error {
  constructor(kind, message, hint = null, options = undefined) {
    super(message, options);
    this.name = "BioLangError";
    this.kind = kind ?? null;
    this.hint = hint ?? null;
  }

  toString() {
    return this.kind ? `${this.kind}: ${this.message}` : `BioLangError: ${this.message}`;
  }
}

/** The BioLangError for what the WebAssembly module threw: a string, or an object with a message. */
function engineError(error) {
  if (typeof error === "string") return new BioLangError(null, error, null, { cause: error });
  const message = String(error?.message ?? error ?? "Unknown BioLang WASM error");
  const kind = typeof error?.kind === "string" && error.kind ? error.kind : null;
  const hint = typeof error?.hint === "string" && error.hint ? error.hint : null;
  return new BioLangError(kind, message, hint, { cause: error });
}

/** Where printed BioLang output goes unless the session is given onOutput. */
function writeOutput(text) {
  if (typeof globalThis.process?.stdout?.write === "function") {
    globalThis.process.stdout.write(text);
  } else {
    console.log(text.endsWith("\n") ? text.slice(0, -1) : text);
  }
}

function directValueType(value) {
  if (value === null || value === undefined) return "Nil";
  if (Array.isArray(value)) return "List";
  if (value instanceof BioSequenceValue) return value.kind.toUpperCase();
  if (value instanceof BioTableValue) return "Table";
  if (typeof value === "bigint") return "Int";
  if (typeof value === "number") return "Float";
  if (typeof value === "string") return "Str";
  if (typeof value === "boolean") return "Bool";
  return value?.constructor?.name ?? typeof value;
}

function isNumeric(value) {
  return typeof value === "number" || typeof value === "bigint";
}

/** A BioLang Int as JavaScript holds it: a number while exact, else a bigint. */
function exactInt(value) {
  return value >= BigInt(Number.MIN_SAFE_INTEGER) && value <= BigInt(Number.MAX_SAFE_INTEGER)
    ? Number(value)
    : value;
}

const INT64_MIN = -(2n ** 63n);
const INT64_MAX = 2n ** 63n - 1n;

/** A BioLang Int: a bigint, or a whole number JavaScript holds exactly. */
function isInteger(value) {
  return typeof value === "bigint" || Number.isSafeInteger(value);
}

function overflow(operator) {
  return new RangeError(
    `integer overflow in '${operator}': the result does not fit in a 64-bit Int`,
  );
}

/** A bigint result as a BioLang Int, which stops at 64 bits. */
function int64(value, operator) {
  if (value < INT64_MIN || value > INT64_MAX) throw overflow(operator);
  return exactInt(value);
}

/**
 * Two Ints combined exactly however large, or null if either is not an Int.
 * A whole number past 2^53 must have been a Float: Ints that large arrive
 * as bigints. Past 64 bits it is an error, as in BioLang.
 */
function integerArithmetic(left, right, combine, operator) {
  if (!isInteger(left) || !isInteger(right)) return null;
  if (typeof left === "number" && typeof right === "number") {
    const result = combine(left, right);
    if (Number.isSafeInteger(result)) return result;
  }
  return int64(combine(BigInt(left), BigInt(right)), operator);
}

function requireNumbers(operator, left, right) {
  if (!isNumeric(left) || !isNumeric(right)) {
    throw new TypeError(
      `cannot apply '${operator}' to ${directValueType(left)} and ${directValueType(right)}`,
    );
  }
}

/** A record as JavaScript holds it: a plain object. */
function isPlainObject(value) {
  if (value === null || typeof value !== "object") return false;
  const prototype = Object.getPrototypeOf(value);
  return prototype === null || prototype === Object.prototype;
}

/** Strings in BioLang's order, by code point (JavaScript's `<` uses UTF-16 units). */
function compareText(left, right) {
  const a = Array.from(left);
  const b = Array.from(right);
  for (let index = 0; index < Math.min(a.length, b.length); index += 1) {
    const difference = a[index].codePointAt(0) - b[index].codePointAt(0);
    if (difference !== 0) return Math.sign(difference);
  }
  return Math.sign(a.length - b.length);
}

const BITWISE_NAMES = { "&": "bitwise AND", "^": "bitwise XOR", "<<": "shift", ">>": "shift" };

function equalDirectValues(left, right) {
  if (left === right) return true;
  if (typeof left === "number" && typeof right === "number") return left === right;
  if (left instanceof BioSequenceValue && right instanceof BioSequenceValue) {
    return left.kind === right.kind && left.data === right.data;
  }
  if (Array.isArray(left) && Array.isArray(right)) {
    return left.length === right.length && left.every((value, index) => equalDirectValues(value, right[index]));
  }
  if (left instanceof BioTableValue && right instanceof BioTableValue) {
    return equalDirectValues(left.columns, right.columns) && equalDirectValues(left.rows, right.rows);
  }
  if (left instanceof Map && right instanceof Map) {
    return left.size === right.size && [...left].every(([key, value]) => right.has(key) && equalDirectValues(value, right.get(key)));
  }
  if (left instanceof Set && right instanceof Set) {
    return left.size === right.size && [...left].every(value => [...right].some(item => equalDirectValues(value, item)));
  }
  if (left && right && typeof left === "object" && typeof right === "object") {
    const leftKeys = Object.keys(left).sort();
    const rightKeys = Object.keys(right).sort();
    return equalDirectValues(leftKeys, rightKeys)
      && leftKeys.every(key => equalDirectValues(left[key], right[key]));
  }
  return false;
}

/**
 * Public WASM exports and the JavaScript SDK entry point which owns each one.
 * The coverage check compares this map to the built artifact so adding a Rust
 * export without adding its JavaScript API becomes a build failure.
 */
export const WASM_API_COVERAGE = Object.freeze({
  default: "BioLang.create loader",
  init: "BioLang.create loader",
  initSync: "raw loader",
  evaluate: "BioLangSession.run",
  export_variable: "BioLangSession.exportVariable",
  format: "BioLangSession.format",
  import_source: "BioLangSession.import",
  inspect_variable: "BioLangSession.inspectVariable",
  language_completions: "BioLangSession.completions",
  language_diagnostics: "BioLangSession.diagnostics",
  language_signature: "BioLangSession.signature",
  list_builtins: "BioLangSession.builtins/supports",
  list_keywords: "BioLangSession.keywords",
  list_variables: "BioLangSession.variables",
  qc_metrics: "BioLangSession.qcMetrics",
  register_module: "BioLangSession.registerModule",
  register_package: "BioLangSession.registerPackage",
  register_file: "BioLangSession.registerFile",
  unregister_file: "BioLangSession.unregisterFile",
  clear_files: "BioLangSession.clearFiles",
  reset: "BioLangSession.reset",
  runtime_version: "BioLangSession.runtimeVersion",
  build_info: "BioLangSession.buildInfo",
  tokenize: "BioLangSession.tokenize",
  validate_import: "BioLangSession.validateImport",
  transpile_javascript: "BioLangSession.transpileJavaScript",
  WasmSession: "BioLangSession isolated interpreter ownership",
  memory_ran_out: "MemoryError after a WebAssembly trap",
  set_memory_limit: "BioLangWorker memoryLimit",
  memory_held: "BioLangWorker.memory()",
});

export function normalizeRunResult(parsed) {
  return {
    ok: parsed.ok ?? false,
    value: parsed.value ?? null,
    type: parsed.type ?? null,
    output: parsed.output ?? "",
    structured: parsed.structured ?? null,
    results: parsed.results ?? [],
    trace: parsed.trace ?? [],
    error: parsed.error ?? null,
  };
}

/** Shared session implementation for Node and browser WASM loaders. */
/** The private name a package is imported under: `_` doubled and `-`
 * written `_h`, so no two package names share one (`a-b` and `a_b` did). */
export function packageAlias(name) {
  return `__bl_${name.replaceAll("_", "__").replaceAll("-", "_h")}`;
}

export class BioLangSession {
  #wasm;
  #session;
  #activateBridge;
  // Closes what the host holds open for this session.
  #release;
  #builtins;
  // Package name to the functions bound to private names (use()).
  #packagesImported = new Map();
  #disposed;
  #callbacks;
  #callbackHandles;
  #builtinReferences;
  #callbackSequence;
  #callbackBridge;
  #inCallback;
  #valueHost;
  #onOutput;

  constructor(wasm, session = null, activateBridge = () => {}, options = {}, release = () => {}) {
    this.#wasm = wasm;
    if (options.onOutput !== undefined && typeof options.onOutput !== "function") {
      throw new TypeError("onOutput must be a function");
    }
    this.#onOutput = options.onOutput ?? writeOutput;
    // The fallback keeps custom/mock embedders using the old module-level API
    // working. Official builds always expose WasmSession and are isolated.
    this.#session = session ?? (
      typeof wasm.WasmSession === "function" ? new wasm.WasmSession() : wasm
    );
    this.#activateBridge = activateBridge;
    this.#release = release;
    this.#builtins = null;
    this.#disposed = false;
    this.#callbacks = new Map();
    this.#callbackHandles = new WeakMap();
    this.#builtinReferences = new WeakMap();
    this.#callbackSequence = 0;
    this.#inCallback = [];
    this.#valueHost = {};
    Object.assign(this.#valueHost, {
      decode: (value) => decodeBioValue(value, this.#valueHost),
      page: (id, generation, offset, limit) => this.#call(
        () => this.#session.handle_page(id, generation, offset, limit),
      ),
      float64: (id, generation) => this.#call(
        () => this.#session.handle_float64(id, generation),
      ),
      release: (id, generation) => this.#call(
        () => this.#session.release_handle(id, generation),
      ),
      field: (descriptor, name, optional = false) => this.#call(
        () => this.#session.field_value(
          encodeBioValue(descriptor), name, optional, DEFAULT_INLINE_BYTES,
        ),
      ),
    });
    this.#callbackBridge = {
      call: (name, args) => this.#invokeHostCallback(name, args),
    };
    return new Proxy(this, {
      get(target, property) {
        if (property === "then") return undefined;
        if (typeof property !== "string" || hasSdkMember(target, property)) {
          const value = Reflect.get(target, property, target);
          return typeof value === "function" ? value.bind(target) : value;
        }
        const callable = (...args) => target.#callDynamic(property, args);
        target.#builtinReferences.set(callable, bioLangBuiltinName(property));
        return callable;
      },
    });
  }

  #callDynamic(name, args) {
    try {
      const resolved = this.supports(name) ? name : bioLangBuiltinName(name);
      // ncbiGene is the apis package's ncbi_gene, which the engine imports
      // the first time it is called by name.
      const known = this.supports(resolved) || PACKAGE_FUNCTION_NAMES.includes(resolved);
      return this.callValue(known ? resolved : name, args);
    } catch (error) {
      const message = String(error?.message ?? error ?? "");
      if (!/undefined (?:variable|function)/i.test(message)) throw error;
      const suggestion = closestBuiltin(
        bioLangBuiltinName(name),
        [...this.builtins().map((builtin) => builtin.name), ...PACKAGE_FUNCTION_NAMES],
      );
      const suffix = suggestion ? ` Did you mean '${javascriptBuiltinName(suggestion)}'?` : "";
      throw new TypeError(`Unknown BioLang builtin or function '${name}'.${suffix}`, {
        cause: error,
      });
    }
  }

  #call(callback) {
    if (this.#disposed) throw new Error("This BioLang session has been disposed");
    if (this.#inCallback.length) {
      throw new Error("A JavaScript host callback cannot re-enter its BioLang session");
    }
    return this.#callInterop(callback);
  }

  #callInterop(callback) {
    if (this.#disposed) throw new Error("This BioLang session has been disposed");
    const trapped = wasmTrap(this.#wasm);
    if (trapped) throw trapError(trapped, this.#wasm);
    // The Rust fetch hook resolves `window.__blFetch` at call time. Reinstall
    // this session's bridge before every operation so another session cannot
    // silently change its cwd, network policy, or browser file provider.
    this.#activateBridge();
    globalThis.__blCallbacks = this.#callbackBridge;
    try {
      return callback();
    } catch (error) {
      // V8's own stack running out inside the module abandons Rust code
      // halfway just as a trap does, leaving the module's stack pointer
      // where it was: later calls on it would fail for no visible reason.
      const overflowed = error instanceof RangeError && /Maximum call stack size exceeded/i.test(error.message);
      if (overflowed || (typeof WebAssembly !== "undefined" && error instanceof WebAssembly.RuntimeError)) {
        if (this.#wasm) trappedModules.set(this.#wasm, error);
        throw trapError(error, this.#wasm);
      }
      // JavaScript's own limits: the longest string (536,870,888 characters in
      // Node) and the largest buffer.
      if (error instanceof RangeError && /string length|allocation failed|array length/i.test(error.message)) {
        throw new BioLangError(
          "MemoryError",
          `the value is larger than JavaScript can hold (${error.message}); `
            + "keep it in BioLang and take the part you need, with evalValue() or page()",
          null,
          { cause: error },
        );
      }
      // The module throws a BioLang error as an Error carrying its kind;
      // any other Error is JavaScript's own and passes through as it is.
      if (error instanceof Error && !(typeof error.kind === "string" && error.kind)) throw error;
      throw engineError(error);
    }
  }

  #invokeHostCallback(name, rawArguments) {
    const registration = this.#callbacks.get(name);
    if (!registration) throw new Error(`JavaScript host callback '${name}' is not registered`);
    if (this.#inCallback.includes(name)) {
      throw new Error(`Recursive JavaScript host callback '${name}' is not supported`);
    }
    if (this.#inCallback.length >= 32) {
      throw new Error("JavaScript host callbacks exceeded the maximum nesting depth of 32");
    }
    const args = Array.from(rawArguments, (value) => decodeBioValue(value, this.#valueHost));
    validateCallbackArguments(name, args, registration.parameters);
    this.#inCallback.push(name);
    try {
      let result;
      try {
        result = registration.callback(...args);
      } catch (error) {
        throw new Error(
          `JavaScript host callback '${name}' failed: ${String(error?.message ?? error)}`,
          { cause: error },
        );
      }
      if (isPromiseLike(result)) {
        throw new TypeError(
          `JavaScript host callback '${name}' returned a Promise; callbacks must be synchronous`,
        );
      }
      validateCallbackReturn(name, result, registration.returns);
      return encodeBioValue(result);
    } finally {
      this.#inCallback.pop();
      // A callback may legitimately use a different BioLang session. Restore
      // this evaluation's bridges before the interpreter invokes the next
      // callback or performs another read.
      this.#activateBridge();
      globalThis.__blCallbacks = this.#callbackBridge;
    }
  }

  run(source) {
    return normalizeRunResult(JSON.parse(
      this.#call(() => this.#session.evaluate(sourceOf(source))),
    ));
  }

  /** Evaluate source and return actual JavaScript data or a large-value handle. */
  evalValue(source, options = {}) {
    const maximumInlineBytes = options.maximumInlineBytes ?? DEFAULT_INLINE_BYTES;
    const raw = this.#printing(() => this.#call(
      () => this.#session.eval_value(sourceOf(source), maximumInlineBytes),
    ));
    return decodeBioValue(raw, this.#valueHost);
  }

  /** Hand what BioLang printed during `call` to onOutput, even if it failed. */
  #printing(call) {
    try {
      return call();
    } finally {
      const text = this.#disposed || wasmTrap(this.#wasm)
        ? ""
        : (this.#session.take_output?.() ?? "");
      if (text) this.#onOutput(text);
    }
  }

  /** Invoke a BioLang function with marshalled JavaScript arguments. */
  callValue(name, args = [], options = {}) {
    if (!Array.isArray(args)) throw new TypeError("callValue args must be an array");
    const maximumInlineBytes = options.maximumInlineBytes ?? DEFAULT_INLINE_BYTES;
    const prepared = args.map((value) => this.#prepareArgument(value));
    const raw = this.#printing(() => this.#callInterop(
      () => this.#session.call_value(name, encodeBioValue(prepared), maximumInlineBytes),
    ));
    return decodeBioValue(raw, this.#valueHost);
  }

  /** Invoke a BioLang function with explicit named arguments. */
  callNamed(name, positional = [], named = {}, options = {}) {
    if (!Array.isArray(positional)) throw new TypeError("callNamed positional arguments must be an array");
    if (!named || Object.getPrototypeOf(named) !== Object.prototype) {
      throw new TypeError("callNamed named arguments must be an ordinary object");
    }
    const maximumInlineBytes = options.maximumInlineBytes ?? DEFAULT_INLINE_BYTES;
    const preparedPositional = positional.map((value) => this.#prepareArgument(value));
    const preparedNamed = Object.fromEntries(
      Object.entries(named).map(([key, value]) => [key, this.#prepareArgument(value)]),
    );
    const raw = this.#printing(() => this.#callInterop(() => this.#session.call_value_named(
      name,
      encodeBioValue(preparedPositional),
      encodeBioValue(preparedNamed),
      maximumInlineBytes,
    )));
    return decodeBioValue(raw, this.#valueHost);
  }

  /** Call a JavaScript-transpiled BioLang function using BioLang named args. */
  callNamedFunction(callable, positional = [], named = {}) {
    if (typeof callable !== "function") throw new TypeError("callNamedFunction requires a function");
    if (!Array.isArray(positional)) throw new TypeError("callNamedFunction positional arguments must be an array");
    if (!named || Object.getPrototypeOf(named) !== Object.prototype) {
      throw new TypeError("callNamedFunction named arguments must be an ordinary object");
    }
    const parameters = callable.__biolangParameters;
    if (!Array.isArray(parameters)) throw new TypeError("function has no BioLang parameter metadata");
    const args = positional.slice();
    for (const [name, value] of Object.entries(named)) {
      const index = parameters.indexOf(name);
      if (index < 0) throw new TypeError(`unknown named argument '${name}'`);
      while (args.length <= index) args.push(undefined);
      args[index] = value;
    }
    return callable(...args);
  }

  /** Preserve BioLang's overloaded `+` semantics in direct JavaScript. */
  addValues(left, right) {
    if (Array.isArray(left) && Array.isArray(right)) return left.concat(right);
    if (typeof left === "string" && typeof right === "string") return left + right;
    if (isNumeric(left) && isNumeric(right)) {
      return integerArithmetic(left, right, (a, b) => a + b, "+") ?? Number(left) + Number(right);
    }
    if (left instanceof BioSequenceValue && right instanceof BioSequenceValue && left.kind === right.kind) {
      return new BioSequenceValue(left.kind, left.data + right.data);
    }
    throw new TypeError(`cannot add ${directValueType(left)} and ${directValueType(right)}`);
  }

  /** BioLang's `*`: numbers (Ints stay exact), or a string repeated n times. */
  multiplyValues(left, right) {
    if (isNumeric(left) && isNumeric(right)) {
      return integerArithmetic(left, right, (a, b) => a * b, "*") ?? Number(left) * Number(right);
    }
    const [text, times] = typeof left === "string" ? [left, right] : [right, left];
    if (typeof text === "string" && isNumeric(times) && Number.isInteger(Number(times)) && times >= 0) {
      return text.repeat(Number(times));
    }
    throw new TypeError(`cannot apply '*' to ${directValueType(left)} and ${directValueType(right)}`);
  }

  /** BioLang's `/`: JavaScript's, except that dividing by zero is an error, not Infinity. */
  divide(left, right) {
    if (!isNumeric(left) || !isNumeric(right)) {
      throw new TypeError(`cannot apply '/' to ${directValueType(left)} and ${directValueType(right)}`);
    }
    if (Number(right) === 0) throw new RangeError("division by zero");
    return Number(left) / Number(right);
  }

  /** BioLang's `-`: numbers only, Ints exact up to 64 bits. */
  subtractValues(left, right) {
    requireNumbers("-", left, right);
    return integerArithmetic(left, right, (a, b) => a - b, "-") ?? Number(left) - Number(right);
  }

  /** BioLang's `%`: the remainder takes the sign of the left side; `% 0` on Ints is an error. */
  moduloValues(left, right) {
    requireNumbers("%", left, right);
    if (isInteger(left) && isInteger(right)) {
      if (BigInt(right) === 0n) throw new RangeError("modulo by zero");
      return exactInt(BigInt(left) % BigInt(right));
    }
    return Number(left) % Number(right);
  }

  /** BioLang's `**`: an Int to a power of 0 or more is an exact Int, else a Float. */
  powerValues(left, right) {
    if (!isNumeric(left) || !isNumeric(right)) {
      throw new TypeError(`cannot exponentiate ${directValueType(left)} and ${directValueType(right)}`);
    }
    if (isInteger(left) && isInteger(right) && BigInt(right) >= 0n) {
      const base = BigInt(left);
      const exponent = BigInt(right);
      // BioLang takes the exponent as a 32-bit count; any base past ±1
      // overflows 64 bits long before 64.
      if (exponent > 4294967295n) throw overflow("**");
      if ((base > 1n || base < -1n) && exponent > 63n) throw overflow("**");
      return int64(base ** exponent, "**");
    }
    return Number(left) ** Number(right);
  }

  /** BioLang's `&`, `^`, `<<` and `>>`: 64-bit Ints (JavaScript's operators use 32 bits). */
  bitwiseValues(operator, left, right) {
    if (!isInteger(left) || !isInteger(right)) {
      throw new TypeError(
        `cannot ${BITWISE_NAMES[operator]} ${directValueType(left)} and ${directValueType(right)}`,
      );
    }
    const a = BigInt(left);
    const b = BigInt(right);
    switch (operator) {
      case "&": return exactInt(a & b);
      case "^": return exactInt(a ^ b);
      case "<<":
      case ">>":
        // Shifting by 64 or more, or by a negative amount, is an error;
        // bits shifted out of 64 are dropped.
        if (b < 0n || b >= 64n) throw overflow(operator);
        return exactInt(BigInt.asIntN(64, operator === "<<" ? a << b : a >> b));
      default: throw new TypeError(`unknown bitwise operator ${operator}`);
    }
  }

  /**
   * BioLang's `<`, `>`, `<=` and `>=`: anything compared with nil is false,
   * a one-or-more-item list compares as its first item, and only numbers
   * with numbers or strings with strings can be compared.
   */
  compareValues(operator, left, right) {
    if (left === null || left === undefined || right === null || right === undefined) return false;
    if (Array.isArray(left) && left.length > 0) left = left[0];
    if (Array.isArray(right) && right.length > 0) right = right[0];
    let order;
    if (isNumeric(left) && isNumeric(right)) {
      if (left < right) order = -1;
      else if (left > right) order = 1;
      else if (left == right) order = 0;
      else return false; // NaN
    } else if (typeof left === "string" && typeof right === "string") {
      order = compareText(left, right);
    } else {
      throw new TypeError(`cannot compare ${directValueType(left)} and ${directValueType(right)}`);
    }
    switch (operator) {
      case "<": return order < 0;
      case ">": return order > 0;
      case "<=": return order <= 0;
      case ">=": return order >= 0;
      default: throw new TypeError(`unknown comparison ${operator}`);
    }
  }

  /** The items `[...value]` puts in a list: those of a List, Set or Range. */
  spreadItems(value) {
    if (Array.isArray(value)) return value;
    if (value instanceof Set) return [...value];
    if (value instanceof BioRangeValue) {
      const start = Number(value.start);
      const end = Number(value.end) + (value.inclusive ? 1 : 0);
      if (end - start > 10_000_000) {
        throw new RangeError(
          `range too large to materialize (${end - start} elements). Use a stream or reduce the range. Max: 10,000,000 elements.`,
        );
      }
      return Array.from({ length: Math.max(0, end - start) }, (_, index) => exactInt(BigInt(start + index)));
    }
    const hint = typeof value === "string"
      ? ": use chars(s) for its characters"
      : value instanceof Map || isPlainObject(value)
        ? ": spread a record into a record, {...r}, or use keys(r) or values(r)"
        : "";
    throw new TypeError(
      `cannot spread ${directValueType(value)} into a list; \`...\` takes a List, Set or Range${hint}`,
    );
  }

  /**
   * BioLang's `in`: a list or set item by value, a substring, a record or
   * map key, or an Int in a range.
   */
  containsValue(container, item) {
    if (Array.isArray(container)) return container.some((value) => equalDirectValues(value, item));
    if (container instanceof Set) return [...container].some((value) => equalDirectValues(value, item));
    if (typeof container === "string") return typeof item === "string" && container.includes(item);
    if (container instanceof Map) return typeof item === "string" && container.has(item);
    if (container instanceof BioRangeValue) {
      if (!isInteger(item)) return false;
      return item >= container.start && (container.inclusive ? item <= container.end : item < container.end);
    }
    if (isPlainObject(container)) return typeof item === "string" && Object.hasOwn(container, item);
    throw new TypeError(`'in' not supported for ${directValueType(container)}`);
  }

  /**
   * Whether BioLang counts a value as true: nil, false, 0, and an empty
   * string, list, record or table are false. (JavaScript counts [] and {} as true.)
   */
  truthy(value) {
    if (value === null || value === undefined) return false;
    if (["boolean", "number", "bigint", "string"].includes(typeof value)) return Boolean(value);
    if (Array.isArray(value)) return value.length > 0;
    if (value instanceof Map || value instanceof Set) return value.size > 0;
    if (Object.getPrototypeOf(value) === Object.prototype) return Object.keys(value).length > 0;
    return this.callValue("bool", [value]);
  }

  /** BioLang's `++`: two lists, two strings, or two sequences of one kind. */
  concatValues(left, right) {
    if (Array.isArray(left) && Array.isArray(right)) return left.concat(right);
    if (typeof left === "string" && typeof right === "string") return left + right;
    if (left instanceof BioSequenceValue && right instanceof BioSequenceValue && left.kind === right.kind) {
      return new BioSequenceValue(left.kind, left.data + right.data);
    }
    throw new TypeError(
      `cannot concatenate ${directValueType(left)} and ${directValueType(right)} (++ requires matching types)`,
    );
  }

  /** Preserve structural BioLang equality rather than JavaScript identity. */
  equalValues(left, right) {
    return equalDirectValues(left, right);
  }

  /** Preserve BioLang indexing, including negative list/string indices. */
  indexValue(target, index) {
    if (typeof index === "bigint") index = Number(index);
    if (typeof index === "number" && Number.isInteger(index)) {
      const length = target instanceof BioTableValue
        ? target.length
        : target instanceof BioSequenceValue || target instanceof BioQualityValue
          ? target.length
          : Array.isArray(target) || typeof target === "string"
            ? target.length
            : null;
      if (length !== null) {
        const resolved = index < 0 ? length + index : index;
        if (resolved < 0 || resolved >= length) {
          throw new RangeError(`index ${resolved} out of bounds (len ${length})`);
        }
        if (target instanceof BioTableValue) return target.toRows()[resolved];
        if (target instanceof BioSequenceValue) return [...target.data][resolved];
        if (target instanceof BioQualityValue) return target.data[resolved];
        return [...target][resolved];
      }
    }
    if (typeof index === "string") {
      if (target instanceof BioTableValue) return target.column(index);
      if (target && typeof target === "object" && Object.hasOwn(target, index)) return target[index];
    }
    throw new TypeError(`cannot index ${directValueType(target)} with ${directValueType(index)}`);
  }

  /** Format a value exactly as a BioLang f-string field would. */
  formatValue(value, spec = "") {
    return this.#callInterop(() => this.#session.format_value(encodeBioValue(value), spec));
  }

  #prepareArgument(value) {
    if (typeof value === "function") {
      const builtin = this.#builtinReferences.get(value);
      if (builtin && this.supports(builtin)) {
        return this.getValue(builtin, { maximumInlineBytes: 0 });
      }
      let handle = this.#callbackHandles.get(value);
      if (handle) return handle;
      const name = `__js_callback_${++this.#callbackSequence}`;
      handle = this.registerFunction(name, {
        minimumArguments: value.length,
        maximumArguments: value.length,
      }, value);
      this.#callbackHandles.set(value, handle);
      return handle;
    }
    if (Array.isArray(value)) return value.map((item) => this.#prepareArgument(item));
    if (value && Object.getPrototypeOf(value) === Object.prototype) {
      return Object.fromEntries(
        Object.entries(value).map(([key, item]) => [key, this.#prepareArgument(item)]),
      );
    }
    return value;
  }

  /** Define a BioLang variable without serializing it into source code. */
  setValue(name, value) {
    this.#call(() => this.#session.set_value(name, encodeBioValue(value)));
    return ref(name);
  }

  /** Read a BioLang variable as JavaScript data or a large-value handle. */
  getValue(name, options = {}) {
    const maximumInlineBytes = options.maximumInlineBytes ?? DEFAULT_INLINE_BYTES;
    const raw = this.#call(() => this.#session.get_value(name, maximumInlineBytes));
    return decodeBioValue(raw, this.#valueHost);
  }

  /** Register a synchronous, session-local JavaScript function for BioLang. */
  registerFunction(name, options, callback) {
    if (typeof options === "function") {
      callback = options;
      options = {};
    }
    options ??= {};
    if (typeof callback !== "function") throw new TypeError("registerFunction requires a callback");
    if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(name)) {
      throw new TypeError(`'${name}' is not a valid BioLang identifier`);
    }
    // Auto-generated callback names cannot collide with user-facing builtins
    // and may be registered while another callback is active. Avoid a
    // re-entrant catalog lookup here; Rust still rejects any real collision.
    if (!name.startsWith("__js_callback_") && this.supports(name)) {
      throw new Error(`Cannot replace BioLang builtin '${name}'`);
    }
    const parameters = options.parameters ?? null;
    if (parameters != null && !Array.isArray(parameters)) {
      throw new TypeError("callback parameters must be an array of BioLang type names");
    }
    parameters?.forEach((type, index) => validateCallbackType(type, `parameters[${index}]`));
    validateCallbackType(options.returns ?? "Any", "returns");
    const inferred = parameters?.length ?? callback.length;
    const minimumArguments = options.minimumArguments ?? inferred;
    const maximumArguments = options.variadic
      ? 0xffffffff
      : (options.maximumArguments ?? inferred);
    if (!Number.isSafeInteger(minimumArguments) || minimumArguments < 0) {
      throw new RangeError("minimumArguments must be a non-negative safe integer");
    }
    if (!Number.isSafeInteger(maximumArguments) || maximumArguments < minimumArguments) {
      throw new RangeError("maximumArguments must be a safe integer at least minimumArguments");
    }
    this.#callInterop(() => this.#session.register_host_function(
      name,
      minimumArguments,
      maximumArguments,
    ));
    this.#callbacks.set(name, {
      callback,
      parameters,
      returns: options.returns ?? "Any",
    });
    // Returning the function as a session handle lets direct calls place it
    // inside ordinary JavaScript argument structures without source strings:
    // callValue("map", [[1, 2], callbackHandle]).
    const raw = this.#callInterop(() => this.#session.get_value(name, 0));
    return decodeBioValue(raw, this.#valueHost);
  }

  define(name, value) {
    const result = this.run(program(let_(name, value)));
    if (!result.ok) throw new BioLangError(null, result.error || `Cannot define ${name}`);
    return ref(name);
  }

  ref(name) { return ref(name); }

  invoke(name, ...args) { return this.run(call(name, ...args)); }

  csvExpression(path, options) { return tableFromCsv(path, options); }
  tableExpression(rows) { return tableValue(rows); }
  sequence(value, kind = "dna") { return sequenceValue(value, kind); }
  matrixExpression(value) { return matrixValue(value); }

  reset() {
    this.#call(() => this.#session.reset());
    this.#packagesImported.clear();
    this.#builtins = null;
    this.#callbacks.clear();
    this.#callbackHandles = new WeakMap();
    this.#callbackSequence = 0;
  }

  builtins() {
    this.#builtins ??= JSON.parse(this.#call(() => this.#wasm.list_builtins()))
      .sort((left, right) => left.name.localeCompare(right.name));
    return this.#builtins.slice();
  }

  supports(name) {
    return this.builtins().some((builtin) => builtin.name === name);
  }

  variables() {
    return JSON.parse(this.#call(() => this.#session.list_variables()));
  }

  inspectVariable(name, options = {}) {
    const offset = options.offset ?? 0;
    const limit = options.limit ?? 100;
    return JSON.parse(this.#call(
      () => this.#session.inspect_variable(name, offset, limit),
    ));
  }

  exportVariable(name, options = {}) {
    const format = options.format ?? "json";
    const maximumBytes = options.maximumBytes ?? 64 * 1024 * 1024;
    return this.#call(
      () => this.#session.export_variable(name, format, maximumBytes),
    );
  }

  registerModule(path, source) {
    this.#call(() => this.#session.register_module(path, source));
  }

  /**
   * Register a package bundle: a whole package as JSON (text or an object)
   * with its name, version, the BioLang it needs, the capabilities it
   * declares and its modules' sources. `use(name)` and `import` then find
   * it, and its code runs with only the capabilities it declares.
   * Registering the same name again replaces it. Returns the name.
   */
  registerPackage(bundle) {
    const text = typeof bundle === "string" ? bundle : JSON.stringify(bundle);
    let name;
    try {
      name = this.#call(() => this.#session.register_package(text));
    } catch (error) {
      // The engine refuses a bundle with a message alone.
      if (typeof error === "string") throw new BioLangError("PackageError", error);
      if (error instanceof BioLangError && error.kind === null) {
        throw new BioLangError("PackageError", error.message, error.hint, { cause: error });
      }
      throw error;
    }
    this.#packagesImported.delete(name);
    return name;
  }

  /**
   * A BioLang package, its functions as methods: `session.use("pgx").star(calls)`.
   * A registered bundle, or `apis`. It is imported the first time one of
   * its functions is called; `functions()` lists them.
   */
  use(name) {
    if (typeof name !== "string" || !/^[a-z][a-z0-9_-]{0,63}$/.test(name)) {
      throw new TypeError(`'${name}' is not a package name: lowercase letters, digits, '_' and '-', starting with a letter`);
    }
    const alias = packageAlias(name);
    // The session calls plain names only, so each function is bound once to
    // a private variable of its own: __bl_pgx_fstar. An alias never holds
    // `_f`, so no package's alias or function can share that name.
    const imported = () => {
      if (!this.#packagesImported.has(name)) {
        this.evalValue(`import "${name}" as ${alias}`);
        this.#packagesImported.set(name, new Set());
      }
      return alias;
    };
    const bound = (fn) => {
      imported();
      if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(fn)) throw new TypeError(`'${fn}' is not a function name`);
      const functionsBound = this.#packagesImported.get(name);
      const local = `${alias}_f${fn}`;
      if (!functionsBound.has(fn)) {
        this.evalValue(`let ${local} = ${alias}.${fn}\nnil`);
        functionsBound.add(fn);
      }
      return local;
    };
    const functions = () => {
      const a = imported();
      return this.evalValue(`${a} |> keys() |> filter(|k| type(${a}[k]) == "Function")`);
    };
    return new Proxy(Object.freeze({ name }), {
      get: (target, property) => {
        if (property === "name") return name;
        if (property === "functions") return functions;
        if (typeof property !== "string" || property === "then") return undefined;
        return (...args) => this.callValue(bound(property), args);
      },
    });
  }

  /**
   * Make a file readable at `path` by readers that need bytes (read_sav,
   * read_dta, read_excel, excel_sheets, read_pzfx). There is no filesystem in
   * the browser; this is how a page hands over an uploaded file. Files are
   * shared by every session of this module.
   */
  registerFile(path, bytes) {
    const data = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
    this.#call(() => this.#wasm.register_file(path, data));
  }

  unregisterFile(path) {
    this.#call(() => this.#wasm.unregister_file(path));
  }

  clearFiles() {
    this.#call(() => this.#wasm.clear_files());
  }

  runtimeVersion() {
    return typeof this.#wasm.runtime_version === "function"
      ? this.#call(() => this.#wasm.runtime_version())
      : null;
  }

  /** What the WASM module was built with: its version, builtin groups, extras and builtin count. */
  buildInfo() {
    return typeof this.#wasm.build_info === "function"
      ? JSON.parse(this.#call(() => this.#wasm.build_info()))
      : null;
  }

  formatSource(source, indent = 4) {
    return this.#call(() => this.#wasm.format(source, indent));
  }

  tokenize(source) {
    return JSON.parse(this.#call(() => this.#wasm.tokenize(source)));
  }

  /** The language's reserved words, from the lexer. */
  keywords() {
    return JSON.parse(this.#call(() => this.#wasm.list_keywords()));
  }

  diagnostics(source) {
    return JSON.parse(this.#call(() => this.#wasm.language_diagnostics(source)));
  }

  completions(prefix = "") {
    return JSON.parse(this.#call(() => this.#wasm.language_completions(prefix)));
  }

  signature(name) {
    return JSON.parse(this.#call(() => this.#wasm.language_signature(name)));
  }

  transpileJavaScript(source) {
    const result = JSON.parse(this.#call(() => this.#wasm.transpile_javascript(source)));
    if (!result.ok) throw new BioLangError(null, result.error || "Cannot translate BioLang to JavaScript");
    return result.source;
  }

  import(source, format, filename = "input") {
    return JSON.parse(this.#call(() => this.#wasm.import_source(source, format, filename)));
  }

  validateImport(source, options = {}) {
    return JSON.parse(this.#call(
      () => this.#wasm.validate_import(source, options.notebook ?? false),
    ));
  }

  qcMetrics(kind, text) {
    return JSON.parse(this.#call(() => this.#wasm.qc_metrics(kind, text)));
  }

  async connectSomer(options) {
    const { SomerClient } = options.client
      ? { SomerClient: null }
      : await import("@somer/client");
    const client = options.client ?? new SomerClient(options);
    const { SomerExecutor } = await import("./somer.js");
    return new SomerExecutor(client);
  }

  get raw() {
    return this.#wasm;
  }

  /** Release the Rust interpreter owned by this wrapper. */
  dispose() {
    if (this.#disposed) return;
    this.#disposed = true;
    this.#builtins = null;
    this.#callbacks.clear();
    this.#release();
    const session = this.#session;
    const wasm = this.#wasm;
    // wasm-bindgen cannot take ownership of a Rust class while one of its
    // methods is still borrowed. `dispose()` can be reached from a synchronous
    // host callback, so release on the next microtask after that WASM frame has
    // returned instead of panicking inside `WasmSession.free()`.
    queueMicrotask(() => {
      // Nothing more runs in a module that trapped, not even its free; this
      // also takes the session out of wasm-bindgen's FinalizationRegistry.
      if (wasmTrap(wasm)) {
        try { session.__destroy_into_raw?.(); } catch { /* already detached */ }
        return;
      }
      try {
        session.free?.();
      } catch {
        // A trapped WASM call can leave wasm-bindgen's receiver borrow set.
        // The wrapper is already unusable and detached at this point; retain
        // the Rust allocation rather than turning cleanup into an uncaught
        // microtask exception that terminates the host process.
      }
    });
  }
}

function bioLangBuiltinName(name) {
  // read10x is read_10x: a capital cannot say where the _ before a digit was.
  return name
    .replace(/^read10x/, "read_10x")
    .replace(/[A-Z]/g, (letter) => `_${letter.toLowerCase()}`);
}

function hasSdkMember(target, property) {
  let owner = target;
  while (owner && owner !== Object.prototype) {
    if (Object.prototype.hasOwnProperty.call(owner, property)) return true;
    owner = Object.getPrototypeOf(owner);
  }
  return false;
}

function javascriptBuiltinName(name) {
  return name.replace(/_([a-z0-9])/g, (_, character) => character.toUpperCase());
}

function validateCallbackArguments(name, args, parameters) {
  if (!parameters) return;
  for (let index = 0; index < Math.min(args.length, parameters.length); index += 1) {
    if (!matchesBioType(args[index], parameters[index])) {
      throw new TypeError(
        `JavaScript host callback '${name}' argument ${index + 1} must be ${parameters[index]}`,
      );
    }
  }
}

function closestBuiltin(name, candidates) {
  let closest = null;
  let distance = Number.POSITIVE_INFINITY;
  for (const candidate of candidates) {
    const current = editDistance(name, candidate);
    if (current < distance || (current === distance && candidate < closest)) {
      closest = candidate;
      distance = current;
    }
  }
  return distance <= Math.max(2, Math.floor(name.length / 3)) ? closest : null;
}

function editDistance(left, right) {
  let previous = Array.from({ length: right.length + 1 }, (_, index) => index);
  for (let leftIndex = 0; leftIndex < left.length; leftIndex += 1) {
    const current = [leftIndex + 1];
    for (let rightIndex = 0; rightIndex < right.length; rightIndex += 1) {
      current.push(Math.min(
        current[rightIndex] + 1,
        previous[rightIndex + 1] + 1,
        previous[rightIndex] + (left[leftIndex] === right[rightIndex] ? 0 : 1),
      ));
    }
    previous = current;
  }
  return previous[right.length];
}

function validateCallbackReturn(name, value, expected) {
  if (!matchesBioType(value, expected)) {
    throw new TypeError(`JavaScript host callback '${name}' must return ${expected}`);
  }
}

function matchesBioType(value, expected = "Any") {
  const type = String(expected).toLowerCase();
  if (type === "any") return true;
  if (type === "nil") return value == null;
  if (type === "bool" || type === "boolean") return typeof value === "boolean";
  if (type === "str" || type === "string") return typeof value === "string";
  if (type === "int" || type === "integer") {
    return typeof value === "bigint" || (typeof value === "number" && Number.isInteger(value));
  }
  if (type === "float" || type === "number") return typeof value === "number";
  if (type === "numeric") return typeof value === "number" || typeof value === "bigint";
  if (type === "list") return Array.isArray(value);
  if (type === "record") {
    return value != null && typeof value === "object" && !Array.isArray(value);
  }
  if (type === "table") return value instanceof BioTableValue || value instanceof BioValueHandle;
  if (type === "matrix" || type === "sparsematrix") {
    return value instanceof BioMatrixValue || value instanceof BioValueHandle;
  }
  if (["dna", "rna", "protein"].includes(type)) {
    return value instanceof BioSequenceValue && value.kind === type;
  }
  if (type === "sequence") return value instanceof BioSequenceValue;
  if (type === "quality") return value instanceof BioQualityValue;
  return false;
}

const CALLBACK_TYPES = new Set([
  "any", "nil", "bool", "boolean", "str", "string", "int", "integer",
  "float", "number", "numeric", "list", "record", "table", "matrix",
  "sparsematrix", "dna", "rna", "protein", "sequence", "quality",
]);

function validateCallbackType(value, option) {
  if (typeof value !== "string" || !CALLBACK_TYPES.has(value.toLowerCase())) {
    throw new TypeError(`callback ${option} is not a supported BioLang type`);
  }
}
