// The BioLang class: a session of the engine, over the native module (its
// spec is src/NativeBioLang.ts). Kept apart from src/index.ts, which finds
// the module in React Native, so it can be tested with any object that
// speaks the same spec.

import { BUILTIN_METHODS, type BioLangBuiltins } from './builtins.g';
import { PACKAGE_METHODS, type BioLangPackages } from './packages.g';
import { BioOpaqueValue, BioTableValue, type BioJsValue } from './values';
import { decodeResult, encode, type WireResult } from './wire';

/** The C interface version this package speaks. */
export const INTERFACE_VERSION = 1;

/** What the native module must offer; src/NativeBioLang.ts is its spec. */
export interface BioLangNative {
  /** The engine's version. */
  version(): string;
  /** The C interface version the library speaks. */
  interfaceVersion(): number;
  /** Opens a session and gives its number; 0 when it could not. */
  open(): number;
  /** Closes a session. */
  close(session: number): number;
  /** Runs source; the result is JSON text. */
  evaluate(session: number, source: string): string;
  /** Calls a function by name, with its arguments as a JSON list. */
  callFunction(session: number, name: string, args: string): string;
  /** Reads a session variable, as JSON text. */
  getVariable(session: number, name: string): string;
  /** Defines a session variable from JSON text. */
  setVariable(session: number, name: string, value: string): string;
  /** Registers a package bundle (JSON text); absent from a module before 1.10. */
  registerPackage?(session: number, bundle: string): string;
  /** evaluate on a thread of its own. */
  evaluateAsync(session: number, source: string): Promise<string>;
  /** callFunction on a thread of its own. */
  callFunctionAsync(session: number, name: string, args: string): Promise<string>;
  /** Asks the session's running call to stop. */
  interrupt(session: number): number;
  /** Frees a value the session keeps under a handle; 0 when it did. */
  releaseHandle(session: number, handle: number): number;
}

/** What BioLang.create() and run() can be given. */
export interface BioLangOptions {
  /**
   * Receives what BioLang prints during evalValue, callValue, the builtin
   * methods and their async forms, once each call returns. Without one it
   * goes to console.log. run() and runAsync() return it instead.
   */
  onOutput?: (text: string) => void;
}

/** What run() and runAsync() give back. */
export interface RunResult {
  /** True when the source ran to its end. */
  ok: boolean;
  /** The value of the last expression; null when the run failed. */
  value: BioJsValue;
  /** What the run printed. */
  output: string;
  /** Why it failed, or null. */
  error: { kind: string; message: string } | null;
}

/** A BioLang error: its kind (NameError, TypeError, Interrupted...) and message. */
export class BioLangError extends Error {
  /** The error's kind: NameError, TypeError, Interrupted... */
  readonly kind: string;
  /** What the call printed before it failed. */
  readonly output: string;

  /** An error of this kind and message; the package makes these from the engine's errors. */
  constructor(kind: string, message: string, output = '') {
    // A message from evaluation already starts with its kind.
    super(message.startsWith(`${kind}:`) ? message : `${kind}: ${message}`);
    this.name = 'BioLangError';
    this.kind = kind;
    this.output = output;
  }
}

/**
 * A BioLang session: variables and functions persist across calls. Every
 * builtin is also a method (src/builtins.g.ts): `bl.gcContent(dna('ATGC'))`
 * is `bl.callValue('gc_content', [dna('ATGC')])`. The functions of the
 * bundled apis package are methods of `bl.apis` (src/packages.g.ts):
 * `bl.apis.ncbiGene('TP53')`.
 *
 * evalValue, callValue, run and the builtin methods run on the JavaScript
 * thread and return when the engine does. Their Async forms run on a thread
 * of their own and can be stopped with interrupt().
 */
export class BioLang {
  private readonly _native: BioLangNative;
  private _id: number;
  private readonly _onOutput: (text: string) => void;

  /** A session on `native`. Apps call BioLang.create() from the package instead. */
  constructor(native: BioLangNative, options: BioLangOptions = {}) {
    const spoken = native.interfaceVersion();
    if (spoken !== INTERFACE_VERSION) {
      throw new Error(`the BioLang library speaks interface ${spoken}; @biolang/react-native speaks ${INTERFACE_VERSION}`);
    }
    const session = native.open();
    if (!session) throw new Error('the BioLang engine could not open a session');
    this._native = native;
    this._id = session;
    this._onOutput = options.onOutput ?? printToConsole;
  }

  /** The session's number in the library. */
  get session(): number {
    return this._id;
  }

  /** True once dispose() has run. */
  get disposed(): boolean {
    return this._id === 0;
  }

  /** The engine's version, such as "1.9.0". */
  runtimeVersion(): string {
    return this._native.version();
  }

  private _current(): number {
    if (this._id === 0) throw new Error('this BioLang session was disposed');
    return this._id;
  }

