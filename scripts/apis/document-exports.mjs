#!/usr/bin/env node
/**
 * Writes the `##` help above each function in packages/apis/src/mod.bl
 * from the builtin it replaces: the summary and the return type of BioLang
 * 1.9.1's builtin of the same name, so `help`, the workbench and the typed
 * SDK methods describe the package function as they described the builtin.
 *
 *   node scripts/apis/document-exports.mjs <builtin-metadata.json of 1.9.1>
 *
 * A function that already has `##` lines above it is left as it is, so help
 * written by hand is never overwritten. Run it after adding functions.
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const modPath = path.join(root, "packages", "apis", "src", "mod.bl");
const metadataPath = process.argv[2];
if (!metadataPath) {
  console.error("usage: node scripts/apis/document-exports.mjs <1.9.1 builtin-metadata.json>");
  process.exit(2);
}
const byName = new Map(JSON.parse(fs.readFileSync(metadataPath, "utf8")).builtins.map((b) => [b.name, b]));
const lines = fs.readFileSync(modPath, "utf8").split(/\r?\n/);
const out = [];
const missing = [];
let added = 0;
for (const line of lines) {
  const match = line.match(/^fn\s+([A-Za-z_]\w*)\s*\(/);
  if (match) {
    const previous = out.length ? out[out.length - 1].trim() : "";
    const builtin = byName.get(match[1]);
    if (!previous.startsWith("##")) {
      if (builtin) {
        out.push(`## ${builtin.summary.replace(/\s+/g, " ").trim()}`);
        if (builtin.returnType) out.push(`## -> ${builtin.returnType}`);
        added += 1;
      } else {
        missing.push(match[1]);
      }
    }
  }
  out.push(line);
}
fs.writeFileSync(modPath, out.join("\n"));
console.log(`documented ${added} function(s)`);
if (missing.length) console.log(`no 1.9.1 builtin for: ${missing.join(", ")} (write their ## help by hand)`);
