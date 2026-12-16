#!/usr/bin/env node
/**
 * Writes crates/bl-py/python/biolang/__init__.pyi, so editors and type
 * checkers (VS Code, PyCharm, mypy, pyright) know every builtin the module
 * offers, with its parameters and a line of help. The module itself finds
 * builtins at run time, through __getattr__, which no editor can see into.
 *
 * Built from desktop/src/generated/builtin-metadata.json (from `bl metadata`),
 * so it follows the builtins as the help index does; check-generated.mjs
 * fails when it is out of date.
 *
 * Also writes one module per bundled package in PACKAGES
 * (scripts/lib/builtin-shapes.mjs; now `apis`), from
 * desktop/src/generated/package-metadata.json: biolang/apis.py, with a
 * function per function of the package, so `bl.apis.ncbi_gene("TP53")`
 * works and editors see its parameters and help. Each function is treated
 * as a builtin named "apis.ncbi_gene", with the same parameter names, result
 * types and docstrings as the builtins' stubs; a parameter with a default is
 * optional. It runs in the shared session, which imports the package as
 * __bl_apis the first time (biolang/__init__.py), and biolang/_packages.py
 * lists the modules so `bl.apis` finds its own.
 *
 *   node scripts/generate-python-stubs.mjs
 */

import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { PACKAGES, flatFunctions, isIdentifier, packageAlias, packageFunctions, parameterNames, returnTypeOf, slotsOf } from "./lib/builtin-shapes.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const metadataFile = path.join(root, "desktop", "src", "generated", "builtin-metadata.json");
const packageMetadataFile = path.join(root, "desktop", "src", "generated", "package-metadata.json");
const moduleDir = path.join(root, "crates", "bl-py", "python", "biolang");
const stubFile = path.join(moduleDir, "__init__.pyi");
// The module's own submodules, which a package's module may not replace.
const SUBMODULES = new Set(["jupyter", "mcp", "_native", "_values", "_packages"]);

// Python's keywords: neither a function nor a parameter can have these names.
const KEYWORDS = new Set([
  "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class",
  "continue", "def", "del", "elif", "else", "except", "finally", "for", "from", "global",
  "if", "import", "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise",
  "return", "try", "while", "with", "yield",
]);
// Names the module defines itself (see __init__.py); its own definitions win.
const MODULE_NAMES = new Set([
  "Session", "Value", "DNA", "RNA", "Protein", "Table", "Matrix", "BioLangError",
  "BioLangWarning", "eval", "call", "session", "version",
]);
const identifier = (name) => isIdentifier(name) && !KEYWORDS.has(name);
const RESERVED = new Set([...KEYWORDS, "named"]);

// Python's types for BioLang's, as values come back (see to_python in
// crates/bl-py/src/lib.rs).
const ELEMENTS = { Str: "str", Int: "int", Float: "float", Bool: "bool", Record: "Dict[str, Any]", DNA: "DNA", RNA: "RNA", Protein: "Protein" };
const RETURNS = { ...ELEMENTS, Table: "Table", List: "List[Any]" };

/**
 * Builtins that answer a list with a list, though their metadata names the
 * type for one value.
 */
const EACH = new Set(["error_rate", "gc_content", "max_phred", "mean_phred", "min_phred"]);

function returnType(builtin) {
  const type = EACH.has(builtin.name) ? null : returnTypeOf(builtin);
  if (type !== "List") return RETURNS[type] ?? "Any";
  // List[Str] and List[Record{gene, p}] say what is in it.
  const item = builtin.signature.match(/(?:→|->)\s*List\[(\w+)(?:\{[^{}]*\})?\]$/)?.[1];
  return `List[${ELEMENTS[item] ?? "Any"}]`;
}

/**
 * The parameters by place, then `named` ones: keyword arguments go to
 * the builtin as the record of options it takes last.
 */
function signature(builtin) {
  const shape = slotsOf(builtin);
  const names = parameterNames(shape, (base) => base, RESERVED);
  const parts = shape.slots.map((slot, i) => `${names.slots[i]}: Any${slot.required ? "" : " = ..."}`);
  if (parts.length) parts.push("/");
  if (shape.rest) parts.push(`*${names.rest}: Any`);
  if (shape.slots.length || shape.rest) parts.push("**named: Any");
  return parts.join(", ");
}

/**
 * A package function's parameters: by place or by name, those with a
 * default optional (None, not given: left to the package's default), a
 * `...rest` parameter as *rest.
 */
function packageSignature(builtin) {
  const shape = slotsOf(builtin);
  const names = parameterNames(shape, (base) => base, KEYWORDS);
  const parts = shape.slots.map((slot, i) => `${names.slots[i]}: Any${slot.required ? "" : " = None"}`);
  if (shape.rest) parts.push(`*${names.rest}: Any`);
  const passed = [...names.slots, ...(shape.rest ? [`*${names.rest}`] : [])];
  return { declared: parts.join(", "), passed };
}

