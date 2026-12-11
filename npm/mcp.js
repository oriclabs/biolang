/**
 * Give an AI assistant the BioLang session your JavaScript program is using:
 * the tools of `bl mcp`, over a `BioLangSession` you already have.
 *
 * `tools(session)` gives the definitions and runs the calls, for any model
 * API that takes tool definitions. `serve(session)` runs an MCP server, using
 * the optional `@modelcontextprotocol/sdk` package.
 */

import { BioTableValue } from "./values.js";

/** @param {string} description */
const variable = (description) => ({ type: "string", description });

const DEFINITIONS = [
  {
    name: "eval",
    description: "Evaluate BioLang code in a persistent deterministic session and return exact structured results, stdout, and warnings.",
    input_schema: {
      type: "object",
      properties: { code: { type: "string", description: "BioLang source code to evaluate." } },
      required: ["code"],
    },
  },
  {
    name: "run_file",
    description: "Execute a local .bl BioLang script file inside the persistent session.",
    input_schema: {
      type: "object",
      properties: { path: { type: "string", description: "Path to the .bl script file." } },
      required: ["path"],
    },
  },
  {
    name: "codebook",
    description: "Return the SPSS/Stata-style variable dictionary (variable labels, value labels, declared missing codes, measurement levels, valid/missing counts) for a Table variable in the current session.",
    input_schema: {
      type: "object",
      properties: { var: variable("Name of a Table variable in the session.") },
      required: ["var"],
    },
  },
  {
    name: "inspect_table",
    description: "Inspect a Table variable's schema, dimensions, and sample rows as JSON.",
    input_schema: {
      type: "object",
      properties: {
        var: variable("Name of a Table variable in the session."),
        limit: { type: "integer", description: "Maximum number of rows to return (default 20, max 200)." },
      },
      required: ["var"],
    },
  },
  {
    name: "list_variables",
    description: "List all user-defined variables in the current BioLang session with their types and summaries.",
    input_schema: { type: "object", properties: {} },
  },
  {
    name: "list_builtins",
    description: "Search BioLang's built-in functions by what they do. Every word of the filter must appear in a function's name, signature, category or summary. Returns each match's signature and one-line summary.",
    input_schema: {
      type: "object",
      properties: {
        filter: { type: "string", description: "Words to search for, e.g. 'odds ratio', 'epidemic curve', 'read excel'." },
        limit: { type: "integer", description: "Maximum number of functions to return (default 100, max 500)." },
      },
    },
  },
  {
    name: "builtin_help",
    description: "The exact signature, parameters, summary and example of one BioLang builtin. Look a function up here before calling it rather than guessing its arguments; a name that is not a builtin returns the nearest names.",
    input_schema: {
      type: "object",
      properties: { name: { type: "string", description: "The builtin's name, e.g. 'glm' or 'epi_curve'." } },
      required: ["name"],
    },
  },
  {
    name: "reset_session",
    description: "Clear all user variables and restart the BioLang interpreter session.",
    input_schema: { type: "object", properties: {} },
  },
];

/** @param {any} value */
function deepFreeze(value) {
  if (value && typeof value === "object") {
    for (const item of Object.values(value)) deepFreeze(item);
    Object.freeze(value);
  }
  return value;
}

export const TOOL_DEFINITIONS = deepFreeze(DEFINITIONS);

export const RESET_REFUSED = "reset_session is not available here: this BioLang session belongs to the "
  + "program that started these tools, and it keeps its variables. Overwrite a variable with let, "
  + "or use new names.";

/** The most characters of a value's printed form returned as `display`, as bl mcp. */
const DISPLAY_LIMIT = 4000;
const IDENTIFIER = /^[A-Za-z_][A-Za-z0-9_]*$/;

export class ToolResult {
  constructor(text, isError = false, images = []) {
    this.text = text;
    this.isError = isError;
    this.images = Object.freeze([...images]);
    Object.freeze(this);
  }

  content() {
    return [
      { type: "text", text: this.text },
      ...this.images.map((data) => ({ type: "image", data, mimeType: "image/png" })),
    ];
  }

  toString() {
    return this.text;
  }
}

export class BioLangTools {
  #session;
  #allowReset;
  #cwd;

  constructor(session, options = {}) {
    if (!session || typeof session.run !== "function") {
      throw new TypeError("tools() needs a BioLangSession, as BioLang.create() gives");
    }
    this.#session = session;
    this.#allowReset = options.allowReset === true;
    this.#cwd = options.cwd ?? null;
  }

