import assert from "node:assert/strict";
import test from "node:test";

import { mean } from "../generated-builtins.js";
import { BioLangSession, wasmTrap } from "../session.js";

function fakeWasm() {
  const calls = [];
  return {
    calls,
    evaluate(source) {
      calls.push(["evaluate", source]);
      return JSON.stringify({ ok: true, value: "2", type: "Float" });
    },
    reset() { calls.push(["reset"]); },
    list_builtins() { return JSON.stringify([{ name: "mean", arity: "Exact(1)" }]); },
    list_variables() { return "[]"; },
    inspect_variable(name, offset, limit) {
      calls.push(["inspect", name, offset, limit]);
      return JSON.stringify({ ok: true, page: { name } });
    },
    export_variable(name, format, maximumBytes) {
      calls.push(["export", name, format, maximumBytes]);
      return new Uint8Array([1, 2, 3]);
    },
    register_module(path, source) { calls.push(["module", path, source]); },
    runtime_version() { return "1.9.0"; },
    format(source) { return source; },
    tokenize() { return "[]"; },
    language_diagnostics() { return JSON.stringify([{ severity: "error", message: "expected expression" }]); },
    language_completions(prefix) { return JSON.stringify([{ label: `${prefix}an`, kind: "function", detail: "mean(arg1)", insertText: "mean" }]); },
    language_signature(name) { return JSON.stringify(name === "mean" ? "mean(arg1)" : null); },
    import_source() { return JSON.stringify({ ok: true }); },
    validate_import(source, notebook) {
      calls.push(["validate", source, notebook]);
      return JSON.stringify({ ok: true });
    },
    qc_metrics(kind, text) {
      calls.push(["qc", kind, text]);
      return JSON.stringify({ kind, records: 1 });
    },
  };
}

test("session executes generated expressions through WASM", () => {
  const wasm = fakeWasm();
  const session = new BioLangSession(wasm);
  const result = session.run(mean([1, 2, 3]));
  assert.equal(result.ok, true);
  assert.equal(result.value, "2");
  assert.deepEqual(wasm.calls[0], ["evaluate", "mean([1, 2, 3])"]);
  assert.equal(session.supports("mean"), true);
  assert.equal(session.runtimeVersion(), "1.9.0");
  assert.equal(session.buildInfo(), null, "a module without build_info gives null");
});

test("session creates typed lazy JavaScript data objects", () => {
  const wasm = fakeWasm();
  const session = new BioLangSession(wasm);
  const analysis = session
    .csvExpression("nhanes.csv")
    .where({ Age: { gte: 18 }, BMI: { lt: 40 } })
    .column("BMI")
    .mean();
  assert.match(analysis.toBioLang(), /^mean\(col\(filter\(read_csv/);
  assert.match(analysis.toBioLang(), /Age >= 18/);
  analysis.run(session);
  assert.equal(wasm.calls[0][0], "evaluate");
});

test("session exposes inspect, export, and in-memory modules", () => {
  const wasm = fakeWasm();
  const session = new BioLangSession(wasm);
  session.inspectVariable("table", { offset: 20, limit: 10 });
  session.exportVariable("table", { format: "csv", maximumBytes: 1024 });
  session.registerModule("example", "export let answer = 42");
  assert.deepEqual(wasm.calls, [
    ["inspect", "table", 20, 10],
    ["export", "table", "csv", 1024],
    ["module", "example", "export let answer = 42"],
  ]);
});

test("session exposes import validation and QC utilities", () => {
  const wasm = fakeWasm();
  const session = new BioLangSession(wasm);
  assert.deepEqual(session.validateImport("let x = 1", { notebook: true }), { ok: true });
  assert.deepEqual(session.qcMetrics("fastq", "@read\nAC\n+\nII"), {
    kind: "fastq",
    records: 1,
  });
  assert.deepEqual(wasm.calls, [
    ["validate", "let x = 1", true],
    ["qc", "fastq", "@read\nAC\n+\nII"],
  ]);
});

test("session exposes shared browser language services", () => {
  const session = new BioLangSession(fakeWasm());
  assert.equal(session.diagnostics("let x =")[0].message, "expected expression");
  assert.equal(session.completions("me")[0].label, "mean");
  assert.equal(session.signature("mean"), "mean(arg1)");
  assert.equal(session.signature("missing"), null);
});

test("a trap for want of memory is a MemoryError that says so", () => {
  const wasm = { ...fakeWasm(), memory_ran_out: () => true };
  class WasmSession {
    evaluate() { throw new WebAssembly.RuntimeError("unreachable"); }
    free() {}
  }
  wasm.WasmSession = WasmSession;
  const session = new BioLangSession(wasm, new WasmSession());
  for (let call = 0; call < 2; call += 1) {
    assert.throws(() => session.run("1"), (error) => {
      assert.equal(error.kind, "MemoryError");
      assert.match(error.message, /ran out of WebAssembly's 4 GB/);
      return true;
    });
  }
});

test("a WebAssembly trap stops every session on that module, with a clear error", async () => {
  const wasm = fakeWasm();
  let freed = 0;
  class WasmSession {
    constructor(trap) { this.trap = trap; }
    evaluate() {
      if (this.trap) throw new WebAssembly.RuntimeError("memory access out of bounds");
      return JSON.stringify({ ok: true, value: "1", type: "Int" });
    }
    free() { freed += 1; }
  }
  wasm.WasmSession = WasmSession;
  const trapping = new BioLangSession(wasm, new WasmSession(true));
  const neighbour = new BioLangSession(wasm, new WasmSession(false));
  const elsewhere = new BioLangSession(fakeWasm());
  assert.equal(neighbour.run("1").ok, true);

  const stopped = /WebAssembly module stopped \(RuntimeError: memory access out of bounds\).*BioLang\.create\(\)/;
  assert.throws(() => trapping.run("1"), (error) => {
    assert.match(error.message, stopped);
    assert.ok(error.cause instanceof WebAssembly.RuntimeError);
    return true;
  });
  // The module's memory is no longer trusted: nothing more runs in it.
  assert.throws(() => trapping.run("1"), stopped);
  assert.throws(() => neighbour.run("1"), stopped);
  assert.ok(wasmTrap(wasm) instanceof WebAssembly.RuntimeError);
  // Another module is unaffected.
  assert.equal(wasmTrap(elsewhere.raw), null);
  assert.equal(elsewhere.run("1").ok, true);
  // Disposing does not call into the trapped module.
  trapping.dispose();
  neighbour.dispose();
  await Promise.resolve();
  assert.equal(freed, 0);
});
