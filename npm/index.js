/**
 * BioLang for Node.
 *
 * Wraps the WebAssembly build in something ergonomic: one class, results as
 * objects rather than JSON strings, and the file bridge installed for you.
 *
 * The raw module expects a host-provided `__blFetch.sync` hook for anything
 * that reads a file or a URL — it was written for the browser, where those go
 * through the page. Under Node that hook has to come from somewhere, and every
 * caller writing their own is how a small thing becomes a support burden. This
 * installs a Node implementation: local paths read from disk, http(s) fetched
 * synchronously.
 */
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { createRequire } from "node:module";
import { BioLangSession, wasmTrap } from "./session.js";
import { version } from "./version.js";

const require = createRequire(import.meta.url);
const WASM_MODULE = "./pkg-node/bl_wasm.js";

/**
 * The WebAssembly module, loaded once. After a trap its memory cannot be
 * trusted (see wasmTrap), so the next session gets a fresh copy: the old
 * sessions stay stopped, and new ones work.
 */
function loadWasm() {
  let wasm = require(WASM_MODULE);
  if (wasmTrap(wasm)) {
    delete require.cache[require.resolve(WASM_MODULE)];
    wasm = require(WASM_MODULE);
  }
  return wasm;
}

// Counted over all sessions, as two may write files of the same name.
let parts = 0;

/**
 * A new file beside `target`, to be put in its place: [its path, its number].
 * Its name is short however long the other is, as both have the same limit.
 */
function beside(target, mode) {
  for (;;) {
    const place = path.join(path.dirname(target), `.bl-${process.pid}-${parts++}.part`);
    try {
      return [place, fs.openSync(place, "wx", mode)];
    } catch (error) {
      // One that a program which was stopped has left behind.
      if (error?.code !== "EEXIST") throw error;
    }
  }
}

/**
 * Puts the text of `place` in `target`, which could not be replaced because of
 * `error`. A copy of the old text is kept until that has worked, and put back
 * when it has not.
 */
function copyOver(place, target, error) {
  try {
    // A file that is locked stays as it is.
    fs.closeSync(fs.openSync(target, "r+"));
  } catch {
    throw error;
  }
  const [kept, file] = beside(target);
  fs.closeSync(file);
  let keep = false;
  try {
    fs.copyFileSync(target, kept);
    try {
      fs.copyFileSync(place, target);
    } catch (halfway) {
      try {
        fs.copyFileSync(kept, target);
      } catch {
        keep = true;
        throw new Error(`the writing stopped halfway (${halfway.message}); what was there before is in ${kept}`);
      }
      throw halfway;
    }
  } finally {
    if (!keep) fs.rmSync(kept, { force: true });
  }
}

/**
 * The files a session writes. While one is written, what was under its name
 * stays: the new text goes to a file beside it, which takes its place when it
 * is complete. The methods for the module give a string starting "ERROR:" when
 * they fail. `drop` removes what was not finished.
 */
function createWriter(cwd, allowed) {
  const open = new Map();
  let last = 0;
  const attempt = (work) => {
    try {
      return work();
    } catch (error) {
      return "ERROR:" + String(error?.message ?? error);
    }
  };
  const drop = ({ file, place, target }) => {
    fs.closeSync(file);
    if (place !== target) fs.rmSync(place, { force: true });
  };
  return {
    drop() {
      for (const one of open.values()) attempt(() => drop(one));
      open.clear();
    },
    createFile(name) {
      if (!allowed) {
        return "ERROR:this session may not write files; open it with "
          + "BioLang.create({ write: true }) to allow it";
      }
      return attempt(() => {
        let target = located(cwd, name);
        if (name.startsWith(CHECKPOINTS)) fs.mkdirSync(path.dirname(target), { recursive: true });
        const old = fs.statSync(target, { throwIfNoEntry: false });
        if (old?.isFile()) {
          // Through any links to it. One that may not be written to may not
          // be replaced either.
          target = fs.realpathSync(target);
          fs.accessSync(target, fs.constants.W_OK);
        }
        const [place, file] = !old || old.isFile()
          ? beside(target, old?.mode)
          : [target, fs.openSync(target, "w")];
        open.set(++last, { file, place, target });
        return last;
      });
    },
    writeFile(number, bytes) {
      return attempt(() => {
        const { file } = open.get(number);
        for (let at = 0; at < bytes.length;) at += fs.writeSync(file, bytes, at);
        return null;
      });
    },
    closeFile(number, keep) {
      return attempt(() => {
        const one = open.get(number);
        const { file, place, target } = one;
        open.delete(number);
        if (!keep || place === target) {
          drop(one);
          return null;
        }
        fs.closeSync(file);
        try {
          fs.renameSync(place, target);
        } catch (error) {
          // Windows does not replace a file that another program has open.
          try {
            copyOver(place, target, error);
          } finally {
            fs.rmSync(place, { force: true });
          }
        }
        return null;
      });
    },
  };
}

// Where checkpoint() keeps its files, in the home folder as everywhere else.
const CHECKPOINTS = "~/.biolang/checkpoints/";

/** The place on the disk of a file that BioLang names. */
function located(cwd, name) {
  return name.startsWith(CHECKPOINTS)
    ? path.join(os.homedir(), name.slice(2))
    : path.resolve(cwd, name);
}

// What the database functions may read from the environment.
const VARIABLES = /^(BIOLANG_\w+|NCBI_API_KEY|COSMIC_API_KEY|GITHUB_TOKEN)$/;

/** Waits without using the processor; nothing else runs meanwhile. */
function wait(milliseconds) {
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, milliseconds);
}

/**
 * One request of a database function, as JSON: { method, url, headers, body,
 * seconds }. Gives the answer as JSON, also when it is a redirect or a
 * refusal, or a string starting "ERROR:" when there is none. curl reads the
 * request from its input, so that no key is seen in the list of programs.
 */