  get session() {
    return this.#session;
  }

  get definitions() {
    return structuredClone(DEFINITIONS);
  }

  async call(name, args = {}) {
    const input = args && typeof args === "object" && !Array.isArray(args) ? args : {};
    try {
      return await this.#dispatch(name, input);
    } catch (error) {
      return new ToolResult(error instanceof Error ? error.message : String(error), true);
    }
  }

  async #dispatch(name, args) {
    switch (name) {
      case "eval": {
        const code = stringArgument(args, "code");
        return code === null ? missing("code") : this.#eval(code);
      }
      case "run_file": {
        const path = stringArgument(args, "path");
        if (path === null) return missing("path");
        let source;
        try {
          source = await readText(path, this.#cwd);
        } catch (error) {
          return new ToolResult(`Cannot read '${path}': ${error.message}`, true);
        }
        return this.#eval(source);
      }
      case "codebook": {
        const name = stringArgument(args, "var");
        return name === null ? missing("var") : this.#codebook(name);
      }
      case "inspect_table": {
        const name = stringArgument(args, "var");
        return name === null ? missing("var") : this.#inspectTable(name, limitArgument(args, 20, 200));
      }
      case "list_variables":
        return this.#listVariables();
      case "builtin_help": {
        const wanted = stringArgument(args, "name");
        return wanted === null ? missing("name") : builtinHelp(await catalog(this.#session), wanted);
      }
      case "list_builtins":
        return listBuiltins(
          await catalog(this.#session),
          stringArgument(args, "filter") ?? "",
          limitArgument(args, 100, 500),
        );
      case "reset_session":
        if (!this.#allowReset) return new ToolResult(RESET_REFUSED, true);
        this.#session.reset();
        return new ToolResult(JSON.stringify({ status: "reset" }));
      default:
        return new ToolResult(`Unknown tool '${name}'`, true);
    }
  }

  #eval(code) {
    const run = this.#session.run(code);
    const { stdout, warnings } = splitOutput(run.output ?? "");
    if (!run.ok) {
      return new ToolResult(pretty({ error: run.error ?? "evaluation failed", stdout, warnings }), true);
    }
    const type = run.type ?? "Nil";
    const display = type === "Str" ? unquote(run.value ?? "") : (run.value ?? "");
    if (type === "Str" && display.trimStart().startsWith("<svg")) {
      return new ToolResult(pretty({
        type: "Plot",
        display: "a plot (SVG) that could not be rendered as an image here",
        svg_characters: [...display].length,
        stdout,
        warnings,
      }));
    }
    return new ToolResult(pretty({
      type,
      value: runValueToJson(type, display, run.structured, 50),
      display: shorten(display, DISPLAY_LIMIT),
      stdout,
      warnings,
    }));
  }

  /** The type of the variable `name`, or null when there is none. */
  #typeOf(name) {
    if (!IDENTIFIER.test(name)) return null;
    const run = this.#session.run(`type(${name})`);
    return run.ok ? unquote(run.value ?? "") : null;
  }

  #tableProblem(name) {
    const type = this.#typeOf(name);
    if (type === null) return new ToolResult(`Variable '${name}' is not defined in the current session`, true);
    if (type !== "Table") return new ToolResult(`Variable '${name}' has type ${type}, expected Table`, true);
    return null;
  }

  #codebook(name) {
    const problem = this.#tableProblem(name);
    if (problem) return problem;
    const facts = this.#session.evalValue(
      `{nrow: nrow(${name}), ncol: ncol(${name}), book: codebook(${name}), `
        + `meta: colnames(${name}) |> map(|c| col_meta(${name}, c))}`,
    );
    const book = facts.book;
    const at = (column) => book.columns.indexOf(column);
    const columns = book.rows.map((row, index) => {
      const meta = facts.meta[index] ?? {};
      return {
        column: meta.column ?? row[at("column")],
        dtype: row[at("dtype")],
        measure: meta.measure ?? null,
        label: meta.label ?? null,
        n_valid: plain(row[at("n_valid")]),
        n_missing: plain(row[at("n_missing")]),
        missing_codes: (meta.missing_values ?? []).map((code) => String(plain(code))),
        value_labels: Object.fromEntries(
          Object.entries(meta.value_labels ?? {}).map(([key, text]) => [key, String(text)]),
        ),
      };
    });
    return new ToolResult(pretty({
      variable: name,
      dataset_label: null,
      nrow: plain(facts.nrow),
      ncol: plain(facts.ncol),
      columns,
    }));
  }

  #inspectTable(name, limit) {
    const problem = this.#tableProblem(name);
    if (problem) return problem;
    const facts = this.#session.evalValue(
      `{nrow: nrow(${name}), book: codebook(${name}), head: head(${name}, ${limit})}`,
    );
    const dtype = facts.book.columns.indexOf("dtype");
    const nrow = plain(facts.nrow);
    const head = facts.head;
    return new ToolResult(pretty({
      dataset_label: null,
      nrow,
      ncol: head.columns.length,
      columns: [...head.columns],
      dtypes: facts.book.rows.map((row) => row[dtype]),
      rows: head.rows.slice(0, limit).map((row) => Object.fromEntries(
        head.columns.map((column, index) => [column, valueToJson(row[index], 20)]),
      )),
      truncated: nrow > limit,
    }));
  }

  #listVariables() {
    const variables = this.#session.variables()
      .slice()
      .sort((left, right) => (left.name < right.name ? -1 : left.name > right.name ? 1 : 0))
      .map((item) => {
        const type = item.typeName ?? item.type;
        let summary;
        if (type === "Table") summary = `Table(${item.rows} rows x ${item.columns} cols)`;
        else if (type === "List") summary = `List(len=${item.length})`;
        else if (type === "Record" || type === "Map") summary = `Record(${item.length ?? item.members?.length ?? 0} keys)`;
        else summary = shorten(this.#displayOf(item.name, type) ?? item.preview ?? "", 80);
        return { name: item.name, type, summary };
      });
    return new ToolResult(pretty({ variables }));
  }

  #displayOf(name, type) {
    if (!IDENTIFIER.test(name)) return null;
    const run = this.#session.run(`str(${name})`);
    if (!run.ok) return null;
    const shown = unquote(run.value ?? "");
    return ["DNA", "RNA", "Protein"].includes(type) ? `${type}(${shown})` : shown;
  }
}

