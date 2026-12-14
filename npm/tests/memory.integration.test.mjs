// What a program sees when the engine's memory is used up. WebAssembly may have
// 4 GB, too much for a test, so this runs a copy of the package whose module
// says that its memory stops at 256 MB.

import assert from "node:assert/strict";
import { cpSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

const npm = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const PAGES = 256 * 16; // of 64 KB

function readNumber(bytes, at) {
  let value = 0;
  for (let shift = 0; ; shift += 7) {
    const byte = bytes[at++];
    value += (byte & 0x7f) * 2 ** shift;
    if (byte < 0x80) return [value, at];
  }
}

function number(value) {
  const bytes = [];
  for (; value > 0x7f; value = Math.floor(value / 128)) bytes.push((value % 128) | 0x80);
  return [...bytes, value];
}

/** The module with `pages` as the most its one memory may grow to. */
function withLimit(bytes, pages) {
  let at = 8; // after the magic number and the version
  while (at < bytes.length) {
    const start = at;
    const [size, body] = readNumber(bytes, at + 1);
    at = body + size;
    if (bytes[start] !== 5) continue; // the memory section
    assert.equal(bytes[body], 1, "one memory");
    const [least] = readNumber(bytes, body + 2);
    assert.ok(least < pages, `the module starts with ${least} pages`);
    const section = [1, 1, ...number(least), ...number(pages)];
    return Buffer.concat([bytes.subarray(0, start), Buffer.from([5, ...number(section.length), ...section]), bytes.subarray(at)]);
  }
  throw new Error("no memory section");
}

test("running out of memory is an error, and the session goes on", async (t) => {
  const copy = mkdtempSync(path.join(tmpdir(), "biolang-memory-"));
  t.after(() => rmSync(copy, { recursive: true, force: true }));
  for (const name of readdirSync(npm)) {
    if (/\.(js|json)$/.test(name) || name === "pkg-node" || name === "wasm") {
      cpSync(path.join(npm, name), path.join(copy, name), { recursive: true });
    }
  }
  const file = path.join(copy, "wasm", "bl_wasm_bg.wasm");
  writeFileSync(file, withLimit(readFileSync(file), PAGES));
  const { BioLang, BioLangError } = await import(pathToFileURL(path.join(copy, "index.js")).href);

  const bl = await BioLang.create();
  t.after(() => bl.dispose());
  assert.equal(bl.evalValue("range(0, 1000) |> map(|i| i * 2) |> sum()"), 999000);
  for (const code of [
    "range(0, 20000000) |> map(|i| [i, i]) |> len()",
    "zeros(10000, 10000)",
    'let s = "ACGTACGTACGTACGT"\nfor i in range(0, 30) { s = s + s }\nlen(s)',
  ]) {
    assert.throws(() => bl.evalValue(code), (error) => error instanceof BioLangError && error.kind === "MemoryError", code);
    assert.equal(bl.evalValue("1 + 1"), 2, `after ${code}`);
  }
});