function request(text) {
  const { method, url, headers, body, seconds } = JSON.parse(text);
  const quoted = (value) => `"${value.replace(/[\\"]/g, "\\$&").replace(/\n/g, "\\n").replace(/\r/g, "\\r").replace(/\t/g, "\\t")}"`;
  const settings = [
    "silent", "show-error", "include", "suppress-connect-headers", "globoff",
    'proto = "=http,https"', 'user-agent = "bio-apis/0.1"',
    `max-time = ${seconds}`, `url = ${quoted(url)}`,
    ...headers.map(([name, value]) => `header = ${quoted(`${name}: ${value}`)}`),
  ];
  if (body !== null) settings.push('header = "Expect:"', `data-raw = ${quoted(body)}`);
  settings.push(`request = ${quoted(method)}`);
  let output;
  try {
    output = execFileSync("curl", ["--config", "-"], {
      input: settings.join("\n"), maxBuffer: 512 * 1024 * 1024, stdio: ["pipe", "pipe", "pipe"],
    });
  } catch (error) {
    if (error?.code === "ENOENT") return "ERROR:the program curl, which sends the requests, is not installed";
    const said = error?.stderr?.toString().trim();
    return "ERROR:" + (said || String(error?.message ?? error));
  }
  for (;;) {
    const end = output.indexOf("\r\n\r\n");
    if (end < 0) return "ERROR:the answer has no headers";
    const [first, ...lines] = output.subarray(0, end).toString("latin1").split("\r\n");
    output = output.subarray(end + 4);
    const status = Number(first.split(" ")[1]);
    if (!Number.isInteger(status)) return `ERROR:the answer does not begin as HTTP does: ${first.slice(0, 80)}`;
    if (status < 200) continue; // "go on"; the answer follows
    const named = lines.map((line) => {
      const colon = line.indexOf(":");
      return [line.slice(0, colon).toLowerCase(), line.slice(colon + 1).trim()];
    });
    return JSON.stringify({ status, headers: Object.fromEntries(named), body: output.toString("utf8") });
  }
}

/**
 * The hook is synchronous because the interpreter calls it mid-evaluation and
 * cannot await. Node has no synchronous HTTP, so remote reads shell out to
 * curl. Local files — the common case — never pay that cost.
 */
function createBridge(options) {
  const allowNetwork = options.network !== false;
  const cwd = options.cwd ?? process.cwd();
  const { drop, ...files } = createWriter(cwd, options.write === true);

  globalThis.window ??= globalThis;
  globalThis.__blFiles ??= {};
  const bridge = {
    ...files,
    request: (text) => (allowNetwork
      ? request(text)
      : "ERROR:network access is disabled (pass { network: true })"),
    wait,
    variable: (name) => (VARIABLES.test(name) ? process.env[name] : undefined),
    sync(url) {
      try {
        if (/^https?:\/\//.test(url)) {
          if (!allowNetwork) {
            return "ERROR:network access is disabled (pass { network: true })";
          }
          return execFileSync("curl", ["-fsSL", "--max-time", "30", url], {
            encoding: "utf8",
            maxBuffer: 256 * 1024 * 1024,
          });
        }
        return fs.readFileSync(path.resolve(cwd, url), "utf8");
      } catch (error) {
        return "ERROR:" + String(error?.message ?? error);
      }
    },
    // One piece of a local file, so fastq(), fasta() and the other streams go
    // through a file of any size. Null for a URL, a pipe or a file that is
    // not there: sync() then reads it, or says what is wrong.
    readChunk(url, offset, length) {
      if (/^https?:\/\//.test(url)) return null;
      let file;
      try {
        file = fs.openSync(located(cwd, url), "r");
      } catch {
        return null;
      }
      try {
        // A pipe has no positions to read from; it is read whole.
        if (!fs.fstatSync(file).isFile()) return null;
        const piece = new Uint8Array(length);
        return piece.subarray(0, fs.readSync(file, piece, 0, length, offset));
      } catch (error) {
        return "ERROR:" + String(error?.message ?? error);
      } finally {
        fs.closeSync(file);
      }
    },
    // Binary files (.sav, .dta, .xlsx, .pzfx) from the local disk.
    syncBytes(url) {
      if (/^https?:\/\//.test(url)) {
        return "ERROR:binary files are read from disk; download '" + url + "' first";
      }
      try {
        return new Uint8Array(fs.readFileSync(path.resolve(cwd, url)));
      } catch (error) {
        return "ERROR:" + String(error?.message ?? error);
      }
    },
  };
  return { activate: () => { globalThis.__blFetch = bridge; }, drop };
}

/** A BioLang interpreter instance. */
export class BioLang extends BioLangSession {

  /**
   * Load the WebAssembly module and return an interpreter.
   *
   * @param {{ cwd?: string, network?: boolean, write?: boolean }} [options]
   *   cwd      base directory for relative paths (default: process.cwd())
   *   network  allow http(s) reads (default: true)
   *   write    allow BioLang to write files (default: false)
   *   onOutput receives what BioLang prints during evalValue, callValue
   *            and direct calls (default: written to stdout)
   */
  static async create(options = {}) {
    const { activate, drop } = createBridge(options);
    activate();
    const wasm = loadWasm();
    wasm.init();
    return new BioLang(wasm, new wasm.WasmSession(), activate, options, drop);
  }
}

/** Convenience: load and run once. */
export async function run(source, options = {}) {
  const bl = await BioLang.create(options);
  try {
    return bl.run(source);
  } finally {
    bl.dispose();
  }
}

export { version };
export { BioLangError } from "./session.js";
export * from "./somer.js";
export * from "./values.js";