export function tools(session, options = {}) {
  return new BioLangTools(session, options);
}

export async function serve(session, options = {}) {
  let Server;
  let ListToolsRequestSchema;
  let CallToolRequestSchema;
  try {
    ({ Server } = await import("@modelcontextprotocol/sdk/server/index.js"));
    ({ ListToolsRequestSchema, CallToolRequestSchema } = await import("@modelcontextprotocol/sdk/types.js"));
  } catch (error) {
    throw new Error(
      "serve() from biolang/mcp needs the MCP SDK; install it with: npm install @modelcontextprotocol/sdk",
      { cause: error },
    );
  }
  const kit = tools(session, options);
  const server = new Server(
    { name: options.name ?? "biolang", version: session.runtimeVersion?.() ?? "0.0.0" },
    { capabilities: { tools: {} } },
  );
  server.setRequestHandler(ListToolsRequestSchema, async () => ({
    tools: DEFINITIONS.map((tool) => ({
      name: tool.name,
      description: tool.description,
      inputSchema: structuredClone(tool.input_schema),
    })),
  }));
  server.setRequestHandler(CallToolRequestSchema, async (request) => {
    const result = await kit.call(request.params.name, request.params.arguments ?? {});
    return { content: result.content(), isError: result.isError };
  });
  let transport = options.transport;
  if (!transport) {
    const { StdioServerTransport } = await import("@modelcontextprotocol/sdk/server/stdio.js");
    transport = new StdioServerTransport();
  }
  await server.connect(transport);
  return server;
}

// Arguments, as bl mcp reads them.

function stringArgument(args, key) {
  return typeof args[key] === "string" ? args[key] : null;
}

function missing(key) {
  return new ToolResult(`Missing required string parameter '${key}'`, true);
}

function limitArgument(args, fallback, most) {
  const value = args.limit;
  return Number.isInteger(value) && value >= 0 ? Math.min(value, most) : fallback;
}

async function readText(path, cwd) {
  if (typeof process === "undefined" || !process.versions?.node) {
    throw new Error("files can be read only under Node");
  }
  const [{ readFile }, { resolve }] = await Promise.all([import("node:fs/promises"), import("node:path")]);
  return readFile(resolve(cwd ?? process.cwd(), path), "utf8");
}

// Values, as bl mcp gives them.

function pretty(document) {
  return JSON.stringify(document, null, 2);
}

function shorten(text, limit) {
  const characters = [...text];
  return characters.length > limit ? `${characters.slice(0, limit).join("")}...` : text;
}

