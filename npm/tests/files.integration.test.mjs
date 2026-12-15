// Binary formats in the browser build: a page hands over a file's bytes with
// registerFile (or its bridge answers syncBytes), and read_sav, read_dta,
// read_excel, read_pzfx, read_xpt, read_sas, read_mzml, read_h5ad and read_10x_h5 read them as the
// native build reads the disk.

import assert from "node:assert/strict";
import fs, { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";
import { gzipSync } from "node:zlib";

import { BioLang } from "../index.js";
import { BioLangSession } from "../session.js";

const packageRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const fixtures = path.resolve(packageRoot, "..", "crates", "bl-runtime", "tests", "fixtures");
const fixture = (name) => readFileSync(path.join(fixtures, name));

async function session(bridge) {
  globalThis.window = globalThis;
  globalThis.__blFetch = bridge;
  const wasm = await import(pathToFileURL(path.join(packageRoot, "pkg-web", "bl_wasm.js")).href);
  await wasm.default({
    module_or_path: readFileSync(path.join(packageRoot, "wasm", "bl_wasm_bg.wasm")),
  });
  wasm.init();
  return new BioLangSession(wasm);
}

function value(bl, source) {
  const result = bl.run(source);
  assert.equal(result.ok, true, result.error ?? `failed: ${source}`);
  return result.value;
}

test("registered files are read by the binary-format readers", async () => {
  const bl = await session({ sync: () => "ERROR:offline test" });
  bl.registerFile("survey.sav", fixture("stat_formats/survey_none.sav"));
  bl.registerFile("data/survey.dta", fixture("stat_formats/survey_v15.dta"));
  bl.registerFile("outbreak.xlsx", fixture("excel/outbreak.xlsx"));
  bl.registerFile("assays.pzfx", fixture("pzfx/assays.pzfx"));
  bl.registerFile("dm.xpt", fixture("sas/dm_v8.xpt"));
  bl.registerFile("rle.sas7bdat", fixture("sas/pandas/test2.sas7bdat"));
  bl.registerFile("run.mzML.gz", fixture("mzml/combos.mzML.gz"));
  bl.registerFile("lzf.h5ad", fixture("h5ad/lzf.h5ad"));
  bl.registerFile("latest.h5ad", fixture("h5ad/latest.h5ad"));
  bl.registerFile("legacy.h5ad", fixture("h5ad/legacy.h5ad"));
  bl.registerFile("filtered.h5", fixture("h5ad/tenx_v3.h5"));

  assert.equal(value(bl, 'nrow(read_sav("survey.sav"))'), "5");
  assert.equal(value(bl, 'ncol(read_sav("survey.sav"))'), "9");
  assert.equal(value(bl, 'nrow(read_dta("./data/survey.dta"))'), "5");
  assert.equal(value(bl, 'excel_sheets("outbreak.xlsx")'), "[cases, labs]");
  assert.equal(value(bl, 'nrow(read_excel("outbreak.xlsx"))'), "8");
  assert.equal(value(bl, 'pzfx_tables("assays.pzfx")'), "[IC50 assay, Cytokine summary, Grades]");
  assert.equal(value(bl, 'xpt_members("dm.xpt")'), "[DEMOGRAPHICS]");
  assert.equal(value(bl, 'col(read_xpt("dm.xpt"), "VISITDT") |> first()'), '"2024-01-15"');
  assert.equal(value(bl, 'nrow(read_sas("rle.sas7bdat"))'), "10");
  // gzip, zlib and MS-Numpress all decode in the browser build.
  assert.equal(value(bl, 'read_mzml("run.mzML.gz") |> col("mz") |> first() |> len()'), "15");
  // HDF5: LZF, the newest layout, anndata's pre-0.7 layout, a Cell Ranger matrix.
  assert.equal(value(bl, 'read_h5ad("lzf.h5ad").n_cells'), "7");
  assert.equal(value(bl, 'col(read_h5ad("latest.h5ad").obs, "cell_type") |> first()'), '"T"');
  assert.equal(value(bl, 'col(read_h5ad("legacy.h5ad").obs, "louvain") |> first()'), '"T cells"');
  assert.equal(value(bl, 'read_10x_h5("filtered.h5").n_genes'), "5");

  // Writing has nowhere to go in the browser, and says so.
  const written = bl.run('write_excel(read_excel("outbreak.xlsx"), "copy.xlsx")');
  assert.equal(written.ok, false);
  assert.match(written.error, /cannot write/);

  bl.unregisterFile("survey.sav");
  const gone = bl.run('read_sav("survey.sav")');
  assert.equal(gone.ok, false);
  assert.match(gone.error, /read_sav\(\).*survey\.sav/s);
  bl.clearFiles();
});

// R's write.csv output as records: quoted fields stay text, the rest are numbers.
function csvRecords(name) {
  const [head, ...lines] = fixture(name).toString("utf8").trim().split(/\r?\n/);
  const columns = head.split(",").map((c) => c.replaceAll('"', ""));
  return lines.map((line) =>
    Object.fromEntries(
      line.split(",").map((cell, i) => [
        columns[i],
        cell.startsWith('"') ? cell.replaceAll('"', "") : Number(cell),
      ]),
    ),
  );
}

test("mixed models fit in the browser build", async () => {
  const bl = await session({ sync: () => "ERROR:offline test" });
  bl.setValue("sleep_rows", csvRecords("mixed/sleepstudy.csv"));
  bl.setValue("cbpp_rows", csvRecords("mixed/cbpp.csv"));
  // lme4 and lmerTest's values for these models, as mixed_tests.rs checks them.
  const fit = 'lmer("Reaction ~ Days + (Days | Subject)", table(sleep_rows))';
  assert.equal(value(bl, `round(first(${fit}.coefficients), 4)`), "251.4051");
  assert.equal(value(bl, `round(last(${fit}.df), 3)`), "17");
  const binomial = 'glmer("cbind(incidence, healthy) ~ period + (1 | herd)", table(cbpp_rows))';
  assert.equal(value(bl, `round(${binomial}.log_likelihood, 4)`), "-92.0263");
});

test("a bridge that answers syncBytes supplies files on demand", async () => {
  const asked = [];
  const bl = await session({
    sync: () => "ERROR:offline test",
    syncBytes(url) {
      asked.push(url);
      return url === "uploads/survey.dta"
        ? new Uint8Array(fixture("stat_formats/survey_v15.dta"))
        : `ERROR:no file '${url}' in this workspace`;
    },
  });
  assert.equal(value(bl, 'nrow(read_dta("uploads/survey.dta"))'), "5");
  const missing = bl.run('read_dta("uploads/other.dta")');
  assert.equal(missing.ok, false);
  assert.match(missing.error, /no file 'uploads\/other\.dta' in this workspace/);
  assert.deepEqual(asked, ["uploads/survey.dta", "uploads/other.dta"]);
});

test("a page that provides neither says how to hand a file over", async () => {
  const bl = await session({ sync: () => "ERROR:offline test" });
  const result = bl.run('read_excel("cohort.xlsx")');
  assert.equal(result.ok, false);
  assert.match(result.error, /registerFile/);
});

test("Node reads a file in pieces, not whole", async (t) => {
  const cwd = mkdtempSync(path.join(tmpdir(), "biolang-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  // Over two pieces of 1 MB, with records that cross from one to the next.
  const count = 20_000;
  const reads = Array.from({ length: count }, (_, i) =>
    `@r${i}\n${"ACGTN".repeat(12)}\n+\n${"I".repeat(60)}\n`).join("");
  writeFileSync(path.join(cwd, "reads.fastq"), reads);
  writeFileSync(path.join(cwd, "reads.fastq.gz"), gzipSync(reads));

  const bl = await BioLang.create({ cwd, network: false });
  const whole = t.mock.method(fs, "readFileSync");
  for (const file of ["reads.fastq", "reads.fastq.gz"]) {
    const total = bl.evalValue(
      `fastq("${file}") |> reduce({n: 0, bases: 0}, |a, r| {n: a.n + 1, bases: a.bases + len(r.seq)})`,
    );
    assert.deepEqual({ n: Number(total.n), bases: Number(total.bases) }, { n: count, bases: count * 60 }, file);
  }
  const stream = bl.fastq("reads.fastq");
  assert.equal(bl.streamTake(stream, 2)[1].id, "r1");
  assert.equal(bl.streamTake(stream, 2)[0].id, "r2");
  assert.equal(whole.mock.callCount(), 0);

  assert.throws(() => bl.evalValue('fastq("missing.fastq") |> collect()'), /missing\.fastq/);
});

test("Node reads compressed tables, whole and as a stream", async (t) => {
  const cwd = mkdtempSync(path.join(tmpdir(), "biolang-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const table = "gene\tn\nTP53\t7\nBRCA1\t12\n";
  writeFileSync(path.join(cwd, "counts.tsv"), table);
  writeFileSync(path.join(cwd, "counts.tsv.gz"), gzipSync(table));
  writeFileSync(path.join(cwd, "counts.csv.gz"), gzipSync(table.replaceAll("\t", ",")));

  const bl = await BioLang.create({ cwd, network: false });
  const rows = [{ gene: "TP53", n: 7 }, { gene: "BRCA1", n: 12 }];
  for (const [read, file] of [["readTsv", "counts.tsv"], ["readTsv", "counts.tsv.gz"], ["readCsv", "counts.csv.gz"]]) {
    assert.deepEqual(JSON.parse(JSON.stringify(bl[read](file).toRows())), rows, file);
    const total = bl.evalValue(`${read === "readTsv" ? "read_tsv" : "read_csv"}("${file}", {stream: true}) |> collect() |> map(|r| r.n) |> sum()`);
    assert.equal(Number(total), 19, file);
  }
  assert.throws(() => bl.readTsv("missing.tsv.gz"), /missing\.tsv\.gz/);
});
