// The database functions send their requests through Node: what they ask, and
// what they do with a refusal, a redirect or a busy service.

import assert from "node:assert/strict";
import test from "node:test";
import { Worker } from "node:worker_threads";

import { BioLang } from "../index.js";

// The session holds up this thread while it waits, so the server has its own.
// It answers by the last part of the address, and notes what it was asked.
const SERVER = `
const http = require("node:http");
const { parentPort } = require("node:worker_threads");
const asked = [];
let other;
const answer = (request, response) => {
  let body = "";
  request.on("data", (piece) => { body += piece; });
  request.on("end", () => {
    asked.push({ method: request.method, url: request.url, headers: request.headers, body });
    const times = asked.filter((one) => one.url === request.url).length;
    const send = (status, text, headers = {}) => { response.writeHead(status, headers); response.end(text); };
    if (request.url.includes("P00001")) return send(200, ">sp|P00001\\nMVHLT\\nPEEKS\\n");
    if (request.url.includes("BUSY")) return times === 1 ? send(503, "busy", { "retry-after": "0" }) : send(200, ">busy\\nMA\\n");
    if (request.url.includes("MOVED")) return send(302, "", { location: "http://127.0.0.1:" + other.address().port + "/P00001.fasta" });
    if (request.url.includes("ROUND")) return send(302, "", { location: request.url });
    if (request.url.includes("PAGE")) return send(200, "<!doctype html><p>Closed", { "content-type": "text/html" });
    if (request.url.includes("search")) return send(200, JSON.stringify({ result_set: [{ identifier: "1ABC" }] }), { "content-type": "application/json" });
    send(404, "no such entry");
  });
};
const first = http.createServer(answer);
other = http.createServer(answer);
first.listen(0, "127.0.0.1", () => other.listen(0, "127.0.0.1", () => parentPort.postMessage(first.address().port)));
parentPort.on("message", () => parentPort.postMessage(asked));
`;

async function serve(t) {
  const worker = new Worker(SERVER, { eval: true });
  t.after(() => worker.terminate());
  const next = () => new Promise((resolve) => worker.once("message", resolve));
  const address = `http://127.0.0.1:${await next()}`;
  for (const name of ["BIOLANG_UNIPROT_URL", "BIOLANG_PDB_SEARCH_URL"]) {
    const before = process.env[name];
    process.env[name] = name.includes("SEARCH") ? `${address}/search` : address;
    t.after(() => { if (before === undefined) delete process.env[name]; else process.env[name] = before; });
  }
  return async () => {
    const answer = next();
    worker.postMessage("asked");
    return answer;
  };
}

/** A server that answers with a first line that has no number. */
async function odd(t) {
  const worker = new Worker(`
    const server = require("node:net").createServer((socket) => socket.once("data", () => socket.end("HTTP/1.1 what\\r\\n\\r\\nMA")));
    server.listen(0, "127.0.0.1", () => require("node:worker_threads").parentPort.postMessage(server.address().port));
  `, { eval: true });
  t.after(() => worker.terminate());
  return new Promise((resolve) => worker.once("message", resolve));
}

test("a database function reads, sends and follows", async (t) => {
  const asked = await serve(t);
  const bl = await BioLang.create();
  t.after(() => bl.dispose());

  assert.equal(bl.uniprotFasta("P00001"), ">sp|P00001\nMVHLT\nPEEKS\n");
  assert.equal(bl.uniprotFasta("BUSY"), ">busy\nMA\n", "asked again after a 503");
  assert.equal(bl.uniprotFasta("MOVED"), ">sp|P00001\nMVHLT\nPEEKS\n", "a redirect is followed");
  const text = 'say "α\\β"\tand\nmore';
  assert.deepEqual(bl.pdbSearch(text), ["1ABC"]);

  const seen = await asked();
  assert.deepEqual(seen.map((one) => one.method), ["GET", "GET", "GET", "GET", "GET", "POST"]);
  assert.match(seen[0].headers["user-agent"], /^bio-apis/);
  const sent = seen.at(-1);
  assert.equal(sent.headers["content-type"], "application/json");
  assert.ok(JSON.stringify(JSON.parse(sent.body)).includes(JSON.stringify(text).slice(1, -1)), sent.body);
});

test("an answer is kept while the program runs", async (t) => {
  const asked = await serve(t);
  // Answers of this machine's own services are not kept; with the dot at the
  // end the name is not taken for this machine.
  process.env.BIOLANG_UNIPROT_URL = process.env.BIOLANG_UNIPROT_URL.replace("127.0.0.1", "localhost.");
  const bl = await BioLang.create();
  t.after(() => bl.dispose());
  for (let i = 0; i < 3; i++) assert.equal(bl.uniprotFasta("P00001"), ">sp|P00001\nMVHLT\nPEEKS\n");
  assert.equal((await asked()).length, 1, "asked once for three calls");
  assert.throws(() => bl.uniprotFasta("NONE"), /HTTP 404/);
  assert.throws(() => bl.uniprotFasta("NONE"), /HTTP 404/);
  assert.equal((await asked()).length, 3, "a refusal is not kept");
  process.env.BIOLANG_API_CACHE = "0";
  t.after(() => { delete process.env.BIOLANG_API_CACHE; });
  bl.uniprotFasta("P00001");
  assert.equal((await asked()).length, 4, "BIOLANG_API_CACHE=0 asks each time");
});

test("what goes wrong is told", async (t) => {
  await serve(t);
  const bl = await BioLang.create();
  t.after(() => bl.dispose());
  assert.throws(() => bl.uniprotFasta("NONE"), /HTTP 404 .*no such entry/s);
  assert.throws(() => bl.uniprotFasta("PAGE"), /web page instead of data/);
  assert.throws(() => bl.uniprotFasta("ROUND"), /more than 5 redirects/);
  process.env.BIOLANG_UNIPROT_URL = `http://127.0.0.1:${await odd(t)}`;
  assert.throws(() => bl.uniprotFasta("P00001"), /network error/);
  process.env.BIOLANG_UNIPROT_URL = "http://127.0.0.1:1";
  assert.throws(() => bl.uniprotFasta("P00001"), /network error/);
});

test("without the network no request is made", async (t) => {
  const asked = await serve(t);
  const bl = await BioLang.create({ network: false });
  t.after(() => bl.dispose());
  assert.throws(() => bl.uniprotFasta("P00001"), /network access is disabled/);
  assert.deepEqual(await asked(), []);
});