/** A Str result's text: `run()` shows strings inside quotes. */
function unquote(text) {
  return text.length >= 2 && text.startsWith("\"") && text.endsWith("\"") ? text.slice(1, -1) : text;
}

/** Warnings arrive in the run's output as lines that start `Warning: `. */
function splitOutput(output) {
  let stdout = "";
  const warnings = [];
  for (const line of output.split(/(?<=\n)/)) {
    if (line.startsWith("Warning: ")) warnings.push(line.slice("Warning: ".length).replace(/\n$/, ""));
    else stdout += line;
  }
  return { stdout, warnings: warnings.join("\n") };
}

function plain(value) {
  if (typeof value === "bigint") {
    return Number.isSafeInteger(Number(value)) ? Number(value) : value.toString();
  }
  return value;
}

function finite(number) {
  if (Number.isFinite(number)) return number;
  return Number.isNaN(number) ? "NaN" : number > 0 ? "inf" : "-inf";
}

function listToJson(items, limit) {
  const shown = items.slice(0, limit).map((item) => valueToJson(item, limit));
  return items.length > limit ? { items: shown, length: items.length, truncated: true } : shown;
}

/** JSON for a value read back with `evalValue`. */
function valueToJson(value, limit) {
  if (value === null || value === undefined) return null;
  if (typeof value === "bigint") return plain(value);
  if (typeof value === "number") return finite(value);
  if (typeof value === "string" || typeof value === "boolean") return value;
  if (Array.isArray(value)) return listToJson(value, limit);
  if (value instanceof BioTableValue) {
    return {
      dataset_label: null,
      nrow: value.rows.length,
      ncol: value.columns.length,
      columns: [...value.columns],
      dtypes: null,
      rows: value.rows.slice(0, limit).map((row) => Object.fromEntries(
        value.columns.map((column, index) => [column, valueToJson(row[index], 20)]),
      )),
      truncated: value.rows.length > limit,
    };
  }
  if (value instanceof Map) {
    return Object.fromEntries([...value].map(([key, item]) => [String(key), valueToJson(item, limit)]));
  }
  const prototype = Object.getPrototypeOf(value);
  if (prototype === null || prototype === Object.prototype) {
    return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, valueToJson(item, limit)]));
  }
  return String(value);
}

/**
 * JSON for the value of an `eval`, from what `run()` reports: its type, its
 * printed form, and, for tables, lists and records, its structured form.
 */
function runValueToJson(type, display, structured, limit) {
  switch (type) {
    case "Nil": return null;
    case "Bool": return display === "true";
    case "Int": {
      const number = Number(display);
      return Number.isSafeInteger(number) ? number : display;
    }
    case "Float": {
      if (display === "inf" || display === "-inf" || display === "NaN") return display;
      const number = Number(display);
      return Number.isNaN(number) ? display : number;
    }
    case "Str": return display;
    default: break;
  }
  if (structured?.kind === "table") {
    const total = structured.totalRows ?? structured.rows.length;
    if (type === "Table") {
      return {
        dataset_label: null,
        nrow: total,
        ncol: structured.columns.length,
        columns: [...structured.columns],
        dtypes: null,
        rows: structured.rows.slice(0, limit).map((row) => Object.fromEntries(
          structured.columns.map((column, index) => [column, row[index] ?? null]),
        )),
        truncated: total > limit,
      };
    }
    if (type === "List") {
      const single = structured.columns.length === 1 && structured.columns[0] === "Value";
      const items = structured.rows.slice(0, limit).map((row) => (single ? row[0] : Object.fromEntries(
        structured.columns.map((column, index) => [column, row[index] ?? null]),
      )));
      return total > limit ? { items, length: total, truncated: true } : items;
    }
  }
  if (structured?.kind === "record" && (type === "Record" || type === "Map")) {
    return structured.value;
  }
  return display;
}

// Builtin metadata: the summaries, signatures and categories the package
// ships in generated-session-builtins.d.ts, read under Node. Elsewhere, the
// names and argument counts the engine reports.

let catalogPromise = null;

function catalog(session) {
  catalogPromise ??= loadCatalog(session).catch((error) => {
    catalogPromise = null;
    throw error;
  });
  return catalogPromise;
}

