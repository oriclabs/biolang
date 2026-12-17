// The entry of browsers, under Node: a page's fetch and XMLHttpRequest are
// stood in for, and the engine is the one a page loads.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import { BioLang } from "../browser.js";

const asked = [];
globalThis.XMLHttpRequest = class {
  open(method, url) { asked.push(url); }
  setRequestHeader() {}
  overrideMimeType() {}
  send() { this.status = 200; this.responseText = "value\n4\n"; }
  getAllResponseHeaders() { return "content-type: text/plain\r\n"; }
};
globalThis.fetch = async (address) => new Response(
  readFileSync(new URL(address.url ?? address)),
  { headers: { "content-type": "application/wasm" } },
);

test("a page reads files by their address", async () => {
  const bl = await BioLang.create();
  assert.equal(bl.mean(bl.col(bl.readCsv("values.csv"), "value")), 4);
  assert.deepEqual(asked.splice(0), ["values.csv"]);
  bl.dispose();
});

test("network: false sends no request, for text, binary files or databases", async () => {
  const bl = await BioLang.create({ network: false });
  assert.throws(() => bl.readCsv("https://example.org/values.csv"), /network access is disabled/);
  assert.throws(() => bl.readSav("https://example.org/values.sav"), /network access is disabled/);
  assert.throws(() => bl.uniprotEntry("P04637"), /network access is disabled/);
  assert.deepEqual(asked, []);
  bl.dispose();
});

test("network: false leaves a fetchSync of the page's own", async () => {
  const bl = await BioLang.create({ network: false, fetchSync: () => "value\n7\n" });
  assert.equal(bl.mean(bl.col(bl.readCsv("values.csv"), "value")), 7);
  assert.deepEqual(asked, []);
  bl.dispose();
});

test("a page cannot write files, and is told what to do instead", async () => {
  const bl = await BioLang.create({ network: false });
  const result = bl.run('write_csv(table({a: [1]}), "a.csv")');
  assert.match(String(result.error?.message ?? result.error), /browser has no disk.*json_stringify/s);
  bl.dispose();
});
