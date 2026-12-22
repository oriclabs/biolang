#!/usr/bin/env node
/**
 * Writes crates/bl-r/inst/builtins.tsv, what bl_help("align") shows in R: each
 * builtin's signature, summary and example. Built from
 * desktop/src/generated/builtin-metadata.json (from `bl metadata`), as the
 * Python stubs are; check-generated.mjs fails when it is out of date.
 *
 * Also writes crates/bl-r/inst/packages.tsv: each function of the bundled
 * packages in PACKAGES (scripts/lib/builtin-shapes.mjs; now `apis`), from
 * desktop/src/generated/package-metadata.json, treated as a builtin named
 * "apis.ncbi_gene", with its parameters' R names and its fewest and most
 * arguments (a parameter with a default is optional; -1 is no limit), and
 * whether its plain name works too (flat: bl$ncbi_gene, for compatibility;
 * builtins.tsv then carries its help under that name unless a builtin has it). `bl$apis$ncbi_gene("TP53")` calls
 * one, `bl$apis$` completes the names, and bl_help("apis.ncbi_gene") shows
 * its help. The first call in a session imports the package there as
 * __bl_apis (R/biolang.R).
 *
 *   node scripts/generate-r-help.mjs
 */

import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { PACKAGES, flatFunctions, packageFunctions, parameterNames, slotsOf } from "./lib/builtin-shapes.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const metadata = JSON.parse(await readFile(path.join(root, "desktop", "src", "generated", "builtin-metadata.json"), "utf8"));

// One line a builtin: a backslash, a line break and a tab are written as \\, \n and \t.
const cell = (text) => (text ?? "").replace(/\\/g, "\\\\").replace(/\r?\n/g, "\\n").replace(/\t/g, "\\t");
// With, for compatibility, the functions of the `flat` packages under their
// plain names where no builtin has the name (bl$ncbi_gene, bl_help("ncbi_gene")).
const packageMetadata = JSON.parse(await readFile(path.join(root, "desktop", "src", "generated", "package-metadata.json"), "utf8"));
const rows = [...metadata.builtins, ...flatFunctions(packageMetadata, metadata.builtins)]
  .sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0))
  .map((b) => [b.name, b.signature, b.summary, b.example].map(cell).join("\t"));
await writeFile(path.join(root, "crates", "bl-r", "inst", "builtins.tsv"), `${["name\tsignature\tsummary\texample", ...rows].join("\n")}\n`, "utf8");
console.log(`crates/bl-r/inst/builtins.tsv: ${rows.length} builtins`);

// The bundled packages' functions, one line each, sorted by package, then
// name. Their R parameters are the signature's names; one R reserves, or
// `session`, which every such function takes last, gets "Arg" added; a
// `...rest` parameter is R's `...`.
const R_RESERVED = new Set(`if else repeat while function for next break TRUE FALSE NULL Inf NaN NA
  NA_integer_ NA_real_ NA_character_ NA_complex_ in session`.split(/\s+/));
const functions = packageFunctions(packageMetadata);
const packageRows = functions.map((f) => {
  const shape = slotsOf(f);
  const names = parameterNames(shape, (base) => base, R_RESERVED);
  const required = shape.slots.filter((slot) => slot.required).length;
  const flat = PACKAGES.some((p) => p.name === f.package && p.flat);
  return [f.name, f.signature, f.summary, f.example, f.package, f.function, names.slots.join(","),
    String(required), shape.rest ? "-1" : String(shape.slots.length), flat ? "1" : "0"]
    .map(cell).join("\t");
});
await writeFile(path.join(root, "crates", "bl-r", "inst", "packages.tsv"),
  `${["name\tsignature\tsummary\texample\tpackage\tfunction\tparameters\trequired\tmost\tflat", ...packageRows].join("\n")}\n`, "utf8");
console.log(`crates/bl-r/inst/packages.tsv: ${packageRows.length} package functions`);
