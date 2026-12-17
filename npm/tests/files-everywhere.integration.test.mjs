// The calls in crates/bl-runtime/tests/fixtures/files/steps.txt, which the
// native build runs too (files_everywhere_tests.rs): reading by region,
// alignments, trimming and writing give here what they give there.

import assert from "node:assert/strict";
import fs from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { BioLang } from "../index.js";

const repository = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const fixtures = path.join(repository, "crates/bl-runtime/tests/fixtures/files");
const lines = (name) => fs.readFileSync(path.join(fixtures, name), "utf8").split(/\r?\n/);

function folder(t) {
  const made = fs.mkdtempSync(path.join(tmpdir(), "biolang-files-"));
  t.after(() => fs.rmSync(made, { recursive: true, force: true }));
  return made;
}

test("files are read and written as in the native build", async (t) => {
  const cwd = folder(t);
  for (const line of lines("files.txt").filter(Boolean)) {
    const [name, from] = line.split(" ");
    fs.copyFileSync(path.join(repository, from), path.join(cwd, name));
  }
  const bl = await BioLang.create({ cwd, write: true });
  t.after(() => bl.dispose());
  const steps = lines("steps.txt");
  const different = [];
  steps.forEach((line, at) => {
    if (!line || line.startsWith("#") || line.startsWith("= ")) return;
    if (line.startsWith("let ")) {
      assert.equal(bl.run(line).error ?? null, null, line);
      return;
    }
    let answer;
    try {
      answer = bl.evalValue(`str(${line})`);
    } catch (error) {
      answer = `error: ${error.message}`;
    }
    answer = answer.replaceAll("\\", "\\\\").replaceAll("\n", "\\n");
    if (`= ${answer}` !== steps[at + 1]) different.push([line, `= ${answer}`, steps[at + 1]]);
  });
  assert.deepEqual(different, []);
  // Nothing half-written stays.
  assert.deepEqual(fs.readdirSync(cwd).filter((name) => name.endsWith(".part")), []);
});

test("a session writes files only when it was opened to", async (t) => {
  const cwd = folder(t);
  const bl = await BioLang.create({ cwd });
  t.after(() => bl.dispose());
  assert.throws(() => bl.writeText("new.txt", "text"), /BioLang\.create\(\{ write: true \}\)/);
  assert.throws(() => bl.writeFasta([{ id: "a", seq: "ACGT" }], "new.fa"), /write: true/);
  assert.deepEqual(fs.readdirSync(cwd), []);
});

test("a write that fails leaves the file that was there", async (t) => {
  const cwd = folder(t);
  const bl = await BioLang.create({ cwd, write: true });
  t.after(() => bl.dispose());
  bl.writeText("kept.fa", "what was there");
  assert.throws(() => bl.writeFasta([{ id: "a", seq: "ACGT" }, 5], "kept.fa"));
  assert.equal(fs.readFileSync(path.join(cwd, "kept.fa"), "utf8"), "what was there");
  assert.deepEqual(fs.readdirSync(cwd), ["kept.fa"]);
});

test("a long name is no reason to lose a file", async (t) => {
  const cwd = folder(t);
  const bl = await BioLang.create({ cwd, write: true });
  t.after(() => bl.dispose());
  const name = "n".repeat(247) + ".fa";
  try {
    fs.writeFileSync(path.join(cwd, name), "what was there");
  } catch {
    return t.skip("no file here may have a name this long");
  }
  assert.throws(() => bl.writeFasta([{ id: "a", seq: "ACGT" }, 5], name));
  assert.equal(fs.readFileSync(path.join(cwd, name), "utf8"), "what was there");
  bl.writeText(name, "new");
  assert.equal(fs.readFileSync(path.join(cwd, name), "utf8"), "new");
  assert.deepEqual(fs.readdirSync(cwd), [name]);
});

