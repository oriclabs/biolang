import assert from "node:assert/strict";
import test from "node:test";
import * as bio from "../dsl.js";

import {
  BioLang,
  BioLangError,
  BioKmerValue,
  BioMatrixValue,
  BioQualityValue,
  BioSequenceValue,
  BioTableValue,
  BioValueHandle,
} from "../index.js";

test("direct values cross the JavaScript and BioLang boundary", async (context) => {
  const bl = await BioLang.create({ network: false });
  context.after(() => bl.dispose());

  const record = bl.evalValue('{gene: "TP53", scores: [1, 2, 3]}');
  assert.equal(record.gene, "TP53");
  assert.deepEqual(record.scores, [1, 2, 3]);
  assert.equal(bl.evalValue("9007199254740993"), 9_007_199_254_740_993n);
  assert.throws(
    () => bl.setValue("rounded", 9_007_199_254_740_992),
    /pass a bigint/,
  );
  assert.equal(bl.callValue("mean", [[1, 2, 3]]), 2);

  bl.setValue("clinical", { age: 52, cohort: "case" });
  assert.equal(bl.evalValue("clinical.age"), 52);
  assert.equal(bl.getValue("clinical").cohort, "case");
  bl.setValue("tagged_record", { __biolangType: "user-data", value: 42 });
  assert.equal(bl.getValue("tagged_record").__biolangType, "user-data");

  // NaN, the infinities, -0 and whole numbers past i64 are Floats, as in
  // the other SDKs; they were refused, and -0 became Int 0.
  for (const [value, text] of [
    [Number.NaN, "NaN"], [Number.POSITIVE_INFINITY, "Infinity"],
    [Number.NEGATIVE_INFINITY, "-Infinity"], [-0, "-0.0"], [1e308, "1e308"],
  ]) {
    bl.setValue("number", value);
    assert.equal(bl.evalValue("type(number)"), "Float", text);
    assert.ok(Object.is(bl.first([value]), value), text);
  }
  bl.setValue("number", 4);
  assert.equal(bl.evalValue("type(number)"), "Int");
  bl.setValue("quality", new BioQualityValue(new Uint8Array([30, 31, 32])));
  assert.deepEqual([...bl.getValue("quality").data], [30, 31, 32]);

  const matrix = new BioMatrixValue({
    nrow: 2, ncol: 2, data: new Float64Array([1, 2, 3, 4]),
  });
  bl.setValue("measurements", matrix);
  assert.deepEqual([...bl.getValue("measurements").data], [1, 2, 3, 4]);
  assert.equal(bl.mean(matrix.data), 2.5);
  bl.setValue("nan_matrix", new BioMatrixValue({
    nrow: 1, ncol: 2, data: new Float64Array([1, Number.NaN]),
  }));
  assert.ok(Number.isNaN(bl.getValue("nan_matrix").data[1]));

  // FASTA text is read as a file is, also after a blank line.
  assert.equal(bl.readFasta("\n>a first\nAC\nGT\n>b\nG\n").length, 2);

  // A design keeps its categories on the way out and back.
  const samples = bl.table(["a", "a", "b", "b"].map((group, i) => ({ sample: `s${i + 1}`, group })));
  const design = bl.modelMatrix(samples, "~ group", { rows: "sample" });
  assert.deepEqual(design.levels, { group: ["a", "b"] });
  const counts = bl.table([
    { gene: "g1", s1: 1, s2: 1.5, s3: 3, s4: 3.5 },
    { gene: "g2", s1: 2, s2: 2.5, s3: 2, s4: 3.5 },
  ]);
  const fitted = bl.geneLmTest(bl.geneLmFit(counts, design), { factor: "group", level: "b", versus: "a" });
  assert.equal(fitted.contrast, "group: b versus a");

  const people = bl.table([
    { age: 17, height: 160, group: "A" },
    { age: 31, height: 180, group: "B" },
    { age: 44, height: null, group: "A" },
  ]);
  bl.setValue("people", people);
  const adults = bl.filter(bl.getValue("people"), (row) => row.age >= 18);
  const completeAdults = bl.dropNull(adults, "height");
  assert.ok(adults instanceof BioTableValue);
  assert.ok(completeAdults instanceof BioTableValue);
  assert.deepEqual(completeAdults.toRows(), [{ age: 31, group: "B", height: 180 }]);
});

