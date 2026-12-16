/**
 * The inside of BioLangWorker (worker.js): BioLang in a Web Worker.
 *
 * The page talks to it with messages. It answers each request once, sends
 * what BioLang prints as it prints it, and sends each file BioLang writes
 * when the file is closed. Files the page mounts are read a piece at a time
 * with FileReaderSync, which workers have in every browser, so a file far
 * larger than memory can be gone through.
 *
 * Messages in:  { id, op, args }
 * Messages out: { id, ok: true, value } | { id, ok: false, error }
 *               { type: "output", text } | { type: "file", path, blob }
 *               { type: "stopped", memory, message } (the module trapped)
 */
import { BioLang, BioLangError } from "./browser.js";
import { wasmTrap } from "./session.js";
import { unwire, wire } from "./worker-wire.js";

// Values come to the page whole: a handle would need the worker for every look.
const WHOLE = Number.MAX_SAFE_INTEGER;

/** The page's methods with BioLang values for answers, and where those take options. */
const VALUE_ANSWERS = new Set(["evalValue", "callValue", "callNamed", "getValue"]);

const mounted = new Map();
const writing = new Map();
let nextFile = 1;
let bl = null;
let reader = null;

const normalize = (path) => String(path).replace(/\\/g, "/").replace(/^(\.\/)+/, "");
const readerSync = () => (reader ??= new FileReaderSync());

/** The page's files, for the bridge of browser.js. */
const files = {
  text(path) {
    const file = mounted.get(normalize(path));
    return file ? readerSync().readAsText(file) : undefined;
  },
  bytes(path) {
    const file = mounted.get(normalize(path));
    return file ? new Uint8Array(readerSync().readAsArrayBuffer(file)) : undefined;
  },
  chunk(path, offset, length) {
    const file = mounted.get(normalize(path));
    if (!file) return null;
    const start = Math.min(Number(offset), file.size);
    return new Uint8Array(readerSync().readAsArrayBuffer(file.slice(start, start + Number(length))));
  },
  create(path) {
    const number = nextFile++;
    writing.set(number, { path: normalize(path), parts: [] });
    return number;
  },
  write(number, bytes) {
    const file = writing.get(number);
    if (!file) return "ERROR:that file is not open";
    // The engine reuses its buffer, so keep a copy.
    file.parts.push(bytes.slice());
    return null;
  },
  close(number, keep) {
    const file = writing.get(number);
    writing.delete(number);
    if (!file || !keep) return null;
    const blob = new Blob(file.parts);
    // What was written can be read again, as from a disk.
    mounted.set(file.path, blob);
    postMessage({ type: "file", path: file.path, blob });
    return null;
  },
};

function errorOf(error) {
  return {
    name: error?.name ?? "Error",
    kind: error?.kind ?? null,
    message: String(error?.message ?? error),
    hint: error?.hint ?? null,
  };
}

/** Whether the module trapped: no session on it can run again. */
function stopped() {
  const raw = bl?.raw;
  return Boolean(raw && (wasmTrap(raw) || raw.memory_ran_out?.()));
}

const ops = {
  async create(options = {}) {
    bl = await BioLang.create({
      network: options.network,
      wasmUrl: options.wasmUrl,
      files,
      onOutput: (text) => postMessage({ type: "output", text }),
    });
    // Counted from the start, so it covers what loading took.
    if (options.memoryLimit) bl.raw.set_memory_limit?.(options.memoryLimit);
    return { version: bl.runtimeVersion() };
  },

  mount(path, file) {
    mounted.set(normalize(path), file);
    return null;
  },

  unmount(path) {
    mounted.delete(normalize(path));
    return null;
  },

  memory() {
    return { held: bl.raw.memory_held?.() ?? null };
  },

  /** A method of the session: run, evalValue, registerPackage, gcContent, ... */
  async call(method, args = []) {
    if (method.startsWith("#") || method === "dispose" || method === "raw") {
      throw new TypeError(`${method} cannot be called through the worker`);
    }
    const decoded = args.map(unwire);
    if (VALUE_ANSWERS.has(method)) {
      // The options argument is last for each: whole values, never handles.
      const at = method === "evalValue" || method === "getValue" ? 1 : method === "callValue" ? 2 : 3;
      decoded[at] = { ...(decoded[at] ?? {}), maximumInlineBytes: WHOLE };
    }
    return wire(await bl[method](...decoded));
  },

  /** A function of a package, as bl.use(name)[fn](...args). */
  packageCall(name, fn, args = []) {
    return wire(bl.use(name)[fn](...args.map(unwire)));
  },

  packageFunctions(name) {
    return bl.use(name).functions();
  },
};

self.onmessage = async ({ data }) => {
  const { id, op, args = [] } = data;
  try {
    if (!ops[op]) throw new TypeError(`unknown operation ${op}`);
    if (op !== "create" && !bl) throw new Error("BioLang is not ready in this worker");
    const value = await ops[op](...args);
    postMessage({ id, ok: true, value });
  } catch (error) {
    postMessage({ id, ok: false, error: errorOf(error) });
    if (stopped()) {
      postMessage({
        type: "stopped",
        memory: Boolean(bl?.raw?.memory_ran_out?.()),
        message: String(error?.message ?? error),
      });
    }
  }
};

export { BioLangError };
