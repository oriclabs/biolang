/**
 * BioLang in a Web Worker, for pages: `import { BioLangWorker } from "biolang/worker"`.
 *
 * The session's methods, but each returns a Promise, and the page stays
 * responsive while BioLang works. On top of a session it can:
 *   - mount a File, which BioLang then reads a piece at a time, so a
 *     multi-GB FASTQ, VCF or BAM never has to fit in memory;
 *   - stop at once: cancel() ends the worker and starts a new one;
 *   - keep to a memory limit, below where browsers end a tab, and start
 *     again after running out;
 *   - hand back the files BioLang writes, as Blobs.
 *
 * A new worker after cancel() or running out of memory has the modules,
 * packages and files given before, but not the variables.
 */
import { sourceOf } from "./dsl.js";
import { BioLangError } from "./session.js";
import { unwire, wire } from "./worker-wire.js";

const MiB = 1024 * 1024;

/** Methods that set the worker up, given again to a new worker. */
const SETUP = new Set(["registerModule", "registerPackage", "registerFile", "unregisterFile", "clearFiles"]);

/** Members of the class itself; any other name is a builtin, as on a session. */
const OWN = new Set([
  "run", "evalValue", "callValue", "callNamed", "getValue", "setValue", "reset", "builtins",
  "supports", "variables", "inspectVariable", "exportVariable", "registerModule", "registerPackage",
  "registerFile", "unregisterFile", "clearFiles", "runtimeVersion", "buildInfo", "formatSource",
  "tokenize", "keywords", "diagnostics", "completions", "signature", "mountFile", "unmountFile",
  "use", "cancel", "dispose", "memory", "files", "file", "busy", "memoryLimit", "restarts",
]);

/**
 * The default memory limit: 512 MB on phones and tablets, whose browsers end
 * a tab soonest (Safari on iOS from about 1 GB for the whole tab), and 1.5 GB
 * elsewhere. 0 means no limit but WebAssembly's own 4 GB.
 */
export function defaultMemoryLimit() {
  const nav = globalThis.navigator ?? {};
  const mobile = nav.userAgentData?.mobile
    ?? (/iPhone|iPad|iPod|Android|Mobile/i.test(nav.userAgent ?? "")
      || (nav.platform === "MacIntel" && nav.maxTouchPoints > 1));
  return mobile ? 512 * MiB : 1536 * MiB;
}

/** A path as the worker keeps it: forward slashes, no leading "./". */
function workerPath(path) {
  return String(path).replace(/\\/g, "/").replace(/^(\.\/)+/, "");
}

function rebuild(error) {
  if (error?.kind !== undefined && error.kind !== null) {
    return new BioLangError(error.kind, error.message, error.hint);
  }
  const made = new Error(error?.message ?? String(error));
  made.name = error?.name ?? "Error";
  return made;
}

export class BioLangWorker {
  #options;
  #worker = null;
  #pending = new Map();
  #sequence = 0;
  #setup = [];
  #mounts = new Map();
  #files = new Map();
  #starting = null;
  #disposed = false;
  #restarts = 0;

  /**
   * @param {object} [options]
   *   network      allow requests, of files by address and of databases (default true)
   *   memoryLimit  bytes BioLang may hold (default defaultMemoryLimit(); 0 for none)
   *   onOutput     receives what BioLang prints, as it prints it (default console.log)
   *   onFile       receives (path, blob) for each file BioLang writes
   *   onRestart    receives the reason ("cancelled" or "memory") when a new worker starts
   *   workerUrl    where worker-runtime.js is, for bundlers that move it
   */
  static async create(options = {}) {
    const worker = new BioLangWorker(options);
    // The Proxy hands this the instance itself, which holds the private fields.
    await worker._start();
    return worker;
  }

