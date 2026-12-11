#!/usr/bin/env node
/** Differential checks for the readable BioLang-to-JavaScript path. */
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { isDeepStrictEqual } from "node:util";
import * as bio from "../npm/dsl.js";
import { BioLang } from "../npm/index.js";

const cases = [
  "mean([1, 2, 3])",
  'gc_content(dna("ATGC"))',
  'gc_content(dna"ATGC")',
  'iupac_match(dna"AAATTC", "RAATTC")',
  "round(mean([1, 2, 3, 8]), 2)",
  "[mean([1, 2, 3]), median([1, 5, 9])]",
  "let report = summary([1, 2, 3])\nreport.mean",
  "pipeline qc { stage raw -> [1, 2, 3] stage count -> len(raw) }\nqc",
  "pipeline qc(values) { stage count -> len(values) }\nqc([1, 2, 3])",
  // Where JavaScript's operators differ from BioLang's.
  "5 / 2",
  "-7 / 2",
  "let x = 5\nlet y = 2\nx / y",
  "let n = len([1, 2, 3])\nn / 2",
  "10 / 4.0",
  "mean([1, 2]) / 2",
  'f"{5 / 2}"',
  "9007199254740993",
  "9007199254740993 + 0",
  "3 * 1000000000000000000",
  '"ab" * 3',
  "if [] { 1 } else { 2 }",
  "if {} { 1 } else { 2 }",
  'let s = ""\n1 if s else 2',
  "let xs = []\n!xs",
  "true && nil",
  "nil || 5",
  "let r = {a: nil}\nr?.a?.b",
  "[1, 2, 3] |> map(|x| x / 2)",
  "let x = 5\nx = 2.5\nx / 2",
  "idiv(7, 2)",
  "idiv(-7, 2)",
  "let big = 9007199254740993\nbig / 2",
  "let big = 9007199254740993\nlet r = 1.5\nr * big",
  // `-`, `%`, `**`, comparisons, bitwise operators and `in`.
  "-7 % 2",
  "7.5 % 2",
  "let big = 9007199254740993\nbig % 2",
  "let big = 9007199254740993\nbig - 1",
  "let x = 2.5\nx - 1",
  "2 ** 62",
  "2 ** -1",
  "let big = 9007199254740993\nbig ** 1",
  "5 / -2",
  "nil < 1",
  "let af = [0.35, 0.1]\naf > 0.3",
  "let big = 9007199254740993\nbig > 1",
  '"a" < "b"',
  "5 & 3",
  "1 << 62",
  "-8 >> 1",
  "let big = 9007199254740993\nbig & 1",
  '"a" in {a: 1}',
  "1 in {a: 1}",
  "[1, 2] in [[1, 2]]",
  '"bc" in "abc"',
  "2 not in [1, 3]",
  // JavaScript spellings: list spread, arrow functions, null.
  "let xs = [2, 3]\n[1, ...xs, 4]",
  "[1, 2] |> map(x => x * 2)",
  "let add = (a, b) => a + b\nadd(1, 2)",
  "null",
  "let r = {a: null}\nr.a ?? 5",
];

// Programs that use a BioLang construct with no plain JavaScript form: these
// use the builder form and must still give BioLang's value.
const builderCases = [
  "typeof(5 / 2)",
];

// Errors must stay errors.
const errorCases = [
  ["let n = 0\n7 / n", /division by zero/],
  ["let n = 0\nidiv(7, n)", /division by zero/],
  ['let s = "abc"\ns / 2', /cannot apply '\/'/],
  ["nil / 2", /cannot apply '\/'/],
  ['"ab" * -1', /cannot apply '\*'/],
  ["let n = 0\n7 % n", /modulo by zero/],
  ['let s = "ab"\n[...s]', /cannot spread Str into a list/],
  ["nil - 1", /cannot apply '-'/],
  ['"a" - 1', /cannot apply '-'/],
  ['"a" < 1', /cannot compare/],
  ["2 in 5", /'in' not supported/],
  ["2 ** 63", /integer overflow/],
  ["1 << 64", /integer overflow/],
  ["let m = 9223372036854775807\nm + 1", /integer overflow/],
  ["let m = 9223372036854775807\nm * 2", /integer overflow/],
];

