import assert from "node:assert/strict";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { BioLang } from "../index.js";
import { RESET_REFUSED, TOOL_DEFINITIONS, tools, serve } from "../mcp.js";
import { BioTableValue } from "../values.js";

const BL_MCP_TOOLS = ["eval", "run_file", "codebook", "inspect_table", "list_variables",
  "list_builtins", "builtin_help", "reset_session"];
const parsed = (result) => JSON.parse(result.text);
const repository = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");

/** A session holding a table the program set, as a host program would. */
async function hostSession() {
  const session = await BioLang.create({ network: false });
  session.setValue("visits", new BioTableValue(["site", "count"], [
    ["north", 12.5],
    ["south", 7.5],
    ["east", null],
  ]));
  return session;
}

test("the definitions are bl mcp's, renamed to input_schema", async (t) => {
  assert.deepEqual(TOOL_DEFINITIONS.map((tool) => tool.name), BL_MCP_TOOLS);
  assert.ok(Object.isFrozen(TOOL_DEFINITIONS[0].input_schema));
  const kit = tools(await hostSession());
  kit.definitions[0].name = "changed";
  assert.equal(kit.definitions[0].name, "eval");

  const source = path.join(repository, "crates", "bl-cli", "src", "mcp.rs");
  if (!existsSync(source)) {
    t.diagnostic("bl mcp's source is not beside the package; skipped the comparison");
    return;
  }
  const rust = readFileSync(source, "utf8").replace(/\r\n/g, "\n");
  const start = rust.indexOf("json!(", rust.indexOf("fn tool_definitions()")) + "json!(".length;
  const end = rust.indexOf("\n    ])\n", start) + "\n    ]".length;
  const expected = JSON.parse(rust.slice(start, end)).map(({ inputSchema, ...rest }) => ({
    ...rest,
    input_schema: inputSchema,
  }));
  assert.deepEqual(kit.definitions, expected);
});

test("eval sees the host's table and returns what bl mcp returns", async () => {
  const kit = tools(await hostSession());
  const counted = await kit.call("eval", { code: 'println("hi")\nlet n = visits |> nrow()\nn * 1.5' });
  assert.equal(counted.isError, false);
  assert.deepEqual(parsed(counted), {
    type: "Float", value: 4.5, display: "4.5", stdout: "hi\n", warnings: "",
  });

  const table = parsed(await kit.call("eval", { code: "visits |> head(2)" }));
  assert.equal(table.type, "Table");
  assert.deepEqual(table.value.columns, ["site", "count"]);
  assert.deepEqual(table.value.rows[0], { site: "north", count: 12.5 });
  assert.equal(table.value.nrow, 2);

  const text = parsed(await kit.call("eval", { code: '"a" + "b"' }));
  assert.deepEqual([text.value, text.display], ["ab", "ab"]);
  const long = parsed(await kit.call("eval", { code: "range(0, 60)" })).value;
  assert.deepEqual([long.items.length, long.length, long.truncated], [50, 60, true]);
});

test("warnings and errors come back as bl mcp reports them", async () => {
  const kit = tools(await hostSession());
  const warned = parsed(await kit.call("eval", { code: `
    let a = table({chrom: ["chr1"], start: [0], end: [10]})
    let b = table({chrom: ["1"], start: [0], end: [10]})
    bed_intersect(a, b) |> nrow()
  ` }));
  assert.match(warned.warnings, /chr/);
  assert.equal(warned.stdout, "");

  const failed = await kit.call("eval", { code: "1 / 0" });
  assert.equal(failed.isError, true);
  assert.match(parsed(failed).error, /division by zero/);

  for (const [name, key] of [["eval", "code"], ["run_file", "path"], ["codebook", "var"],
    ["inspect_table", "var"], ["builtin_help", "name"]]) {
    const result = await kit.call(name, {});
    assert.deepEqual([result.text, result.isError], [`Missing required string parameter '${key}'`, true]);
  }
  const unknown = await kit.call("nope", {});
  assert.deepEqual([unknown.text, unknown.isError], ["Unknown tool 'nope'", true]);
});