/** The import lines a package module needs for the result types it names. */
function importsFor(types) {
  const words = new Set(types.join(" ").match(/\w+/g));
  // Dict and Optional for update and version, which every package module has.
  const typing = ["Any", "Dict", "List", "Optional"].filter((name) => name === "Any" || name === "Dict" || name === "Optional" || words.has(name));
  const own = ["DNA", "Protein", "RNA", "Table"].filter((name) => words.has(name));
  return [`from typing import ${typing.join(", ")}`, ``, `from . import ${[...own, "_package_admin", "_package_call"].join(", ")}`];
}

function docstring(builtin) {
  const lines = [builtin.signature];
  if (builtin.summary) lines.push("", builtin.summary);
  if (builtin.example) lines.push("", "Example (BioLang):", "", ...builtin.example.split("\n").map((l) => `    ${l}`));
  // Inside a """ string: keep backslashes and quotes literal, and do not let
  // a closing quote of the text run into the closing """.
  const text = lines
    .join("\n")
    .replace(/\\/g, "\\\\")
    .replace(/"""/g, '\\"\\"\\"')
    .replace(/"$/, '\\"');
  return text
    .split("\n")
    .map((line, i) => (i === 0 || line === "" ? line : `    ${line}`))
    .join("\n");
}

const metadata = JSON.parse(await readFile(metadataFile, "utf8"));
const packageMetadata = JSON.parse(await readFile(packageMetadataFile, "utf8"));
// The builtins, and, for compatibility, the functions of the `flat` packages
// under their plain names (bl.ncbi_gene) where no builtin has the name; the
// documented form is bl.apis.ncbi_gene.
const builtins = [...metadata.builtins, ...flatFunctions(packageMetadata, metadata.builtins)]
  .filter((b) => identifier(b.name) && !MODULE_NAMES.has(b.name))
  .sort((a, b) => a.name.localeCompare(b.name));

const out = [
  "# Generated by scripts/generate-python-stubs.mjs from `bl metadata`; do not edit.",
  "# A parameter is Any: each takes more than one type, and BioLang checks it at the call.",
  "# The apis package's functions that were builtins before 1.10 stay under their plain",
  "# names (ncbi_gene) for compatibility; the documented form is apis.ncbi_gene (apis.py).",
  "# A result is Any where it depends on what was given.",
  "",
  "from typing import Any, Callable, Dict, List, Optional, Union",
  "",
  "from ._native import Session as Session, Value as Value, version as version",
  "from ._values import (",
  "    DNA as DNA,",
  "    RNA as RNA,",
  "    BioLangError as BioLangError,",
  "    BioLangWarning as BioLangWarning,",
  "    Matrix as Matrix,",
  "    Protein as Protein,",
  "    Table as Table,",
  ")",
  "",
  "__version__: str",
  '"""The engine\'s version, as ``"1.9.0"``: the same as ``version()``."""',
  "",
  "def session() -> Session:",
  '    """The session the module-level functions use, opened on first use."""',
  "",
  "def eval(source: str) -> Any:",
  '    """Runs BioLang source in the shared session."""',
  "",
  "def call(function: str, /, *args: Any, **options: Any) -> Any:",
  '    """Calls a builtin by name in the shared session."""',
  "",
  "class Package:",
  '    """A BioLang package\'s functions, as methods: ``bl.use("pgx").star(calls)``."""',
  "    def __getattr__(self, function: str) -> Callable[..., Any]: ...",
  "",
  "def use(name: str, session: Optional[Session] = None) -> Package:",
  '    """A BioLang package, its functions as methods: installed, bundled (``apis``) or registered."""',
  "",
  "def register_package(bundle: Union[str, Dict[str, Any]], session: Optional[Session] = None) -> str:",
  '    """Registers a package bundle (JSON text or a dict), so ``use`` and ``import`` find it by name."""',
  "",
  "# A builtin added after this file was generated, or one whose name Python",
  "# reserves (such as `assert`, reached with getattr).",
  "def __getattr__(name: str) -> Any: ...",
  "",
];
for (const builtin of builtins) {
  out.push(`def ${builtin.name}(${signature(builtin)}) -> ${returnType(builtin)}:`);
  out.push(`    """${docstring(builtin)}"""`);
  out.push("");
}

// The bundled packages: a module each, and the list __init__.py reads.
const functions = packageFunctions(packageMetadata);
const packages = [...new Set(functions.map((f) => f.package))];
for (const name of packages) {
  if (SUBMODULES.has(name) || MODULE_NAMES.has(name) || metadata.builtins.some((b) => b.name === name)) {
    throw new Error(`Python: the package ${name} would have the name of a builtin or of the module's own`);
  }
}
const written = [];
for (const name of packages) {
  const listed = functions.filter((f) => f.package === name);
  const lines = [
    `# Generated by scripts/generate-python-stubs.mjs from the bundled packages' metadata`,
    `# (desktop/src/generated/package-metadata.json); do not edit.`,
    `# Regenerate with: node scripts/generate-python-stubs.mjs`,
    `#`,
    `# One function per function of the bundled package ${name}: bl.${name}.${listed[0].function}(...) is`,
    `# ${listed[0].function}(...) after import "${name}". Each runs in the shared session (bl.session()),`,
    `# which imports the package as ${packageAlias(name)} the first time, then calls`,
    `# "${packageAlias(name)}.${listed[0].function}" by name; the private name keeps the session's own`,
    `# variables apart, and a new shared session imports again. Parameters and results are`,
    `# as in __init__.pyi; a parameter with a default (max = 10) is optional, and None leaves`,
    `# it to the default. A name Python reserves gets "_" added.`,
    ``,
    `"""The functions of the bundled BioLang package \`\`${name}\`\`, run in the shared session."""`,
    ``,
    ...importsFor(listed.map(returnType)),
    ``,
    `__all__ = [${[...listed.map((f) => (identifier(f.function) ? f.function : `${f.function}_`)), "update", "version"].map((n) => JSON.stringify(n)).join(", ")}]`,
  ];
  if (listed.some((f) => f.function === "update" || f.function === "version")) {
    throw new Error(`Python: the package ${name} has a function named update or version, which every package module has`);
  }
  for (const builtin of listed) {
    const fn = identifier(builtin.function) ? builtin.function : `${builtin.function}_`;
    const { declared, passed } = packageSignature(builtin);
    const shape = slotsOf(builtin);
    const required = shape.slots.filter((slot) => slot.required).length;
    lines.push(``, ``);
    lines.push(`def ${fn}(${declared}) -> ${returnType(builtin)}:`);
    lines.push(`    """${docstring(builtin)}"""`);
    lines.push(`    return _package_call(${JSON.stringify(name)}, ${JSON.stringify(builtin.function)}, ${required}, ${passed.join(", ")})`);
  }
  // As the shared session's own calls, so installing is not limited by what
  // the package's code may do.
  lines.push(
    ``, ``,
    `def update(version: Optional[str] = None) -> Dict[str, Any]:`,
    `    """package_update("${name}", version?) -> Record{name, installed, builtin, used, path, changed}`,
    ``,
    `    Installs the newest release of the package ${name} from the BioLang Registry, or the`,
    `    release given (an older one rolls back to it), checking its signature and every file's`,
    `    SHA-256; the next session imports it. version: a release such as "1.10.1"; None for`,
    `    the newest."""`,
    `    return _package_admin("package_update", ${JSON.stringify(name)}, version)`,
    ``, ``,
    `def version() -> Dict[str, Any]:`,
    `    """package_version("${name}") -> Record{name, installed, builtin, used, path}`,
    ``,
    `    The versions of the package ${name}: installed (in ~/.biolang/packages), builtin (in`,
    `    this BioLang) and used (the one an import gets)."""`,
    `    return _package_admin("package_version", ${JSON.stringify(name)})`,
  );
  lines.push(``);
  const file = path.join(moduleDir, `${name}.py`);
  await writeFile(file, lines.join("\n"), "utf8");
  written.push(`${path.relative(root, file)}: ${listed.length} functions`);
}
// After the module's own imports, so a checker knows bl.apis; and the
// helper the package modules call, so a checker of those knows it.
out.splice(out.indexOf(")") + 1, 0, ...packages.map((name) => `from . import ${name} as ${name}`));
out.splice(out.indexOf("# A builtin added after this file was generated, or one whose name Python"), 0,
  "def _package_call(package: str, function: str, required: int, *arguments: Any) -> Any:",
  '    """Calls a function of a bundled package (bl.apis) in the shared session."""',
  "def _package_admin(builtin: str, package: str, *arguments: Any) -> Any:",
  '    """package_update or package_version for a bundled package, in the shared session."""',
  "");
await writeFile(path.join(moduleDir, "_packages.py"), [
  `# Generated by scripts/generate-python-stubs.mjs; do not edit.`,
  `# The bundled packages with a module here (${packages.map((name) => `${name}.py`).join(", ")}):`,
  `# bl.${packages[0]} imports biolang.${packages[0]}.`,
  ``,
  `PACKAGES = (${packages.map((name) => JSON.stringify(name)).join(", ")}${packages.length === 1 ? "," : ""})`,
  ``,
  `# For compatibility, the functions of the packages that were builtins before`,
  `# 1.10, also under their plain names (bl.ncbi_gene, called by that name; the`,
  `# engine loads the package on first use). The documented form is bl.apis.ncbi_gene.`,
  `FLAT = frozenset((`,
  ...functions.filter((f) => PACKAGES.some((p) => p.name === f.package && p.flat)).map((f) => `    ${JSON.stringify(f.function)},`),
  `))`,
  ``,
].join("\n"), "utf8");

await writeFile(stubFile, out.join("\n"), "utf8");
console.log(`${path.relative(root, stubFile)}: ${builtins.length} builtins; ${written.join("; ")}`);
