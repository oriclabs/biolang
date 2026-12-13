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

/**
 * The hook is synchronous because the interpreter calls it mid-evaluation and
 * cannot await. Node has no synchronous HTTP, so remote reads shell out to
 * curl. Local files — the common case — never pay that cost.
 */
function createBridge(options) {
  const allowNetwork = options.network !== false;
  const cwd = options.cwd ?? process.cwd();

  globalThis.window ??= globalThis;
  globalThis.__blFiles ??= {};
  const bridge = {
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
        file = fs.openSync(path.resolve(cwd, url), "r");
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
  return () => { globalThis.__blFetch = bridge; };
}

/** A BioLang interpreter instance. */
export class BioLang extends BioLangSession {

  /**
   * Load the WebAssembly module and return an interpreter.
   *
   * @param {{ cwd?: string, network?: boolean }} [options]
   *   cwd      base directory for relative paths (default: process.cwd())
   *   network  allow http(s) reads (default: true)
   *   onOutput receives what BioLang prints during evalValue, callValue
   *            and direct calls (default: written to stdout)
   */
  static async create(options = {}) {
    const activateBridge = createBridge(options);
    activateBridge();
    const wasm = loadWasm();
    wasm.init();
    return new BioLang(wasm, new wasm.WasmSession(), activateBridge, options);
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
