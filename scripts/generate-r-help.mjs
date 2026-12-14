#!/usr/bin/env node
/**
 * Writes crates/bl-r/inst/builtins.tsv, what bl_help("align") shows in R: each
 * builtin's signature, summary and example. Built from
 * desktop/src/generated/builtin-metadata.json (from `bl metadata`), as the
 * Python stubs are; check-generated.mjs fails when it is out of date.
 *
 *   node scripts/generate-r-help.mjs
 */

import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const metadata = JSON.parse(await readFile(path.join(root, "desktop", "src", "generated", "builtin-metadata.json"), "utf8"));

// One line a builtin: a backslash, a line break and a tab are written as \\, \n and \t.
const cell = (text) => (text ?? "").replace(/\\/g, "\\\\").replace(/\r?\n/g, "\\n").replace(/\t/g, "\\t");
const rows = [...metadata.builtins]
  .sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0))
  .map((b) => [b.name, b.signature, b.summary, b.example].map(cell).join("\t"));
await writeFile(path.join(root, "crates", "bl-r", "inst", "builtins.tsv"), `${["name\tsignature\tsummary\texample", ...rows].join("\n")}\n`, "utf8");
console.log(`crates/bl-r/inst/builtins.tsv: ${rows.length} builtins`);
