import assert from "node:assert/strict";
import test from "node:test";
import { setFlagsFromString } from "node:v8";
import { runInNewContext } from "node:vm";

import { BioLang } from "../index.js";

// The collector, without starting node with --expose-gc.
setFlagsFromString("--expose-gc");
const gc = runInNewContext("gc");
const turn = () => new Promise((resolve) => setImmediate(resolve));
const rssMb = () => process.memoryUsage().rss / 2 ** 20;

test("a session dropped without dispose is freed by the collector", async () => {
  // Each session holds 5 MB in WebAssembly memory. wasm-bindgen's
  // FinalizationRegistry frees a dropped one once the event loop turns, so
  // memory stays near what a few sessions need instead of growing by 5 MB a
  // session (500 MB here). WebAssembly memory never shrinks, so this measures
  // growth, not release.
  const before = rssMb();
  for (let i = 0; i < 100; i += 1) {
    const session = await BioLang.create();
    session.evalValue('let x = str_repeat("A", 5000000)');
    if (i % 4 === 3) {
      gc();
      await turn();
    }
  }
  const grown = rssMb() - before;
  assert.ok(grown < 300, `100 dropped 5 MB sessions grew the process by ${Math.round(grown)} MB`);
});

test("after a WebAssembly trap, create() gives a working session", async () => {
  const session = await BioLang.create();
  session.evalValue("fn depth(n) { if n == 0 { 0 } else { 1 + depth(n - 1) } }");
  let trapped = null;
  try {
    session.evalValue("depth(100000)");
  } catch (error) {
    // A trap, or V8's own stack running out inside the module: both stop it.
    const cause = error.cause;
    const overflowed = cause instanceof RangeError && /Maximum call stack size exceeded/i.test(cause.message);
    if (cause instanceof WebAssembly.RuntimeError || overflowed) trapped = error;
    // Otherwise the engine stopped the recursion itself, cleanly.
  }
  if (trapped) {
    assert.match(trapped.message, /WebAssembly module stopped/);
    assert.throws(() => session.evalValue("1 + 1"), /WebAssembly module stopped/);
  } else {
    assert.equal(session.evalValue("1 + 1"), 2);
  }
  const fresh = await BioLang.create();
  assert.equal(fresh.evalValue("1 + 1"), 2);
  fresh.dispose();
});