  private _value(result: WireResult): BioJsValue {
    if (result.output) this._onOutput(result.output);
    if (!result.ok) {
      throw new BioLangError(result.error?.kind ?? 'Error', result.error?.message ?? '', result.output);
    }
    return result.value;
  }

  private _args(args: readonly unknown[]): string {
    return `[${args.map((arg) => encode(arg)).join(',')}]`;
  }

  /** Runs BioLang source and gives the last expression's value; throws a BioLangError when it fails. */
  evalValue(source: string): BioJsValue {
    return this._value(decodeResult(this._native.evaluate(this._current(), String(source))));
  }

  /** Calls a builtin, or a function the session defined, by name. */
  callValue(name: string, args: readonly unknown[] = []): BioJsValue {
    const encoded = this._args(args);
    return this._value(decodeResult(this._native.callFunction(this._current(), name, encoded)));
  }

  /** Runs BioLang source and reports how it went, without throwing for a BioLang error. */
  run(source: string): RunResult {
    return toRun(decodeResult(this._native.evaluate(this._current(), String(source))));
  }

  /** evalValue on a thread of its own: interrupt() stops it with kind "Interrupted". */
  async evalValueAsync(source: string): Promise<BioJsValue> {
    return this._value(decodeResult(await this._native.evaluateAsync(this._current(), String(source))));
  }

  /** callValue on a thread of its own: interrupt() stops it. */
  async callValueAsync(name: string, args: readonly unknown[] = []): Promise<BioJsValue> {
    const encoded = this._args(args);
    return this._value(decodeResult(await this._native.callFunctionAsync(this._current(), name, encoded)));
  }

  /** run on a thread of its own: interrupt() stops it. */
  async runAsync(source: string): Promise<RunResult> {
    return toRun(decodeResult(await this._native.evaluateAsync(this._current(), String(source))));
  }

  /**
   * Asks the session's running async call to stop: it fails with kind
   * "Interrupted" at its next statement or function call, and the session
   * stays usable. Does nothing when no call is running.
   */
  interrupt(): void {
    if (this._id !== 0) this._native.interrupt(this._id);
  }

  /** A session variable's value. */
  getValue(name: string): BioJsValue {
    return this._value(decodeResult(this._native.getVariable(this._current(), name)));
  }

  /**
   * Registers a package bundle: a whole package as JSON (text or an object)
   * with its name, version, the BioLang it needs, the capabilities it
   * declares and its modules' sources. use(name) and `import` then find it,
   * and its code runs with only the capabilities it declares. Registering
   * the same name again replaces it. Gives the package's name; throws a
   * BioLangError of kind "PackageError" for a bundle that is not valid or
   * needs a newer BioLang.
   */
  registerPackage(bundle: string | PackageBundle): string {
    const text = typeof bundle === 'string' ? bundle : JSON.stringify(bundle);
    if (!this._native.registerPackage) {
      throw new BioLangError('PackageError', 'this BioLang native module is older than package bundles (1.10)', '');
    }
    const name = this._value(decodeResult(this._native.registerPackage(this._current(), text))) as string;
    // Registered again, the code is new: import it afresh.
    importedPackages.get(this)?.delete(name);
    return name;
  }

  /**
   * A BioLang package, its functions as methods: `bl.use('pgx').star(calls)`.
   * A registered bundle, or `apis`. It is imported the first time one of its
   * functions is called; functions() lists them.
   */
  use(name: string): BioLangPackage {
    if (typeof name !== 'string' || !/^[a-z][a-z0-9_-]{0,63}$/.test(name)) {
      throw new TypeError(`'${name}' is not a package name: lowercase letters, digits, '_' and '-', starting with a letter`);
    }
    return new Proxy(Object.freeze({ name }), {
      get: (_target, property) => {
        if (property === 'name') return name;
        if (property === 'functions') {
          return (): string[] => {
            const alias = importPackage(this, name);
            return this.evalValue(`${alias} |> keys() |> filter(|k| type(${alias}[k]) == "Function")`) as string[];
          };
        }
        if (typeof property !== 'string' || property === 'then') return undefined;
        return (...args: unknown[]): BioJsValue => this.callValue(`${importPackage(this, name)}.${property}`, args);
      },
    }) as unknown as BioLangPackage;
  }

  /** Defines a session variable. */
  setValue(name: string, value: unknown): void {
    const encoded = encode(value);
    this._value(decodeResult(this._native.setVariable(this._current(), name, encoded)));
  }

  /**
   * Lets the session forget a value it gave out as a BioOpaqueValue, freeing
   * it before dispose() would. Using the value afterwards, or releasing it
   * again, fails with kind "ArgumentError".
   */
  release(value: BioOpaqueValue): void {
    const session = this._current();
    if (!(value instanceof BioOpaqueValue)) throw new TypeError('BioLang: release takes a BioOpaqueValue');
    if (value.handle === null || value.handle <= 0 || this._native.releaseHandle(session, value.handle) !== 0) {
      throw new BioLangError('ArgumentError', `no value with handle ${value.handle} in this session`);
    }
  }

