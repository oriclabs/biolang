import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

import { mean } from "../generated-builtins.js";
import { BioLangSession } from "../session.js";
import * as bio from "../dsl.js";

const packageRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const wasmRoot = path.resolve(packageRoot, "pkg-web");

test("generated JavaScript executes through the shipped WASM interpreter", async () => {
  globalThis.window = globalThis;
  globalThis.__blFiles = {};
  globalThis.__blFetch = { sync: () => "ERROR:offline integration test" };
  const wasm = await import(pathToFileURL(path.join(wasmRoot, "bl_wasm.js")).href);
  await wasm.default({
    module_or_path: readFileSync(path.join(packageRoot, "wasm", "bl_wasm_bg.wasm")),
  });
  wasm.init();

  // Keep the Rust boundary defensive even when a caller bypasses the public
  // JavaScript encoder and invokes the generated WASM class directly.
  // NaN, the infinities and -0 are Floats there too; a whole number the
  // JavaScript side may already have rounded is refused.
  const rawSession = new wasm.WasmSession();
  for (const value of [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, -0, 1e308]) {
    rawSession.set_value("number", value);
    assert.ok(Object.is(rawSession.get_value("number", 1 << 20), value), String(value));
  }
  assert.throws(() => rawSession.set_value("unsafe", 2 ** 60), /pass a bigint/);
  rawSession.set_value("matrix", {
    __biolangType: "matrix",
    nrow: 1,
    ncol: 2,
    data: new Float64Array([1, Number.NaN]),
    rowNames: null,
    columnNames: null,
  });
  // A BioLang error crosses as an Error carrying its kind and hint, with
  // the message BioLang gave.
  let thrown;
  try {
    rawSession.eval_value("10 / 0", 1 << 20);
  } catch (error) {
    thrown = error;
  }
  assert.ok(thrown instanceof Error, `threw ${typeof thrown}: ${thrown}`);
  assert.equal(thrown.kind, "DivisionByZero");
  assert.match(thrown.message, /division by zero/);
  assert.ok("hint" in thrown);
  assert.throws(() => rawSession.eval_value("undefined_name_here", 1 << 20), { kind: "NameError" });
  rawSession.free();

  const session = new BioLangSession(wasm);
  assert.throws(() => session.evalValue("10 / 0"), { kind: "DivisionByZero" });
  assert.equal(session.runtimeVersion(), "1.9.2");
  const info = session.buildInfo();
  assert.equal(info.version, "1.9.2");
  assert.ok(Array.isArray(info.groups) && info.groups.length > 0, "build_info lists its builtin groups");
  assert.ok(Array.isArray(info.extras));
  assert.ok(Number.isInteger(info.builtins) && info.builtins >= 1000, `builtin count ${info.builtins}`);
  const result = session.run(mean([1, 2, 3]));
  assert.equal(result.ok, true, result.error ?? "WASM execution failed");
  assert.equal(result.type, "Float");
  assert.equal(result.value, "2");
  const directResult = await session.mean([1, 2, 3]);
  assert.equal(directResult, 2);

  // A table keeps its variable dictionary when it comes back to JavaScript
  // and goes in again: the missing code 99 stays missing.
  const coded = session.evalValue('set_var_label(set_missing(table({code: [1, 99]}), "code", [99]), "code", "Code")');
  assert.equal(coded.meta?.columns?.code?.label, "Code");
  session.setValue("coded", coded);
  assert.equal(session.evalValue('col_mean(coded, "code")'), 1);

  const objectResult = session
    .tableExpression([{ Age: 20, BMI: 22 }, { Age: 15, BMI: 30 }, { Age: 40, BMI: 28 }])
    .where({ Age: { gte: 18 }, BMI: { lt: 25 } })
    .column("BMI")
    .mean()
    .run(session);
  assert.equal(objectResult.ok, true, objectResult.error ?? "Object API execution failed");
  assert.equal(objectResult.value, "22");

  const generated = session.transpileJavaScript(
    "let measurements = [12, 14, 15, 15, 16, 19, 28]\nsummary(measurements)",
  );
  assert.match(generated, /let measurements = \[12, 14, 15/);
  assert.match(generated, /bl\.summary\(measurements\)/);
  assert.doesNotMatch(generated, /bl\.define|bl\.run/);
  assert.doesNotMatch(generated, /`let measurements/);
  const executableGenerated = generated.replace(/\nresult;\s*$/, "\nreturn result;");
  const executeJavaScript = new Function("bio", "bl", `return (async () => { ${executableGenerated} })()`);
  const generatedResult = await executeJavaScript(bio, session);
  assert.equal(generatedResult.mean, 17);
  assert.equal(generatedResult.median, 15);

  const directTable = session.table([{ name: "Alice", score: 92 }, { name: "Bob", score: 78 }]);
  assert.deepEqual([...directTable].map(row => row.name), ["Alice", "Bob"]);
  assert.deepEqual(directTable.name, ["Alice", "Bob"]);
  assert.deepEqual(session.addValues(["a"], ["b"]), ["a", "b"]);
  // BioLang's ++: lists, strings and same-kind sequences; nothing else.
  assert.deepEqual(session.concatValues([1, 2], [3]), [1, 2, 3]);
  assert.equal(session.concatValues("AT", "GC"), "ATGC");
  assert.throws(() => session.concatValues(1, 2), /cannot concatenate/);
  assert.throws(() => session.concatValues([1], "x"), /cannot concatenate/);
  assert.equal(session.equalValues([1, { value: 2 }], [1, { value: 2 }]), true);
  assert.equal(session.indexValue(["a", "b"], -1), "b");
  assert.equal(session.indexValue("ATGC", -1), "C");

  const pipeline = session.transpileJavaScript(
    "[1, 2, 3, 4] |> filter(|value| value >= 3) |> mean()",
  ).replace(/\nresult;\s*$/, "\nreturn result;");
  const pipelineResult = await new Function("bio", "bl", `return (async () => { ${pipeline} })()`)(bio, session);
  assert.equal(pipelineResult, 3.5, "Generated pipeline execution failed");

  // The builder form is JavaScript, where 2.0 is the number 2; it still
  // reaches BioLang as a Float.
  const floatProgram = session.transpileJavaScript("typeof(2.0 + 3)")
    .replace(/\nresult;\s*$/, "\nreturn result;");
  assert.match(floatProgram, /bio\.floatLiteral\(2\)/);
  const floatType = await new Function("bio", "bl", `return (async () => { ${floatProgram} })()`)(bio, session);
  assert.equal(floatType, "Float");

  const builtinReference = session.transpileJavaScript(
    'filter([dna"ATGC", rna"AUGC", dna"NNNN"], is_dna)',
  ).replace(/\nresult;\s*$/, "\nreturn result;");
  assert.match(builtinReference, /bl\.filter\(/);
  assert.match(builtinReference, /, bl\.isDna\)/);
  const validDna = await new Function(
    "bio", "bl", `return (async () => { ${builtinReference} })()`,
  )(bio, session);
  assert.deepEqual(validDna.map((sequence) => sequence.data), ["ATGC", "NNNN"]);

  const builtinAsValue = session.transpileJavaScript("type(len)")
    .replace(/\nresult;\s*$/, "\nreturn result;");
  assert.match(builtinAsValue, /bl\.type\(bl\.len\)/);
  assert.equal(
    await new Function("bio", "bl", `return (async () => { ${builtinAsValue} })()`)(bio, session),
    "Function",
  );

  const inheritedName = session.transpileJavaScript('to_string(protein"MKT")')
    .replace(/\nresult;\s*$/, "\nreturn result;");
  assert.match(inheritedName, /bl\.toString\(bl\.protein/);
  assert.equal(
    await new Function("bio", "bl", `return (async () => { ${inheritedName} })()`)(bio, session),
    "MKT",
  );

  const languageFeatures = session.transpileJavaScript(`
let mu = 12.3456
let base = "A"
{
  formatted: f"mean={mu:.2f}",
  label: match base { "A" => "adenine", _ => "other" },
  recovered: try { assert false, "boom" } catch err { err },
  legacy: map([1, 2], fn(value) -> value + 1)
}
  `).replace(/\nresult;\s*$/, "\nreturn result;");
  const featureResult = await new Function(
    "bio",
    "bl",
    `return (async () => { ${languageFeatures} })()`,
  )(bio, session);
  assert.equal(featureResult.formatted, "mean=12.35");
  assert.equal(featureResult.label, "adenine");
  assert.match(featureResult.recovered, /boom/);
  assert.deepEqual(featureResult.legacy, [2, 3]);
});
