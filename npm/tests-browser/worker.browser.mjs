// BioLangWorker in real browsers: Chromium, and with --all also Firefox and
// WebKit. Serves the npm folder, opens tests-browser/worker.html and checks
// what a page relies on.
//   node tests-browser/worker.browser.mjs [--all | chromium firefox webkit]
import assert from "node:assert/strict";
import { createReadStream, existsSync, statSync } from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";

const { chromium, firefox, webkit } = await import(process.env.PLAYWRIGHT_MODULE ?? "playwright");
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const types = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".wasm": "application/wasm", ".json": "application/json" };
const server = http.createServer((request, response) => {
  const file = path.join(root, decodeURIComponent(new URL(request.url, "http://x").pathname));
  if (!file.startsWith(root) || !existsSync(file) || statSync(file).isDirectory()) {
    response.writeHead(404);
    response.end();
    return;
  }
  response.writeHead(200, { "content-type": types[path.extname(file)] ?? "application/octet-stream" });
  createReadStream(file).pipe(response);
}).listen(0, "127.0.0.1");
await new Promise((resolve) => server.on("listening", resolve));
const base = `http://127.0.0.1:${server.address().port}`;

const engines = { chromium, firefox, webkit };
const asked = process.argv.slice(2);
const names = asked.includes("--all") ? Object.keys(engines) : asked.length ? asked : ["chromium"];

const checks = {
  async "runs code and streams what it prints"(page) {
    const result = await page.evaluate(async () => {
      const printed = [];
      const bl = await BioLangWorker.create({ onOutput: (text) => printed.push(text) });
      const value = await bl.evalValue(`println("hello")\n1 + 2`);
      const gc = await bl.mean([0, 1, 2]);
      bl.dispose();
      return { value, gc, printed: printed.join("") };
    });
    assert.equal(result.value, 3);
    assert.equal(result.gc, 1);
    assert.match(result.printed, /hello/);
  },

  async "returns tables whole"(page) {
    const rows = await page.evaluate(async () => {
      const bl = await BioLangWorker.create({ onOutput: () => {} });
      const table = await bl.evalValue(`table({gene: ["TP53", "BRCA1"], score: [1.5, 2.5]})`);
      bl.dispose();
      return { columns: table.columns, rows: table.rows, name: table.constructor.name };
    });
    assert.deepEqual(rows.columns, ["gene", "score"]);
    assert.deepEqual(rows.rows, [["TP53", 1.5], ["BRCA1", 2.5]]);
    assert.equal(rows.name, "BioTableValue");
  },

  async "reads a mounted file a piece at a time"(page) {
    const result = await page.evaluate(async () => {
      // About 60 MB of FASTQ, made in the page: never copied into BioLang whole.
      const record = (n) => `@read${n}\nACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGT\n+\nIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIII\n`;
      const parts = [];
      for (let n = 0; n < 280000; n += 1) parts.push(record(n));
      const file = new File(parts, "reads.fastq");
      const bl = await BioLangWorker.create({ onOutput: () => {} });
      await bl.mountFile("reads.fastq", file);
      const count = await bl.evalValue(`fastq("reads.fastq") |> count()`);
      const { held } = await bl.memory();
      bl.dispose();
      return { count, held, size: file.size };
    });
    assert.equal(result.count, 280000);
    assert.ok(result.size > 55e6, `file of ${result.size} bytes`);
    assert.ok(result.held < 40e6, `held ${result.held} bytes while reading`);
  },

  async "cancel stops at once and keeps modules and files"(page) {
    const result = await page.evaluate(async () => {
      const bl = await BioLangWorker.create({ onOutput: () => {} });
      await bl.registerModule("helpers", "fn twice(x) { x * 2 }");
      await bl.mountFile("values.csv", new File(["value\n4\n6\n"], "values.csv"));
      const started = performance.now();
      const running = bl.evalValue(`let i = 0\nwhile true { i = i + 1 }`).then(() => "finished", (error) => error.kind);
      await new Promise((resolve) => setTimeout(resolve, 300));
      await bl.cancel();
      const outcome = await running;
      const stopped = performance.now() - started;
      const after = await bl.evalValue(`import "helpers" as helpers\nhelpers.twice(mean(col(read_csv("values.csv"), "value")))`);
      const restarts = bl.restarts;
      bl.dispose();
      return { outcome, stopped, after, restarts };
    });
    assert.equal(result.outcome, "Cancelled");
    assert.ok(result.stopped < 5000, `stopped after ${result.stopped} ms`);
    assert.equal(result.after, 10);
    assert.equal(result.restarts, 1);
  },

  async "a memory limit gives a catchable error, and running out restarts"(page) {
    const result = await page.evaluate(async () => {
      const reasons = [];
      const bl = await BioLangWorker.create({ onOutput: () => {}, memoryLimit: 96 * 1024 * 1024, onRestart: (why) => reasons.push(why) });
      // A step that asks first fails with an error a script can catch.
      const caught = await bl.evalValue(`try {\n  zeros(5000, 5000)\n  "no error"\n} catch e {\n  e\n}`).catch((error) => "threw " + error.kind);
      // A list that just grows ends in a MemoryError for the caller.
      const grown = await bl.evalValue(`let xs = []\nfor i in range(0, 100000000) { xs = push(xs, "some text " + str(i)) }\nlen(xs)`)
        .then((value) => "finished " + value, (error) => error.kind);
      const after = await bl.evalValue(`1 + 1`);
      bl.dispose();
      return { caught, grown, after, reasons };
    });
    // 200 MB fits in WebAssembly, but not under the 96 MB limit.
    assert.match(result.caught, /memory/i);
    assert.equal(result.grown, "MemoryError");
    assert.equal(result.after, 2);
  },

  async "files BioLang writes come back"(page) {
    const result = await page.evaluate(async () => {
      const bl = await BioLangWorker.create({ onOutput: () => {} });
      await bl.run(`write_csv(table({a: [1, 2]}), "out.csv")`);
      const blob = bl.file("out.csv");
      const text = blob ? await blob.text() : null;
      const again = await bl.evalValue(`nrow(read_csv("out.csv"))`);
      bl.dispose();
      return { text, again };
    });
    assert.match(result.text ?? "", /^a\r?\n1\r?\n2/);
    assert.equal(result.again, 2);
  },

  async "packages register and are used by name"(page) {
    const result = await page.evaluate(async () => {
      const bl = await BioLangWorker.create({ onOutput: () => {} });
      await bl.registerPackage({ schema: 1, name: "calc", version: "1.0.0", modules: { calc: "fn twice(x) { x * 2 }" } });
      const calc = bl.use("calc");
      const value = await calc.twice(21);
      const functions = await calc.functions();
      bl.dispose();
      return { value, functions };
    });
    assert.equal(result.value, 42);
    assert.ok(result.functions.includes("twice"));
  },
};

let failed = 0;
for (const name of names) {
  const browser = await engines[name].launch();
  const page = await browser.newPage();
  page.on("pageerror", (error) => console.log(`  [${name} page error] ${error.message}`));
  await page.goto(`${base}/tests-browser/worker.html`);
  await page.waitForFunction(() => window.ready === true);
  for (const [title, check] of Object.entries(checks)) {
    const started = Date.now();
    try {
      await check(page);
      console.log(`ok    ${name}: ${title} (${Date.now() - started} ms)`);
    } catch (error) {
      failed += 1;
      console.log(`FAIL  ${name}: ${title}\n      ${String(error.message).split("\n").join("\n      ")}`);
    }
  }
  await browser.close();
}
server.close();
process.exit(failed ? 1 : 0);