  /**
   * Releases every BioOpaqueValue in a value: a batch of variants or
   * reads from streamTake(), an array, an object, a Map or a table. Returns how many it
   * released, and passes over those that were released before.
   */
  releaseAll(value: unknown): number {
    const session = this._current();
    let released = 0;
    const walk = (item: unknown): void => {
      if (item instanceof BioOpaqueValue) {
        if (item.handle !== null && item.handle > 0 && this._native.releaseHandle(session, item.handle) === 0) released += 1;
      } else if (item instanceof BioTableValue) {
        item.rows.forEach(walk);
      } else if (Array.isArray(item) || item instanceof Set || item instanceof Map) {
        for (const inner of item instanceof Map ? item.values() : item) walk(inner);
      } else if (item !== null && typeof item === 'object' && !ArrayBuffer.isView(item)) {
        Object.values(item).forEach(walk);
      }
    };
    walk(value);
    return released;
  }

  /** Closes the session and frees its engine state. Disposing again does nothing. */
  dispose(): void {
    const session = this._id;
    this._id = 0;
    if (session !== 0) this._native.close(session);
  }
}

// eslint-disable-next-line @typescript-eslint/no-empty-object-type, @typescript-eslint/no-unsafe-declaration-merging
export interface BioLang extends BioLangBuiltins, BioLangPackages {}

// console.log, found at run time (the package compiles without DOM or Node types).
function printToConsole(text: string): void {
  (globalThis as { console?: { log(text: string): void } }).console?.log(text.replace(/\n$/, ''));
}

function toRun(result: WireResult): RunResult {
  return { ok: result.ok, value: result.value, output: result.output, error: result.error };
}

// The builtin methods, on the prototype: each calls its builtin by name. An
// optional argument left undefined is not given; past the required ones,
// trailing undefined arguments are left off.
for (const [method, builtin, required, most] of BUILTIN_METHODS) {
  Object.defineProperty(BioLang.prototype, method, {
    configurable: true,
    writable: true,
    enumerable: false,
    value: function (this: BioLang, ...args: unknown[]): BioJsValue {
      let count = most < 0 ? args.length : Math.min(args.length, most);
      while (count > required && args[count - 1] === undefined) count--;
      return this.callValue(builtin, args.slice(0, count));
    },
  });
}

// The bundled packages' methods, on a property of the prototype per package
// (bl.apis). The first call in a session imports the package under a private
// name, __bl_apis, which keeps the session's own variables apart; then each
// method calls '__bl_apis.ncbi_gene' by name, as the builtin methods do.
const importedPackages = new WeakMap<BioLang, Set<string>>();
const packageObjects = new WeakMap<BioLang, Map<string, object>>();

/** The private name a package is imported under: `_` doubled and `-` written
 * `_h`, so no two package names share one (`a-b` and `a_b` did). */
export function packageAlias(pkg: string): string {
  return `__bl_${pkg.replace(/_/g, '__').replace(/-/g, '_h')}`;
}

/** The session, once it has imported the package; its private name. */
function importPackage(bl: BioLang, pkg: string): string {
  const alias = packageAlias(pkg);
  let imported = importedPackages.get(bl);
  if (!imported) importedPackages.set(bl, (imported = new Set()));
  if (!imported.has(pkg)) {
    bl.evalValue(`import "${pkg}" as ${alias}`);
    imported.add(pkg);
  }
  return alias;
}

function callPackage(bl: BioLang, pkg: string, name: string, args: unknown[], required: number, most: number): BioJsValue {
  const alias = importPackage(bl, pkg);
  let count = most < 0 ? args.length : Math.min(args.length, most);
  while (count > required && args[count - 1] === undefined) count--;
  return bl.callValue(`${alias}.${name}`, args.slice(0, count));
}

/** A whole package, as registerPackage takes it. */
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

/** A package from use(name): each of its functions is a method. */
export type BioLangPackage = {
  readonly name: string;
  /** The package's function names. */
  functions(): string[];
} & { [fn: string]: (...args: unknown[]) => BioJsValue };

for (const [property, pkg, functions] of PACKAGE_METHODS) {
  Object.defineProperty(BioLang.prototype, property, {
    configurable: true,
    enumerable: false,
    get(this: BioLang): object {
      let objects = packageObjects.get(this);
      if (!objects) packageObjects.set(this, (objects = new Map()));
      let methods = objects.get(pkg);
      if (!methods) {
        const created: Record<string, (...args: unknown[]) => BioJsValue> = {};
        for (const [method, name, required, most] of functions) {
          created[method] = (...args: unknown[]) => callPackage(this, pkg, name, args, required, most);
        }
        // Installing runs as the session's own call, not inside the package.
        created.update = (version?: unknown) =>
          this.callValue('package_update', version === undefined ? [pkg] : [pkg, version]);
        created.version = () => this.callValue('package_version', [pkg]);
        objects.set(pkg, (methods = Object.freeze(created)));
      }
      return methods;
    },
  });
}