// Corpus programs print; only their values are compared.
const bl = await BioLang.create({ network: false, onOutput: () => {} });
try {
  for (const source of cases) {
    const expected = bl.evalValue(source);
    const generated = bl.transpileJavaScript(source);
    assert.doesNotMatch(
      generated,
      /bio\.program\(/,
      `equivalence fixture unexpectedly used structural mode: ${source}`,
    );
    const actual = await evaluateGenerated(generated, bl);
    assert.deepEqual(actual, expected, `BioLang and JavaScript differ for: ${source}`);
  }

  for (const source of builderCases) {
    bl.reset();
    const expected = bl.evalValue(source);
    const generated = bl.transpileJavaScript(source);
    assert.match(generated, /bl\.evalValue\(bio\.program\(/, `expected the builder form for: ${source}`);
    bl.reset();
    const actual = await evaluateGenerated(generated, bl);
    assert.deepEqual(actual, expected, `BioLang and JavaScript differ for: ${source}`);
  }

  for (const [source, message] of errorCases) {
    bl.reset();
    assert.throws(() => bl.evalValue(source), message, `BioLang should fail: ${source}`);
    const generated = bl.transpileJavaScript(source);
    bl.reset();
    await assert.rejects(evaluateGenerated(generated, bl), message, `JavaScript should fail: ${source}`);
  }

  const corpus = trackedBioLangFiles();
  const report = await compareCorpus(corpus, bl);
  assert.equal(
    report.mismatches.length,
    0,
    report.mismatches.map(item => `${item.path}: ${item.error}`).join("\n"),
  );
  assert.ok(report.compared >= 100, `only ${report.compared} corpus programs were comparable`);
  console.log(
    `${report.compared} deterministic corpus programs matched ` +
    `(${report.builder} through the builder form); ` +
    `${report.runtimeSkipped} needed unavailable I/O/runtime state, ` +
    `${report.handleBound} passed a session-only value (such as a variant) to a JavaScript callback, ` +
    `${report.nondeterministic} were non-deterministic, and ` +
    `${report.staticSkipped} were outside the bounded execution set.`,
  );
} finally {
  bl.dispose();
}

console.log(
  `${cases.length} readable JavaScript equivalence cases, ${builderCases.length} builder cases ` +
  `and ${errorCases.length} error cases matched BioLang.`,
);

function trackedBioLangFiles() {
  return execFileSync("git", ["ls-files", "-z", "*.bl"], {
    cwd: new URL("..", import.meta.url),
  }).toString("utf8").split("\0").filter(Boolean);
}

function eligibleCorpusSource(source) {
  if (source.length > 10_000) return false;
  // Keep this CI pass bounded and side-effect free. Unsupported runtime state
  // is measured separately below; potentially unbounded loops and host I/O
  // are not started in the first place.
  return !/(?:^|\n)\s*(?:import|from)\s/m.test(source)
    && !/\bwhile\b/.test(source)
    && !/\b(?:read_|write_|fetch_|save_|download|blast|checkpoint|bench|time_it|timestamp|sleep|exit|to_stream|stream_|par_)\w*\s*\(/.test(source);
}

async function compareCorpus(paths, session) {
  const report = {
    compared: 0,
    staticSkipped: 0,
    builder: 0,
    runtimeSkipped: 0,
    handleBound: 0,
    nondeterministic: 0,
    mismatches: [],
  };
  for (const path of paths) {
    const source = readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
    if (!eligibleCorpusSource(source)) {
      report.staticSkipped += 1;
      continue;
    }
    const generated = session.transpileJavaScript(source);
    const direct = generated.startsWith("// Direct JavaScript API;");
    if (process.env.BIOLANG_EQUIVALENCE_PROGRESS) console.error(`equivalence: ${path}`);
    const first = evaluateBioLang(source, session);
    if (!first.ok) {
      report.runtimeSkipped += 1;
      continue;
    }
    const second = evaluateBioLang(source, session);
    if (!second.ok || !isDeepStrictEqual(first.value, second.value)) {
      report.nondeterministic += 1;
      continue;
    }
    try {
      resetAndSeed(session);
      const actual = await evaluateGenerated(generated, session);
      if (!isDeepStrictEqual(actual, first.value)) {
        report.mismatches.push({
          path,
          error: `expected ${preview(first.value)}, got ${preview(actual)}`,
        });
      } else {
        report.compared += 1;
        if (!direct) report.builder += 1;
      }
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      // A JavaScript callback receives plain values, and some values (variants,
      // streams, genomes, aligned reads...) stay in the session by design, so a
      // program that hands one to a callback cannot run as JavaScript yet.
      if (/must remain a session-bound BioLang handle/.test(message)) {
        report.handleBound += 1;
        continue;
      }
      report.mismatches.push({ path, error: message });
    }
  }
  return report;
}

function evaluateBioLang(source, session) {
  try {
    resetAndSeed(session);
    return { ok: true, value: session.evalValue(source) };
  } catch (error) {
    return { ok: false, error };
  }
}

function resetAndSeed(session) {
  session.reset();
  session.callValue("set_seed", [0x5eed]);
}

function evaluateGenerated(generated, session) {
  const executable = generated.replace(
    /\n([A-Za-z_$][A-Za-z0-9_$]*|null);\s*((?:\/\/[^\n]*\s*)*)$/,
    "\nreturn $1;\n$2",
  );
  return new Function(
    "bio",
    "bl",
    `return (async () => { ${executable}\n})()`,
  )(bio, session);
}

function preview(value) {
  try {
    const rendered = JSON.stringify(value);
    return (rendered ?? String(value)).slice(0, 240);
  } catch {
    return String(value).slice(0, 240);
  }
}