async function loadCatalog(session) {
  const entries = new Map();
  try {
    const { readFile } = await import("node:fs/promises");
    const text = (await readFile(new URL("./generated-session-builtins.d.ts", import.meta.url), "utf8"))
      .replace(/\r\n/g, "\n");
    for (const block of text.matchAll(/\/\*\*\n([\s\S]*?)\*\//g)) {
      const entry = entryFromComment(block[1]);
      if (entry) entries.set(entry.name, entry);
    }
  } catch {
    // Not Node, or the file is missing: the engine's own list follows.
  }
  for (const builtin of session.builtins()) {
    if (entries.has(builtin.name)) continue;
    const signature = session.signature?.(builtin.name) ?? `${builtin.name}(...)`;
    entries.set(builtin.name, {
      name: builtin.name,
      signature,
      category: null,
      summary: "BioLang builtin.",
      parameters: parameters(signature),
      returns: null,
      example: null,
    });
  }
  return [...entries.values()].sort((left, right) => (left.name < right.name ? -1 : left.name > right.name ? 1 : 0));
}

function entryFromComment(body) {
  const lines = body.split("\n").map((line) => line.replace(/^\s*\* ?/, "").replace(/\*\\\//g, "*/"));
  let signature = null;
  let category = null;
  let example = null;
  const summary = [];
  for (const line of lines) {
    const match = /^BioLang: `(.*)`$/.exec(line);
    if (match) signature = match[1];
    else if (line.startsWith("@category ")) category = line.slice("@category ".length).trim();
    else if (line.startsWith("@example ")) example = line.slice("@example ".length).trim();
    else if (line.trim() && !line.startsWith("@")) summary.push(line.trim());
  }
  if (!signature) return null;
  const name = signature.split("(", 1)[0].trim();
  if (!IDENTIFIER.test(name)) return null;
  const arrow = signature.indexOf("→");
  return {
    name,
    signature,
    category,
    summary: summary.join(" "),
    parameters: parameters(signature),
    returns: arrow >= 0 ? signature.slice(arrow + 1).trim() : null,
    example,
  };
}

/** The parameters between a signature's outer parentheses: `f(a, {b, c}?)` gives a, {b, c}?. */
function parameters(signature) {
  const start = signature.indexOf("(");
  if (start < 0) return [];
  const found = [];
  let depth = 0;
  let current = "";
  for (const character of signature.slice(start + 1)) {
    if ("([{".includes(character)) depth += 1;
    else if (")]}".includes(character)) {
      if (depth === 0) break;
      depth -= 1;
    }
    if (character === "," && depth === 0) {
      found.push(current.trim());
      current = "";
    } else {
      current += character;
    }
  }
  if (current.trim()) found.push(current.trim());
  return found;
}

function listBuiltins(entries, filter, limit) {
  const words = filter.split(/\s+/).filter(Boolean).map((word) => word.toLowerCase());
  const matches = entries.filter((entry) => {
    const haystack = `${entry.name} ${entry.signature} ${entry.category ?? ""} ${entry.summary}`.toLowerCase();
    return words.every((word) => haystack.includes(word));
  });
  const builtins = matches.slice(0, limit).map(({ name, signature, summary }) => ({ name, signature, summary }));
  return new ToolResult(pretty({ total_matches: matches.length, returned: builtins.length, builtins }));
}

function builtinHelp(entries, name) {
  const entry = entries.find((item) => item.name === name);
  if (entry) return new ToolResult(pretty({ ...entry }));
  const lower = name.toLowerCase();
  const suggestions = entries
    .map((item) => ({ name: item.name, distance: editDistance(lower, item.name) }))
    .filter((item) => item.distance <= Math.max(1, Math.floor(lower.length / 4)))
    .sort((left, right) => left.distance - right.distance)
    .slice(0, 3)
    .map((item) => item.name);
  for (const item of entries) {
    if (suggestions.length >= 6) break;
    if (lower && item.name.includes(lower) && !suggestions.includes(item.name)) suggestions.push(item.name);
  }
  return new ToolResult(
    suggestions.length
      ? `'${name}' is not a BioLang builtin. Did you mean: ${suggestions.join(", ")}?`
      : `'${name}' is not a BioLang builtin. Search with list_builtins, e.g. {"filter": "odds ratio"}.`,
    true,
  );
}

function editDistance(left, right) {
  let previous = Array.from({ length: right.length + 1 }, (_, index) => index);
  for (let i = 1; i <= left.length; i += 1) {
    const current = [i];
    for (let j = 1; j <= right.length; j += 1) {
      current[j] = Math.min(
        previous[j] + 1,
        current[j - 1] + 1,
        previous[j - 1] + (left[i - 1] === right[j - 1] ? 0 : 1),
      );
    }
    previous = current;
  }
  return previous[right.length];
}