test("what stopped programs and sessions left behind is not in the way", async (t) => {
  const cwd = folder(t);
  const bl = await BioLang.create({ cwd, write: true });
  const other = await BioLang.create({ cwd, write: true });
  t.after(() => other.dispose());
  for (let n = 0; n < 60; n++) fs.writeFileSync(path.join(cwd, `.bl-${process.pid}-${n}.part`), "old");
  other.writeText("new.txt", "other");
  bl.writeText("new.txt", "text");
  assert.equal(fs.readFileSync(path.join(cwd, "new.txt"), "utf8"), "text");
  const before = fs.readdirSync(cwd).length;

  // As when the module stops in the middle of a file.
  const number = globalThis.__blFetch.createFile("half.txt");
  globalThis.__blFetch.writeFile(number, new Uint8Array([65]));
  assert.equal(fs.readdirSync(cwd).length, before + 1);
  bl.dispose();
  assert.equal(fs.readdirSync(cwd).length, before);
});

test("a checkpoint is in the home folder, and needs write: true", async (t) => {
  const home = folder(t);
  const before = { HOME: process.env.HOME, USERPROFILE: process.env.USERPROFILE };
  Object.assign(process.env, { HOME: home, USERPROFILE: home });
  t.after(() => {
    for (const [name, value] of Object.entries(before)) {
      if (value === undefined) delete process.env[name];
      else process.env[name] = value;
    }
  });
  const bl = await BioLang.create({ cwd: folder(t), write: true });
  t.after(() => bl.dispose());
  assert.equal(bl.resumeCheckpoint("step-1"), null);
  assert.deepEqual({ ...bl.checkpoint("step-1", { genes: ["TP53"], n: 2 }) }, { genes: ["TP53"], n: 2 });
  assert.ok(fs.existsSync(path.join(home, ".biolang/checkpoints/step-1.json")));
  const later = await BioLang.create({ cwd: folder(t) });
  t.after(() => later.dispose());
  assert.deepEqual({ ...later.resumeCheckpoint("step-1") }, { genes: ["TP53"], n: 2 });
  assert.throws(() => later.checkpoint("step-2", 1), /write: true/);
});

test("every writer writes on Node, and the readers take a path", async (t) => {
  const cwd = folder(t);
  fs.writeFileSync(path.join(cwd, "reads.fq"), "@r1\nACGTACGT\n+\nIIIIIIII\n@r2\nGGCC\n+\nIIII\n");
  const bl = await BioLang.create({ cwd, write: true });
  t.after(() => bl.dispose());
  const run = (source) => {
    const result = bl.run(source);
    assert.equal(result.error ?? null, null, source);
  };
  run('let t = table({gene: ["TP53", "MYC"], count: [3, 5]})');
  run('write_csv(t, "t.csv")');
  run('write_tsv(t, "t.tsv")');
  run('write_json({a: 1}, "a.json")');
  run('write_text("t.txt", "hello")');
  run('write_lines("l.txt", ["a", "b"])');
  run('write_fasta([{id: "s1", seq: "ACGT"}], "s.fa")');
  run('write_fastq(read_fastq("reads.fq"), "copy.fq")');
  run('save_svg(plot(t, {x: "gene", y: "count", type: "bar"}), "p.svg")');
  assert.equal(fs.readFileSync(path.join(cwd, "t.csv"), "utf8"), "gene,count\nTP53,3\nMYC,5\n");
  assert.equal(fs.readFileSync(path.join(cwd, "t.tsv"), "utf8"), "gene\tcount\nTP53\t3\nMYC\t5\n");
  assert.deepEqual(JSON.parse(fs.readFileSync(path.join(cwd, "a.json"), "utf8")), { a: 1 });
  assert.equal(fs.readFileSync(path.join(cwd, "t.txt"), "utf8"), "hello");
  assert.match(fs.readFileSync(path.join(cwd, "s.fa"), "utf8"), /^>s1\nACGT/);
  assert.equal(fs.readFileSync(path.join(cwd, "copy.fq"), "utf8"), fs.readFileSync(path.join(cwd, "reads.fq"), "utf8"));
  assert.match(fs.readFileSync(path.join(cwd, "p.svg"), "utf8"), /^<\?xml|^<svg/);

  assert.equal(bl.evalValue('fastq_stats("reads.fq").n_reads'), 2);
  assert.equal(bl.evalValue('read_stats("reads.fq").total_reads'), 2);
});