test("what BioLang prints from direct calls reaches onOutput", async (context) => {
  const printed = [];
  const bl = await BioLang.create({ network: false, onOutput: (text) => printed.push(text) });
  context.after(() => bl.dispose());

  bl.print("from a direct call");
  assert.equal(bl.evalValue('println("from evalValue")\n5'), 5);
  bl.callValue("println", ["from callValue"]);
  assert.throws(() => bl.evalValue('println("before the error")\nerror("stop")'), /stop/);
  assert.deepEqual(printed, [
    "from a direct call",
    "from evalValue\n",
    "from callValue\n",
    "before the error\n",
  ]);
  // run() keeps returning its output in the result, as before.
  assert.equal(bl.run('println("in run")').output, "in run\n");
  assert.equal(printed.length, 4);
});

test("typed interop throws Error objects and builtins are not shadowed", async (context) => {
  const bl = await BioLang.create({ network: false });
  context.after(() => bl.dispose());

  for (const operation of [
    () => bl.getValue("missing"),
    () => bl.evalValue("let ="),
  ]) {
    assert.throws(operation, (error) => {
      assert.ok(error instanceof Error);
      assert.equal(typeof error.message, "string");
      assert.ok(error.stack);
      return true;
    });
  }

  assert.ok(bl.table([{ x: 1 }]) instanceof BioTableValue);
  assert.ok(bl.matrix([[1, 2], [3, 4]]) instanceof BioMatrixValue);
  assert.equal(bl.format("value={}", 7), "value=7");
  assert.throws(() => bl.csv("definitely-missing.csv"), Error);
  assert.equal(typeof bl.formatSource("let   x=1"), "string");

  assert.equal(bl.mean([1, 2, 3]), 2);
  const envelope = bl.invoke("mean", [1, 2, 3]);
  assert.equal(envelope.ok, true);
  assert.equal(envelope.value, "2");
  const sequence = bl.dna("ATGC");
  assert.ok(sequence instanceof BioSequenceValue);
  assert.equal(bl.gcContent(sequence), 0.5);
  assert.equal(bl.dna("ATCGNNRYSWKM").data, "ATCGNNRYSWKM");
  assert.equal(bl.toString(bl.protein("MKT")), "MKT");
  assert.throws(
    () => bl.gcContnt(sequence),
    (error) => error instanceof TypeError && /Did you mean 'gcContent'/.test(error.message),
  );
});