  constructor(options = {}) {
    this.#options = { ...options };
    // Any other name is a builtin, as `bl.gcContent(seq)` on a session.
    return new Proxy(this, {
      get(target, property) {
        if (property === "then") return undefined;
        if (typeof property !== "string" || OWN.has(property) || property.startsWith("_")) {
          const value = Reflect.get(target, property, target);
          return typeof value === "function" ? value.bind(target) : value;
        }
        return (...args) => target.#call(property, args);
      },
    });
  }

  /** The limit in bytes this worker keeps to, or 0 for none. */
  get memoryLimit() {
    return this.#options.memoryLimit ?? defaultMemoryLimit();
  }

  /** Whether BioLang is working on something. */
  get busy() {
    return this.#pending.size > 0;
  }

  /** How many times a new worker was started, after cancel() or running out of memory. */
  get restarts() {
    return this.#restarts;
  }

  /** The files BioLang wrote, by path. */
  get files() {
    return new Map(this.#files);
  }

  /** A file BioLang wrote, or undefined. */
  file(path) {
    return this.#files.get(workerPath(path));
  }

  /** @internal */
  _start() {
    return this.#start();
  }

  #start() {
    const url = this.#options.workerUrl ?? new URL("./worker-runtime.js", import.meta.url);
    const worker = new Worker(url, { type: "module", name: "biolang" });
    this.#worker = worker;
    worker.onmessage = ({ data }) => this.#receive(worker, data);
    worker.onerror = (event) => {
      event.preventDefault?.();
      if (worker !== this.#worker) return;
      this.#failAll(new Error(`the BioLang worker failed: ${event.message ?? "no reason given"}`));
    };
    this.#starting = (async () => {
      await this.#send(worker, "create", [{
        network: this.#options.network,
        wasmUrl: this.#options.wasmUrl === undefined ? undefined : String(this.#options.wasmUrl),
        memoryLimit: this.memoryLimit,
      }]);
      for (const [path, file] of this.#mounts) await this.#send(worker, "mount", [path, file]);
      for (const [method, args] of this.#setup) await this.#send(worker, "call", [method, args]);
    })();
    return this.#starting;
  }

  #receive(worker, data) {
    if (worker !== this.#worker) return;
    if (data.type === "output") {
      (this.#options.onOutput ?? ((text) => console.log(text.replace(/\n$/, ""))))(data.text);
      return;
    }
    if (data.type === "file") {
      const name = workerPath(data.path);
      this.#files.set(name, data.blob);
      // Mounted from now on: a new worker after cancel() or running out of
      // memory has it again, and a file written over a mounted one replaces it.
      this.#mounts.set(name, data.blob);
      this.#options.onFile?.(name, data.blob);
      return;
    }
    if (data.type === "stopped") {
      // The module trapped. Answer what waits, and start a fresh one.
      void this.#restart(data.memory ? "memory" : "stopped");
      return;
    }
    const waiting = this.#pending.get(data.id);
    if (!waiting) return;
    this.#pending.delete(data.id);
    if (data.ok) waiting.resolve(data.value);
    else waiting.reject(rebuild(data.error));
  }

  #send(worker, op, args) {
    const id = ++this.#sequence;
    return new Promise((resolve, reject) => {
      this.#pending.set(id, { resolve, reject });
      worker.postMessage({ id, op, args });
    });
  }

  async #request(op, args = []) {
    if (this.#disposed) throw new Error("this BioLangWorker has been disposed");
    await this.#starting;
    return this.#send(this.#worker, op, args);
  }

  async #call(method, args) {
    const answer = await this.#request("call", [method, args.map(wire)]);
    if (SETUP.has(method)) {
      if (method === "clearFiles") this.#setup = this.#setup.filter(([name]) => name !== "registerFile" && name !== "unregisterFile");
      this.#setup.push([method, args.map(wire)]);
    }
    return unwire(answer);
  }

  #failAll(error) {
    const waiting = [...this.#pending.values()];
    this.#pending.clear();
    for (const { reject } of waiting) reject(error);
  }

  async #restart(reason) {
    this.#worker?.terminate();
    this.#worker = null;
    this.#failAll(reason === "memory"
      ? new BioLangError(
        "MemoryError",
        `BioLang went past its memory limit (${Math.round(this.memoryLimit / MiB)} MB) and was started again; `
          + "its variables are gone. Go through a large file as a stream, or give a larger memoryLimit.",
        null,
      )
      : reason === "cancelled"
        ? new BioLangError("Cancelled", "cancelled: BioLang was stopped and started again", null)
        : new Error("BioLang's WebAssembly module stopped and was started again"));
    if (this.#disposed) return;
    this.#restarts += 1;
    this.#options.onRestart?.(reason);
    await this.#start();
  }

  /** Stop what BioLang is doing now. A new worker starts, with the same modules, packages and files. */
  async cancel() {
    if (this.#disposed) return;
    await this.#restart("cancelled");
  }

  /**
   * Make a File (or Blob) readable at `path`. BioLang reads it a piece at a
   * time, so its size is not limited by memory.
   */
  async mountFile(path, file) {
    const name = workerPath(path);
    await this.#request("mount", [name, file]);
    this.#mounts.set(name, file);
    return name;
  }

  async unmountFile(path) {
    const name = workerPath(path);
    await this.#request("unmount", [name]);
    this.#mounts.delete(name);
  }

  /** What BioLang holds now and may hold, in bytes. */
  async memory() {
    const { held } = await this.#request("memory");
    return { held, limit: this.memoryLimit };
  }

  // A source built with biolang/dsl goes as its text.
  run(source) { return this.#call("run", [sourceOf(source)]); }
  evalValue(source, options) { return this.#call("evalValue", [sourceOf(source), options]); }
  callValue(name, args = [], options) { return this.#call("callValue", [name, args, options]); }
  callNamed(name, positional = [], named = {}, options) { return this.#call("callNamed", [name, positional, named, options]); }
  getValue(name, options) { return this.#call("getValue", [name, options]); }
  setValue(name, value) { return this.#call("setValue", [name, value]); }
  reset() { return this.#call("reset", []); }
  builtins() { return this.#call("builtins", []); }
  supports(name) { return this.#call("supports", [name]); }
  variables() { return this.#call("variables", []); }
  inspectVariable(name, options) { return this.#call("inspectVariable", [name, options]); }
  exportVariable(name, options) { return this.#call("exportVariable", [name, options]); }
  registerModule(path, source) { return this.#call("registerModule", [path, source]); }
  registerPackage(bundle) { return this.#call("registerPackage", [bundle]); }
  registerFile(path, bytes) { return this.#call("registerFile", [path, bytes]); }
  unregisterFile(path) { return this.#call("unregisterFile", [path]); }
  clearFiles() { return this.#call("clearFiles", []); }
  runtimeVersion() { return this.#call("runtimeVersion", []); }
  buildInfo() { return this.#call("buildInfo", []); }
  formatSource(source, indent) { return this.#call("formatSource", [source, indent]); }
  tokenize(source) { return this.#call("tokenize", [source]); }
  keywords() { return this.#call("keywords", []); }
  diagnostics(source) { return this.#call("diagnostics", [source]); }
  completions(prefix) { return this.#call("completions", [prefix]); }
  signature(name) { return this.#call("signature", [name]); }

  /** A package by name: `await (bl.use("apis")).ncbi_gene("TP53")`, each call a Promise. */
  use(name) {
    const call = (fn, args) => this.#request("packageCall", [name, fn, args.map(wire)]).then(unwire);
    const functions = () => this.#request("packageFunctions", [name]);
    return new Proxy({}, {
      get(_, property) {
        if (property === "then") return undefined;
        if (property === "functions") return functions;
        if (property === "name") return name;
        if (typeof property !== "string") return undefined;
        return (...args) => call(property, args);
      },
    });
  }

  /** End the worker. Nothing more runs on it. */
  dispose() {
    if (this.#disposed) return;
    this.#disposed = true;
    this.#worker?.terminate();
    this.#worker = null;
    this.#failAll(new Error("this BioLangWorker has been disposed"));
  }
}

export { BioLangError };