test("list_variables, inspect_table and codebook read the session", async () => {
  const session = await hostSession();
  const kit = tools(session);
  await kit.call("eval", { code: 'let big = visits |> filter(|r| r.count > 10)\nlet seq = dna"ATGC"' });
  const listing = parsed(await kit.call("list_variables", {})).variables;
  assert.deepEqual(listing, [
    { name: "big", type: "Table", summary: "Table(1 rows x 2 cols)" },
    { name: "seq", type: "DNA", summary: "DNA(ATGC)" },
    { name: "visits", type: "Table", summary: "Table(3 rows x 2 cols)" },
  ]);

  const inspected = parsed(await kit.call("inspect_table", { var: "visits", limit: 2 }));
  assert.equal(inspected.nrow, 3);
  assert.deepEqual(inspected.dtypes, ["str", "dbl"]);
  assert.equal(inspected.rows.length, 2);
  assert.equal(inspected.truncated, true);
  const wrong = await kit.call("inspect_table", { var: "seq" });
  assert.equal(wrong.text, "Variable 'seq' has type DNA, expected Table");
  const absent = await kit.call("codebook", { var: "absent" });
  assert.equal(absent.text, "Variable 'absent' is not defined in the current session");

  await kit.call("eval", { code: 'let visits = visits |> set_var_label("count", "Visits per week")' });
  const book = parsed(await kit.call("codebook", { var: "visits" }));
  const count = book.columns[1];
  assert.deepEqual([count.column, count.label, count.n_valid, count.n_missing], ["count", "Visits per week", 2, 1]);
});

test("run_file reads a path relative to cwd", async () => {
  const folder = mkdtempSync(path.join(tmpdir(), "biolang-mcp-"));
  try {
    writeFileSync(path.join(folder, "script.bl"), "let from_file = 41 + 1\nfrom_file\n");
    const kit = tools(await hostSession(), { cwd: folder });
    assert.equal(parsed(await kit.call("run_file", { path: "script.bl" })).value, 42);
    const missing = await kit.call("run_file", { path: "absent.bl" });
    assert.equal(missing.isError, true);
    assert.match(missing.text, /^Cannot read 'absent\.bl': /);
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

test("reset_session is refused unless allowed", async () => {
  const session = await hostSession();
  const refused = await tools(session).call("reset_session", {});
  assert.deepEqual([refused.text, refused.isError], [RESET_REFUSED, true]);
  assert.equal(session.variables().length, 1);
  const reset = await tools(session, { allowReset: true }).call("reset_session", {});
  assert.deepEqual([reset.text, reset.isError], ['{"status":"reset"}', false]);
  assert.equal(session.variables().length, 0);
});

test("builtin_help and list_builtins read the shipped builtin docs", async () => {
  const kit = tools(await hostSession());
  const help = parsed(await kit.call("builtin_help", { name: "gc_content" }));
  assert.equal(help.name, "gc_content");
  assert.equal(help.category, "bio");
  assert.equal(help.parameters[0], "seq");
  assert.match(help.example, /gc_content/);
  const near = await kit.call("builtin_help", { name: "gccontent" });
  assert.equal(near.isError, true);
  assert.match(near.text, /Did you mean: gc_content/);
  const found = parsed(await kit.call("list_builtins", { filter: "epidemic curve" }));
  assert.ok(found.builtins.some((entry) => entry.name === "epi_curve"));
  const capped = parsed(await kit.call("list_builtins", { limit: 3 }));
  assert.equal(capped.returned, 3);
  assert.ok(capped.total_matches > 500);
});

test("serve() answers an MCP client", async (t) => {
  let Client;
  let InMemoryTransport;
  try {
    ({ Client } = await import("@modelcontextprotocol/sdk/client/index.js"));
    ({ InMemoryTransport } = await import("@modelcontextprotocol/sdk/inMemory.js"));
  } catch {
    t.skip("@modelcontextprotocol/sdk is not installed");
    return;
  }
  const [clientSide, serverSide] = InMemoryTransport.createLinkedPair();
  const server = await serve(await hostSession(), { name: "biolang-test", transport: serverSide });
  const client = new Client({ name: "test", version: "0.0.0" });
  await client.connect(clientSide);
  try {
    const listed = await client.listTools();
    assert.deepEqual(listed.tools.map((tool) => tool.name), BL_MCP_TOOLS);
    assert.deepEqual(listed.tools[0].inputSchema.required, ["code"]);
    const answer = await client.callTool({ name: "eval", arguments: { code: "nrow(visits)" } });
    assert.equal(answer.isError, false);
    assert.equal(JSON.parse(answer.content[0].text).value, 3);
    const refused = await client.callTool({ name: "reset_session", arguments: {} });
    assert.equal(refused.isError, true);
  } finally {
    await client.close();
    await server.close();
  }
});