test("transpiled comments and nested direct calls remain executable", async (context) => {
  const bl = await BioLang.create({ network: false });
  context.after(() => bl.dispose());
  const generated = bl.transpileJavaScript(`
# Explain the IUPAC rule
println(iupac_match(dna"AAATTC", "RAATTC")) # true: R matches A or G
println(reverse_complement(dna"AAATTC")) # typed nested result stays inside one BioLang expression
  `);
  assert.match(generated, /\/\/ Explain the IUPAC rule/);
  assert.match(generated, /\/\/ true: R matches A or G/);
  assert.match(generated, /bl\.println\(bl\.iupacMatch/);
  assert.match(generated, /bl\.println\(bl\.reverseComplement/);
  const executable = generated.replace(
    /\nresult;\s*(?:\/\/[^\n]*)?\s*$/,
    "\nreturn result;",
  );
  const result = await new Function(
    "bio", "bl", `return (async () => { ${executable} })()`,
  )(bio, bl);
  assert.equal(result, null);
});

test("large values stay in Rust and handles remain session-bound", async (context) => {
  const first = await BioLang.create({ network: false });
  const second = await BioLang.create({ network: false });
  context.after(() => { first.dispose(); second.dispose(); });

  const handle = first.evalValue("[1, 2, 3, 4]", { maximumInlineBytes: 1 });
  assert.ok(handle instanceof BioValueHandle);
  assert.deepEqual(handle.page({ offset: 1, limit: 2 }), [2, 3]);
  assert.deepEqual([...handle.toFloat64Array()], [1, 2, 3, 4]);
  assert.equal(first.callValue("mean", [handle]), 2.5);
  assert.throws(() => second.callValue("mean", [handle]), /another session/);

  assert.equal(handle.dispose(), true);
  assert.throws(() => handle.page(), /disposed/);

  // A large table is read as a small one is, and no page stops short.
  const table = first.evalValue(
    'range(0, 2500) |> map(|i| {id: i, gene: "g" + str(i)}) |> to_table()',
    { maximumInlineBytes: 1 },
  );
  assert.ok(table instanceof BioValueHandle);
  assert.equal(table.toRows().length, 2500);
  assert.deepEqual({ ...table.toRows()[2499] }, { id: 2499, gene: "g2499" });
  assert.deepEqual([...table].map((row) => row.id), table.column("id"));
  assert.equal(table.column("gene")[2499], "g2499");
  assert.throws(() => table.column("nope"), /nope/);
  assert.equal(table.page().length, 100);
  assert.equal(table.page({ limit: 5000 }).length, 2500);
  assert.equal(table.page({ offset: 400, limit: 1500 }).rows[1499][0], 1899);
  const items = first.evalValue("range(0, 2500)", { maximumInlineBytes: 1 });
  assert.equal([...items].length, 2500);
  assert.throws(() => items.toRows(), /needs a Table/);
  const matrix = first.evalValue(
    "matrix(range(0, 1200) |> map(|i| [i, i * 2]))", { maximumInlineBytes: 1 },
  ).page({ limit: 2000 });
  assert.deepEqual([matrix.shape, matrix.at(1199, 1)], [[1200, 2], 2398]);

  const text = first.callValue("repeat", ["ACGT", 500_000]);
  assert.equal(typeof text, "string");
  assert.equal(text.length, 2_000_000);

  const stale = first.evalValue("[5, 6, 7]", { maximumInlineBytes: 1 });
  first.reset();
  assert.throws(() => stale.page(), (error) => {
    assert.ok(error instanceof Error);
    assert.match(error.message, /stale after reset/);
    return true;
  });
});

test("session-bound handles forward fields and dispose after callback pipelines", async () => {
  const bl = await BioLang.create({ network: false });
  const record = bl.evalValue(
    '{name: "GRCh38", chromosomes: ["chr1", "chr2"]}',
    { maximumInlineBytes: 1 },
  );
  assert.ok(record instanceof BioValueHandle);
  assert.equal(record.name, "GRCh38");
  assert.deepEqual(record.chromosomes, ["chr1", "chr2"]);
  assert.equal(record.field("name"), "GRCh38");
  assert.deepEqual(bl.map(record.chromosomes, (chromosome) => chromosome + "!"), ["chr1!", "chr2!"]);
  const genome = bl.genome("GRCh38");
  assert.ok(genome instanceof BioValueHandle);
  assert.equal(genome.name, "GRCh38");
  assert.equal(genome.chromosomes.length, 24);
  assert.doesNotThrow(() => bl.dispose());
});

test("minimizer records preserve typed k-mers without retaining the whole list", async (context) => {
  const bl = await BioLang.create({ network: false });
  context.after(() => bl.dispose());
  const minimizers = bl.minimizers(bl.dna("ATCGATCGATCGATCGATCGATCG"), 7, 11);
  assert.ok(Array.isArray(minimizers));
  assert.ok(minimizers.length > 0);
  assert.ok(minimizers[0].kmer instanceof BioKmerValue);
  assert.equal(bl.kmerDecode(minimizers[0].kmer), minimizers[0].kmer.data);
  assert.deepEqual(
    bl.map(minimizers, (entry) => entry.kmer.toString()),
    minimizers.map((entry) => entry.kmer.data),
  );
});

test("synchronous callbacks are isolated, validated, and callable by BioLang", async (context) => {
  const first = await BioLang.create({ network: false });
  const second = await BioLang.create({ network: false });
  context.after(() => { first.dispose(); second.dispose(); });

  const scale = first.registerFunction(
    "js_scale",
    { parameters: ["Number"], returns: "Number" },
    (value) => value * 2,
  );
  second.registerFunction("js_scale", (value) => value * 3);
  assert.equal(first.evalValue("js_scale(7)"), 14);
  assert.equal(second.evalValue("js_scale(7)"), 21);
  assert.throws(() => first.evalValue('js_scale("seven")'), /argument 1 must be Number/);
  assert.deepEqual(first.evalValue("map([1, 2, 3], js_scale)"), [2, 4, 6]);
  assert.deepEqual(first.callValue("map", [[1, 2, 3], scale]), [2, 4, 6]);
  assert.deepEqual(first.map([1, 2, 3], (value) => value + 10), [11, 12, 13]);
  assert.deepEqual(first.filter([1, 2, 3, 4], (value) => value % 2 === 0), [2, 4]);
  const typedSequences = [first.dna("ATGC"), first.rna("AUGC"), first.dna("NNNN")];
  assert.deepEqual(
    first.filter(typedSequences, first.isDna).map((sequence) => sequence.data),
    ["ATGC", "NNNN"],
  );
  assert.deepEqual(first.sort_by([3, 1, 2], (left, right) => left - right), [1, 2, 3]);
  assert.deepEqual(
    first.map([1, 2], (value) => first.filter([1, 2, 3], (item) => item >= value).length),
    [3, 2],
  );

  first.evalValue("fn shifted(value, amount = 1) { value + amount }");
  assert.equal(first.callNamed("shifted", [10], { amount: 5 }), 15);

  first.registerFunction("js_cross_session", (value) => {
    assert.equal(second.evalValue("js_scale(1)"), 3);
    return value + 1;
  });
  assert.deepEqual(first.evalValue("map([1, 2, 3], js_cross_session)"), [2, 3, 4]);

  first.registerFunction("js_async", async (value) => value);
  assert.throws(() => first.evalValue("js_async(1)"), (error) => {
    assert.match(error.message, /must be synchronous/);
    assert.equal((error.message.match(/JavaScript host callback 'js_async'/g) ?? []).length, 1);
    return true;
  });
  first.registerFunction("js_reenter", () => first.evalValue("1"));
  assert.throws(() => first.evalValue("js_reenter()"), /cannot re-enter/);
  assert.throws(
    () => first.registerFunction("bad_type", { returns: "Numbr" }, () => 1),
    /supported BioLang type/,
  );
  first.registerFunction("wrong_return", { returns: "String" }, () => 1);
  assert.throws(() => first.evalValue("wrong_return()"), /must return String/);
  first.evalValue("let existing = 7");
  assert.throws(
    () => first.registerFunction("existing", () => 8),
    /cannot replace existing BioLang value/,
  );
});

test("dispose is safe when requested from inside a synchronous host callback", async () => {
  const bl = await BioLang.create({ network: false });
  bl.registerFunction("js_dispose", () => {
    bl.dispose();
    return 1;
  });
  assert.equal(bl.evalValue("js_dispose()"), 1);
  await Promise.resolve();
});

test("exit and die stop a WASM run without trapping or poisoning disposal", async () => {
  for (const [source, message] of [
    ["exit()", /cannot terminate its host process/],
    ["exit(7)", /exit\(7\) requested/],
    ['die("invalid teaching data")', /invalid teaching data/],
  ]) {
    const bl = await BioLang.create({ network: false });
    const result = bl.run(source);
    assert.equal(result.ok, false);
    assert.match(result.error, message);
    assert.equal(bl.evalValue("1 + 1"), 2);
    assert.doesNotThrow(() => bl.dispose());
    await Promise.resolve();
  }
});

test("an engine error is a BioLangError, as in the other SDKs", async (context) => {
  const bl = await BioLang.create({ network: false });
  context.after(() => bl.dispose());

  const isEngineError = (message, kind) => (error) => {
    assert.ok(error instanceof BioLangError);
    assert.ok(error instanceof Error);
    assert.equal(error.name, "BioLangError");
    assert.equal(error.message, message);
    // The WebAssembly module passes on the engine's error kind too.
    assert.equal(error.kind, kind);
    assert.ok(error.hint === null || typeof error.hint === "string");
    assert.equal(String(error), `${kind}: ${message}`);
    return true;
  };
  assert.throws(() => bl.evalValue("1 / 0"), isEngineError("division by zero", "DivisionByZero"));
  assert.throws(
    () => bl.callValue("len", [42]),
    isEngineError("len() not supported for Int", "TypeError"),
  );
  assert.throws(
    () => bl.gcContent(42),
    isEngineError("gc_content() requires DNA or RNA, got Int", "TypeError"),
  );
  assert.throws(() => bl.getValue("missing"), BioLangError);
  assert.throws(() => bl.define("broken", bio.raw("1 / 0")), BioLangError);
  // run() still returns the error rather than throwing it.
  assert.equal(bl.run("1 / 0").error, "division by zero");
  // Mistakes on the JavaScript side stay JavaScript errors.
  assert.throws(() => bl.callValue("len", "not a list"), TypeError);

  const described = new BioLangError("TypeError", "bad", "pass a DNA");
  assert.equal(described.kind, "TypeError");
  assert.equal(described.hint, "pass a DNA");
  assert.equal(String(described), "TypeError: bad");
});

test("a runaway recursion is a RecursionLimit error and the session goes on", async (context) => {
  // The module's stack, then V8's, ran out and trapped; nothing could use
  // the session afterwards.
  const bl = await BioLang.create({ network: false });
  context.after(() => bl.dispose());
  bl.evalValue("fn depth(n) { if n == 0 { 0 } else { 1 + depth(n - 1) } }");
  assert.equal(bl.evalValue("depth(150)"), 150);
  assert.throws(() => bl.evalValue("depth(100000)"), /maximum recursion depth/);
  assert.equal(bl.evalValue("1 + 1"), 2);
  bl.evalValue("fn wide(n) { if n == 0 { 0 } else { [n] |> map(|v| wide(v - 1) + 1) |> first() } }");
  assert.throws(() => bl.evalValue("wide(100000)"), /maximum recursion depth/);
  assert.equal(bl.evalValue("depth(10)"), 10);
});

test("work too large for memory is a MemoryError and the session goes on", async (context) => {
  const bl = await BioLang.create({ network: false });
  context.after(() => bl.dispose());
  const tooLarge = (error) => error.kind === "MemoryError";
  assert.throws(() => bl.evalValue("zeros(100000000, 100000000)"), tooLarge);
  assert.throws(() => bl.evalValue('str_repeat("ACGT", 1 << 40)'), tooLarge);
  // Within what the module can count, and more than its 4 GB holds.
  assert.throws(() => bl.evalValue("zeros(20000, 20000)"), tooLarge);
  assert.equal(bl.evalValue('try { zeros(20000, 20000) } catch e { "caught" }'), "caught");
  assert.equal(bl.evalValue("1 + 1"), 2);
});

test("a stream taken in batches ends with an empty one", async (context) => {
  const bl = await BioLang.create({ network: false });
  context.after(() => bl.dispose());
  bl.evalValue("let items = to_stream([1, 2, 3])");
  const sizes = [1, 2, 3].map(() => bl.evalValue("len(stream_take(items, 2))"));
  assert.deepEqual(sizes, [2, 1, 0]);
});

test("await_all runs its futures in WebAssembly", async (context) => {
  // It started a thread for each future, which WebAssembly cannot do.
  const bl = await BioLang.create({ network: false });
  context.after(() => bl.dispose());
  assert.deepEqual(
    bl.evalValue("async fn double(x) { x * 2 }\nawait_all([double(1), double(2), double(3)])"),
    [2, 4, 6],
  );
});

test("every builtin has its JavaScript name", async (context) => {
  // read10x was no name at all: no capital shows where read_10x has its _.
  const bl = await BioLang.create({ network: false });
  context.after(() => bl.dispose());
  for (const { name } of bl.builtins()) {
    const javascript = name.replace(/_([a-z0-9])/g, (_, letter) => letter.toUpperCase());
    if (javascript === name || javascript in BioLang.prototype) continue;
    try {
      bl[javascript]();
    } catch (error) {
      assert.doesNotMatch(String(error.message), /Unknown BioLang builtin/, name);
    }
  }
});

test("a large map or table is asked for any name", async (context) => {
  // HLA-A "is not a valid BioLang identifier", so its genes could not be had.
  const bl = await BioLang.create({ network: false });
  context.after(() => bl.dispose());
  const words = Array.from({ length: 60_000 }, (_, i) => `a long enough name ${i}`);
  bl.setValue("words", words);
  const map = bl.evalValue('parse_gmt("HLA-A\\tabout\\tB2M\\tTAP1\\nall\\tabout\\t" + join(words, "\\t"))');
  assert.equal(map.valueType, "Map");
  assert.deepEqual(map.field("HLA-A"), ["B2M", "TAP1"]);
  assert.throws(() => map.field("HLA-B"));
  const table = bl.evalValue('to_table(words |> map(|w| {"the word": w, n: 1}))');
  assert.equal(table.column("n").length, 60_000);
  assert.equal([...table.column("the word")][59_999], words[59_999]);
});

test("a matrix reads the same whether it is small or held as a handle", async (context) => {
  const bl = await BioLang.create({ network: false });
  context.after(() => bl.dispose());
  const source = 'cor_matrix(matrix_from_table(table({a: [1.0, 2.0, 4.0], b: [2.0, 1.0, 0.5], c: [3.0, 3.5, 5.0]}), ["a", "b", "c"]))';
  const small = bl.evalValue(source);
  const large = bl.evalValue(source, { maximumInlineBytes: 1 });
  assert.ok(small instanceof BioMatrixValue);
  assert.ok(large instanceof BioValueHandle);
  for (const m of [small, large]) {
    assert.deepEqual(m.rowNames, ["a", "b", "c"]);
    assert.deepEqual(m.columnNames, ["a", "b", "c"]);
    assert.deepEqual(m.shape, [3, 3]);
  }
  assert.deepEqual(large.toArrays(), small.toArrays());
  assert.deepEqual([...large.toFloat64Array()], [...small.toFloat64Array()]);
  assert.equal(small.toArrays()[1][0], small.at(1, 0));
  // Long names come whole, though they are a handle of their own.
  const tall = bl.evalValue('matrix_from_table(range(0, 3000) |> map(|i| {x: float(i)}) |> to_table(), ["x"])', { maximumInlineBytes: 1 });
  assert.equal(tall.toArrays().length, 3000);
  assert.equal(tall.columnNames[0], "x");
  // Copied once: a loop over the names does not copy them again each time.
  assert.equal(tall.rowNames, tall.rowNames);
  const list = bl.evalValue("range(0, 2500)", { maximumInlineBytes: 1 });
  assert.throws(() => list.toArrays(), /needs a Matrix/);
});
