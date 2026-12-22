// Packages by name, and bundles registered from JavaScript: the browser and
// phones have no packages folder, so a host hands the engine whole packages.

import assert from "node:assert/strict";
import test from "node:test";

import { BioLang, BioLangError } from "../index.js";

const calc = {
  schema: 1,
  name: "js_calc",
  version: "0.1.0",
  capabilities: [],
  modules: {
    js_calc: 'import "js_calc/src/h" as h\nfn twice(x) { h.dbl(x) }\nfn peek(p) { read_text(p) }\n',
    "js_calc/src/h": "fn dbl(x) { x * 2 }\n",
  },
};

test("a registered package is used by name, within what it declares", async () => {
  const bl = await BioLang.create({ network: false });
  try {
    assert.equal(bl.registerPackage(calc), "js_calc");
    const pkg = bl.use("js_calc");
    assert.equal(pkg.name, "js_calc");
    assert.equal(pkg.twice(21), 42);
    assert.deepEqual([...pkg.functions()].sort(), ["peek", "twice"]);
    // It declares no capabilities, so reading a file is refused.
    assert.match(bl.evalValue('read_text("package.json")'), /"name"/);
    assert.throws(() => pkg.peek("package.json"), (e) => e instanceof BioLangError && e.kind === "PermissionDenied");
  } finally {
    bl.dispose();
  }
});

test("registering a package again replaces its code", async () => {
  const bl = await BioLang.create({ network: false });
  try {
    bl.registerPackage(calc);
    const pkg = bl.use("js_calc");
    assert.equal(pkg.twice(2), 4);
    bl.registerPackage(JSON.stringify({ ...calc, version: "0.2.0", modules: { js_calc: "fn twice(x) { x * 3 }\n" } }));
    assert.equal(pkg.twice(2), 6);
  } finally {
    bl.dispose();
  }
});

test("a bundle that is not valid, or for a newer BioLang, is refused", async () => {
  const bl = await BioLang.create({ network: false });
  try {
    assert.throws(
      () => bl.registerPackage({ ...calc, biolang: ">=99" }),
      (e) => e instanceof BioLangError && e.kind === "PackageError" && /needs BioLang/.test(e.message),
    );
    assert.throws(
      () => bl.registerPackage({ ...calc, modules: { other: "1" } }),
      (e) => e instanceof BioLangError && e.kind === "PackageError",
    );
    assert.throws(() => bl.use('apis" as x'), TypeError);
  } finally {
    bl.dispose();
  }
});
