// The tumour functions and @parallel give in JavaScript what they give
// natively (crates/bl-runtime/tests/tumor_tests.rs): there, the numbers come
// from SciPy.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { BioLang } from "../index.js";

const fixtures = path.join(
  path.dirname(fileURLToPath(import.meta.url)),
  "../../crates/bl-runtime/tests/fixtures/tumor",
);
const file = (name) => path.join(fixtures, name).replaceAll("\\", "/");
const expected = fs.readFileSync(file("expected.tsv"), "utf8").trim().split(/\r?\n/).slice(1)
  .map((line) => line.split("\t"));

test("msi_score reads two BAM files and agrees with SciPy", async () => {
  const bl = await BioLang.create();
  const sites = bl.microsatellites(file("reference.fa"));
  const msi = bl.msiScore(file("tumor.bam"), file("normal.bam"), sites);
  const unstable = expected.filter((row) => Number(row[7]) < 0.05).length;
  assert.equal(msi.tested, expected.length);
  assert.equal(msi.unstable, unstable);
  assert.ok(Math.abs(msi.score - (100 * unstable) / expected.length) < 1e-9);
  bl.dispose();
});

test("@parallel gives the result of the function without it", async () => {
  const bl = await BioLang.create();
  const run = (decorator) =>
    bl.run(`set_seed(3)\n${decorator}fn f(x) { [x * x, random()] }\nrange(0, 20) |> map(f) |> map(|r| r[0])`);
  assert.deepEqual(run("@parallel(workers: 4)\n"), run(""));
  bl.dispose();
});
