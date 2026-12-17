/**
 * BioLang for bundlers and browsers.
 *
 * Same API as the Node entry, minus the filesystem: there is no disk to read,
 * so the fetch hook goes to the network. A host that wants files — a workbench
 * with an in-memory workspace, say — can pass its own `fetch` implementation
 * rather than being forced through HTTP.
 */
import { BioLangSession } from "./session.js";
import { version } from "./version.js";

/** Waits. Where a page may not sleep, it keeps the processor busy. */
function wait(milliseconds) {
  try {
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, milliseconds);
  } catch {
    const end = performance.now() + milliseconds;
    while (performance.now() < end);
  }
}

/**
 * One request of a database function, as JSON: { method, url, headers, body }.
 * Gives the answer as JSON, or a string starting "ERROR:" when there is none.
 * The browser follows redirects by itself. Not every database lets a page of another site read its answers.
 */
function request(text) {
  const { method, url, headers, body } = JSON.parse(text);
  try {
    const sent = new XMLHttpRequest();
    sent.open(method, url, false);
    for (const [name, value] of headers) {
      // The browser keeps this one to itself.
      if (name.toLowerCase() !== "accept-encoding") sent.setRequestHeader(name, value);
    }
    sent.send(body);
    const named = sent.getAllResponseHeaders().trim().split("\r\n").filter(Boolean).map((line) => {
      const colon = line.indexOf(":");
      return [line.slice(0, colon).toLowerCase(), line.slice(colon + 1).trim()];
    });
    return JSON.stringify({ status: sent.status, headers: Object.fromEntries(named), body: sent.responseText });
  } catch (error) {
    return "ERROR:" + String(error?.message ?? error);
  }
}

const NO_NETWORK = "ERROR:network access is disabled (pass { network: true })";

// write_csv(), save_svg() and the other writers ask for a file to write to. A
// page has no disk, so say what to do instead of failing on a missing hook.
const NO_DISK = "ERROR:a browser has no disk to write files to. Keep the result as "
  + "text instead: plot() and the other charts return SVG, json_stringify() gives "
  + "JSON, to_markdown() and to_html() a table, to_newick() a tree; hand it to the "
  + "page (as a download, say), or write files from Node with "
  + "BioLang.create({ write: true })";

function createBridge(options) {
  const allowNetwork = options.network !== false;
  const custom = options.fetchSync;
  const customBytes = options.fetchBytesSync;
  // Files the host holds, such as the worker's mounted files. Each reader gives
  // undefined for a file it does not hold, and the usual way is taken.
  const files = options.files ?? {};
  globalThis.window ??= globalThis;
  globalThis.__blFiles ??= {};
  const held = (reader, ...args) => {
    if (typeof reader !== "function") return undefined;
    try {
      return reader(...args);
    } catch (error) {
      return "ERROR:" + String(error?.message ?? error);
    }
  };
  const bridge = {
    // With a fetchSync of its own, a page decides what is read, and from where.
    ...(custom || typeof XMLHttpRequest === "undefined" ? {}
      : { request: allowNetwork ? request : () => NO_NETWORK }),
    wait,
    createFile: () => NO_DISK,
    sync(url) {
      const text = held(files.text, url);
      if (text !== undefined) return text;
      if (custom) {
        try {
          return custom(url);
        } catch (error) {
          return "ERROR:" + String(error?.message ?? error);
        }
      }
      if (!allowNetwork) return NO_NETWORK;
      // The interpreter calls this mid-evaluation and cannot await, so this is
      // a synchronous XMLHttpRequest. It is deprecated on the main thread and
      // unavailable in workers; supply `fetchSync` to avoid it.
      try {
        if (typeof XMLHttpRequest === "undefined") {
          return "ERROR:no fetchSync provided and XMLHttpRequest is unavailable";
        }
        const request = new XMLHttpRequest();
        request.open("GET", url, false);
        request.send(null);
        return request.status >= 200 && request.status < 300
          ? request.responseText
          : "ERROR:" + request.status + " for " + url;
      } catch (error) {
        return "ERROR:" + String(error?.message ?? error);
      }
    },
    // Binary files (.sav, .dta, .xlsx, .pzfx) that were not handed over with
    // registerFile. A host can supply `fetchBytesSync`; otherwise this is a
    // synchronous request read as raw bytes.
    syncBytes(url) {
      const bytes = held(files.bytes, url);
      if (bytes !== undefined) return bytes;
      if (customBytes) {
        try {
          return customBytes(url);
        } catch (error) {
          return "ERROR:" + String(error?.message ?? error);
        }
      }
      if (!allowNetwork) return NO_NETWORK;
      try {
        if (typeof XMLHttpRequest === "undefined") {
          return "ERROR:'" + url + "' has not been provided; hand it over with registerFile";
        }
        const request = new XMLHttpRequest();
        request.open("GET", url, false);
        // A synchronous request cannot ask for an ArrayBuffer; this charset
        // keeps every byte as one character below 0x100.
        request.overrideMimeType("text/plain; charset=x-user-defined");
        request.send(null);
        if (request.status < 200 || request.status >= 300) {
          return "ERROR:" + request.status + " for " + url;
        }
        const text = request.responseText;
        const bytes = new Uint8Array(text.length);
        for (let i = 0; i < text.length; i += 1) bytes[i] = text.charCodeAt(i) & 0xff;
        return bytes;
      } catch (error) {
        return "ERROR:" + String(error?.message ?? error);
      }
    },
  };
  // A piece of a file at a time, so that a file far larger than memory can be
  // read; null for a file the host does not hold.
  if (files.chunk) bridge.readChunk = (path, offset, length) => held(files.chunk, path, offset, length) ?? null;
  // Writing, where the host keeps what is written.
  if (files.create) {
    bridge.createFile = (path) => held(files.create, path);
    bridge.writeFile = (number, bytes) => held(files.write, number, bytes) ?? null;
    bridge.closeFile = (number, keep) => held(files.close, number, keep) ?? null;
  }
  return () => { globalThis.__blFetch = bridge; };
}

export class BioLang extends BioLangSession {
  /**
   * @param {{ network?: boolean,
   *           fetchSync?: (url: string) => string,
   *           fetchBytesSync?: (url: string) => Uint8Array | string }} [options]
   *   network         allow requests, of files by their address and of databases
   *                   (default: true). What a fetchSync of your own does is up
   *                   to it, and files handed over with registerFile need none
   *   fetchSync       synchronous reader for file and URL access
   *   fetchBytesSync  synchronous reader for binary files (.sav, .dta, .xlsx,
   *                   .pzfx); or hand them over with registerFile
   *   wasmUrl         where to load bl_wasm.js from, for a host that serves
   *                   the module itself (default: the package's own copy)
   *   onOutput        receives what BioLang prints during evalValue,
   *                   callValue and direct calls (default: console.log)
   */
  static async create(options = {}) {
    const activateBridge = createBridge(options);
    activateBridge();
    // Keep the 9 MB module out of the application's initial bundle. Browser
    // notebooks load it only when their first BioLang session is requested.
    // A host that already serves the module (the Workbench) names it.
    const wasm = options.wasmUrl
      ? await import(/* @vite-ignore */ /* webpackIgnore: true */ String(options.wasmUrl))
      : await import("./pkg-web/bl_wasm.js");
    await wasm.default();
    wasm.init();
    return new BioLang(wasm, new wasm.WasmSession(), activateBridge, options);
  }
}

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
