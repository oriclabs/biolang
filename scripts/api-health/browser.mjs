#!/usr/bin/env node
// Which database clients work from a web page. A browser lets a page read
// another site's answer only when that site allows it (CORS), and many
// biological databases do not. This calls each case of cases.json in headless
// Chromium, through biolang/worker on a page of its own origin, and sorts them:
//
//   works    the page got an answer that passed the case's check
//   blocked  the browser refused the request (no CORS, or a header the site
//            does not allow); the same call works from the CLI and the SDKs
//   failed   the call reached the service and went wrong, or took too long
//
//   node scripts/api-health/browser.mjs [--write] [--only a,b] [--summary file]
//
// --write updates packages/apis/browser-access.json, the table the docs show.
// Without it the run reports how today's answers differ from that table and
// exits 1 when one does. It needs the npm package built (scripts/build-npm.mjs)
// and Playwright with Chromium.

import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, "..", "..");
const npm = path.join(repo, "npm");
const args = process.argv.slice(2);
const option = (name, fallback) => {
  const at = args.indexOf(name);
  return at >= 0 ? args[at + 1] : fallback;
};
const only = option("--only", null);
const summaryPath = option("--summary", null);
const tablePath = path.join(repo, "packages", "apis", "browser-access.json");
const timeoutMs = Number(option("--timeout", "60")) * 1000;

const { chromium } = await import(process.env.PLAYWRIGHT_MODULE ?? "playwright");
const cases = JSON.parse(fs.readFileSync(path.join(here, "cases.json"), "utf8"))
  .filter((entry) => !entry.expectError && !entry.needsEnv && (!only || only.split(",").includes(entry.name)));

const types = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm", ".json": "application/json" };
const server = http.createServer((request, response) => {
  const url = new URL(request.url, "http://x").pathname;
  if (url === "/") {
    response.writeHead(200, { "content-type": "text/html" });
    response.end('<!doctype html><script type="module">import { BioLangWorker } from "/worker.js"; window.BioLangWorker = BioLangWorker; window.ready = true;</script>');
    return;
  }
  const file = path.join(npm, decodeURIComponent(url));
  if (!file.startsWith(npm) || !fs.existsSync(file) || fs.statSync(file).isDirectory()) {
    response.writeHead(404);
    response.end();
    return;
  }
  response.writeHead(200, { "content-type": types[path.extname(file)] ?? "application/octet-stream" });
  fs.createReadStream(file).pipe(response);
}).listen(0, "127.0.0.1");
await new Promise((resolve) => server.on("listening", resolve));

const browser = await chromium.launch();
const page = await browser.newPage();
await page.goto(`http://127.0.0.1:${server.address().port}/`);
await page.waitForFunction(() => window.ready === true);
await page.evaluate(async () => {
  window.bl = await BioLangWorker.create({ onOutput: () => {} });
});

const DEFAULT_CHECK = 'r != nil and to_string(r) != "" and to_string(r) != "[]" and to_string(r) != "{}"';
// What a browser says when it will not let the page have the answer.
const REFUSED = /Failed to load|NetworkError|Network error|CORS|Access-Control|XMLHttpRequest|status 0|\b0 for\b/i;

const results = {};
for (const entry of cases) {
  const code = `let r = ${entry.call}\n${entry.check ?? DEFAULT_CHECK}`;
  const outcome = await page.evaluate(async ({ code, timeoutMs }) => {
    let timer;
    const late = new Promise((resolve) => {
      timer = setTimeout(async () => {
        await window.bl.cancel();
        resolve({ ok: false, message: "took too long" });
      }, timeoutMs);
    });
    const ran = window.bl.evalValue(code).then(
      (value) => ({ ok: value === true, message: value === true ? "" : "the answer did not pass the check" }),
      (error) => ({ ok: false, message: String(error?.message ?? error) }),
    );
    const result = await Promise.race([ran, late]);
    clearTimeout(timer);
    return result;
  }, { code, timeoutMs });
  const status = outcome.ok ? "works" : REFUSED.test(outcome.message) ? "blocked" : "failed";
  results[entry.name] = { status, ...(outcome.ok ? {} : { reason: outcome.message.split("\n")[0].slice(0, 200) }) };
  console.log(`${status.padEnd(8)} ${entry.name}${outcome.ok ? "" : `  (${results[entry.name].reason})`}`);
}
await browser.close();
server.close();

const known = fs.existsSync(tablePath) ? JSON.parse(fs.readFileSync(tablePath, "utf8")).clients ?? {} : {};
const changed = Object.entries(results)
  .filter(([name, now]) => now.status !== "failed" && known[name] && known[name] !== now.status)
  .map(([name, now]) => `${name}: ${known[name]} → ${now.status}`);

if (args.includes("--write")) {
  // A failure says nothing about the browser: the table keeps what was known.
  const clients = { ...known };
  for (const [name, now] of Object.entries(results)) if (now.status !== "failed") clients[name] = now.status;
  const sorted = Object.fromEntries(Object.keys(clients).sort().map((name) => [name, clients[name]]));
  fs.writeFileSync(tablePath, `${JSON.stringify({
    about: "Whether each apis client works from a web page (browser CORS). Written by scripts/api-health/browser.mjs --write; every client works from the CLI and the SDKs.",
    checked: new Date().toISOString().slice(0, 10),
    clients: sorted,
  }, null, 2)}\n`);
  console.log(`wrote ${path.relative(repo, tablePath)}`);
}

const count = (status) => Object.values(results).filter((r) => r.status === status).length;
const lines = [
  "## Database clients from a web page",
  "",
  `${count("works")} work, ${count("blocked")} are refused by the browser, ${count("failed")} failed for another reason.`,
  "",
  ...(changed.length ? ["Changed since the table in packages/apis/browser-access.json:", "", ...changed.map((c) => `- ${c}`), ""] : []),
  "| Client | From a page |",
  "| --- | --- |",
  ...Object.entries(results).map(([name, r]) => `| ${name} | ${r.status}${r.reason ? ` (${r.reason.replace(/\|/g, "/")})` : ""} |`),
];
if (summaryPath) fs.writeFileSync(summaryPath, `${lines.join("\n")}\n`);
console.log(`\n${count("works")} work, ${count("blocked")} blocked, ${count("failed")} failed`);
if (changed.length) console.log(`changed: ${changed.join("; ")}`);
process.exit(!args.includes("--write") && changed.length ? 1 : 0);
