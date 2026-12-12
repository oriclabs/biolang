#!/usr/bin/env node
// Writes THIRD_PARTY_LICENSES.txt: the licence texts of every crate linked
// into what BioLang ships, of the code and data those crates bundle, and of
// the Rust standard library.
//
//   node scripts/dependency-licences.mjs                  # everything built from the workspace
//   node scripts/dependency-licences.mjs --only wasm      # one build: programs, c, python, wasm
//   node scripts/dependency-licences.mjs --manifest DIR/Cargo.toml   # the R package (BUILDS.r)
//   ... --out FILE    (default target/THIRD_PARTY_LICENSES.txt)
//
// It compiles nothing: `cargo tree` says which crates each build links (for
// its targets and features, without build-time, test and macro crates),
// `cargo metadata` where they are, and their own files hold the texts.
//
// The result is never committed. Cargo.lock is not in this repository, so
// each build resolves its own versions and a committed list would describe
// some other build. Instead everything that ships a binary makes it, or is
// given it, from the Cargo.lock it was built with:
// the workflows' `versions` job hands the other jobs the two together, and
// the npm and R packages run this as they are packed.
//
// It fails on a crate whose text it cannot give, or whose licence deny.toml
// does not allow, and lists what a person should look at.

import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
export const LICENCES = "THIRD_PARTY_LICENSES.txt";

const DESKTOP = [
  "x86_64-unknown-linux-gnu",
  "aarch64-unknown-linux-gnu",
  "x86_64-apple-darwin",
  "aarch64-apple-darwin",
  "x86_64-pc-windows-msvc",
];
const MOBILE = [
  "aarch64-linux-android",
  "armv7-linux-androideabi",
  "x86_64-linux-android",
  "aarch64-apple-ios",
  "aarch64-apple-ios-sim",
  "x86_64-apple-ios",
];

/** What is shipped: packages (each with the features it ships) and targets. */
export const BUILDS = {
  programs: { packages: ["bl-cli", "bl-lsp", "bl-convert"], targets: DESKTOP }, // release.yml
  c: { packages: ["bl-ffi"], targets: [...DESKTOP, ...MOBILE] }, // sdk-builds.yml
  python: { packages: ["bl-py"], targets: DESKTOP }, // features from its pyproject.toml
  wasm: { packages: ["bl-wasm"], targets: ["wasm32-unknown-unknown"] }, // build-npm.mjs, the full build
  // Built from its own manifest and lock file, so only with --manifest.
  r: { packages: ["biolang-r"], targets: [...DESKTOP.slice(0, 4), "x86_64-pc-windows-gnu"] },
};

/** Bundled code and data whose crate has no licence file for it. */
const BUNDLED = {
  "libsqlite3-sys":
    "Contains SQLite (https://sqlite.org), which its authors have dedicated to the public domain:\n" +
    "https://sqlite.org/copyright.html",
  "lzma-sys": "Contains liblzma from XZ Utils (https://tukaani.org/xz/), the part that is in the public domain.",
  "pdf-extract":
    "Contains glyph names from the Adobe Glyph List and its TeX extensions, and the character widths of\n" +
    "Adobe's 14 core PostScript fonts, taken from their AFM files. Adobe's notices are in THIRD_PARTY_NOTICES.md.",
  lopdf: "Contains glyph names from the Adobe Glyph List. Adobe's notices are in THIRD_PARTY_NOTICES.md.",
};

/** Licence files for parts of a crate that are not compiled in. */
const NOT_COMPILED = {
  "libsqlite3-sys": /^sqlcipher\//, // the `bundled` feature compiles sqlite3/
  "lzma-sys": /^xz-5\.2\/(COPYING\.|AUTHORS)/, // the command-line tools and build scripts
  "zstd-sys": /^zstd\/COPYING$/, // GPL-2.0, the alternative to zstd/LICENSE (BSD)
};
const NOT_SHIPPED_DIRS = /^(tests?|examples?|benches|fuzz|testing-tools|target)\//;

/** What deny.toml allows but is not simply permissive: named on every run. */
const LOOK_AT = /\b(MPL|EPL|CDDL|[AL]?GPL|CC-BY-SA)/;

/** Files that name such a licence, read: for parts that are not compiled in. */
const READ = ["lzma-sys xz-5.2/COPYING"];

/** With a choice of licences, the first of these is taken. */
const PREFERENCE = [
  "MIT", "MIT-0", "0BSD", "ISC", "Zlib", "BSD-2-Clause", "BSD-3-Clause", "BSL-1.0",
  "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "Unlicense", "CC0-1.0",
];

// --- Licence expressions and texts -----------------------------------------

/** "MIT OR Apache-2.0" as the alternatives it offers: [["MIT"], ["Apache-2.0"]]. */
export function alternatives(expression) {
  const tokens = expression.replaceAll("/", " OR ").match(/[()]|[^\s()]+/g) ?? [];
  let at = 0;
  const term = () => {
    if (tokens[at] === "(") {
      at += 1;
      const inner = either();
      if (tokens[at++] !== ")") throw new Error(`cannot read the licence "${expression}"`);
      return inner;
    }
    let id = tokens[at++];
    if (!id || /^(AND|OR|WITH|\))$/.test(id)) throw new Error(`cannot read the licence "${expression}"`);
    if (tokens[at] === "WITH") {
      id += ` WITH ${tokens[at + 1]}`;
      at += 2;
    }
    return [[id]];
  };
  const both = () => {
    let left = term();
    while (tokens[at] === "AND") {
      at += 1;
      const right = term();
      left = left.flatMap((a) => right.map((b) => [...new Set([...a, ...b])]));
    }
    return left;
  };
  const either = () => {
    const all = both();
    while (tokens[at] === "OR") {
      at += 1;
      all.push(...both());
    }
    return all;
  };
  const result = either();
  if (at !== tokens.length) throw new Error(`cannot read the licence "${expression}"`);
  return result;
}

const SIGNS = {
  "Apache-2.0": /apache license,? version 2\.0,? january 2004/,
  "BSL-1.0": /boost software license - version 1\.0/,
  "CC0-1.0": /cc0 1\.0 universal/,
  "CDLA-Permissive-2.0": /community data license agreement - permissive - version 2\.0/,
  "MPL-2.0": /mozilla public license,? version 2\.0/,
  "Unicode-3.0": /unicode license v3/,
  Unlicense: /this is free and unencumbered software/,
  "bzip2-1.0.6": /the origin of this software must not be misrepresented.*(redistributions of source|julian seward)/,
  GPL: /gnu (lesser |affero )?general public license/,
  "CC-BY-SA": /creative commons attribution-sharealike/,
};

/** The licences whose text is in `text`. */
export function licencesIn(text) {
  const t = text.toLowerCase().replace(/[“”]/g, '"').replace(/[^\S\n]*\n[^\S\n]*(\/\/|#|\*)?/g, " ").replace(/\s+/g, " ");
  const found = new Set(Object.keys(SIGNS).filter((id) => SIGNS[id].test(t)));
  if (/permission is hereby granted, free of charge, to any person obtaining a copy of this software/.test(t)) {
    found.add(/shall be included in all copies/.test(t) ? "MIT" : "MIT-0");
  }
  if (/permission to use, copy, modify,? (and\/or|and) distribute this software for any purpose with or without fee/.test(t)) {
    found.add(/provided that the above copyright notice/.test(t) ? "ISC" : "0BSD");
  }
  if (/redistribution and use in source and binary forms/.test(t) && !found.has("bzip2-1.0.6")) {
    found.add(/neither the name|names? of .{0,80}(contributors|may not be used)/.test(t) ? "BSD-3-Clause" : "BSD-2-Clause");
  }
  if (/altered source versions must be plainly marked/.test(t) && !found.has("bzip2-1.0.6")) found.add("Zlib");
  if (found.has("MPL-2.0")) found.delete("GPL"); // its text names the GPL
  if (/llvm exceptions to the apache 2\.0 license/.test(t)) {
    found.delete("Apache-2.0");
    found.add("Apache-2.0 WITH LLVM-exception");
  }
  return found;
}

/**
 * The texts one crate needs: `files` is its licence files ({name, text}), and
 * the answer has the files to give, the licences chosen, and those of them
 * that no file holds.
 */
export function choose(expression, files) {
  const offers = expression ? alternatives(expression) : [[]];
  const named = new Set(offers.flat());
  const own = files.filter((f) => !f.name.includes("/")).map((f) => ({ ...f, has: licencesIn(f.text) }));
  const held = new Set(own.flatMap((f) => [...f.has]));
  const rank = (ids) => Math.max(...ids.map((id) => (PREFERENCE.includes(id) ? PREFERENCE.indexOf(id) : 99)), -1);
  const lacking = (ids) => ids.filter((id) => !held.has(id));
  const chosen = [...offers].sort((a, b) => lacking(a).length - lacking(b).length || rank(a) - rank(b))[0];
  // A file is left out only when all it holds is an alternative not taken.
  const keep = own.filter(
    (f) => f.has.size === 0 || [...f.has].some((id) => chosen.includes(id) || !named.has(id)),
  );
  // Bundled parts: both of MIT and Apache in one folder is the usual choice.
  const parts = files.filter((f) => f.name.includes("/")).map((f) => ({ ...f, has: licencesIn(f.text) }));
  for (const f of parts) {
    const dir = path.posix.dirname(f.name);
    const apache = f.has.size === 1 && f.has.has("Apache-2.0");
    if (apache && parts.some((g) => path.posix.dirname(g.name) === dir && g.has.has("MIT"))) continue;
    keep.push(f);
  }
  return { files: keep, chosen, missing: lacking(chosen) };
}

// --- Crates -------------------------------------------------------------------

const cargo = (args) => {
  try {
    return execFileSync("cargo", args, { cwd: root, encoding: "utf8", maxBuffer: 1 << 28, stdio: ["ignore", "pipe", "pipe"] });
  } catch (error) {
    throw new Error(`cargo ${args[0]} failed:\n${error.stderr || error.message}`);
  }
};

/** "name version" of every crate `builds` link, ours included. */
function linked(builds, manifest) {
  const crates = new Set();
  for (const { packages, targets } of builds) {
    const out = cargo([
      "tree", "--locked", ...(manifest ? ["--manifest-path", manifest] : []),
      ...packages.flatMap((p) => ["-p", p]), ...targets.flatMap((t) => ["--target", t]),
      "-e", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}",
    ]);
    for (const line of out.split("\n")) {
      const m = line.match(/^(\S+) v(\S+)/);
      if (m) crates.add(`${m[1]} ${m[2]}`);
    }
  }
  return crates;
}

const LICENCE_FILE = /^(un)?licen[cs]e|^copying|^copyright|^notice|^patents/i;
const NOT_TEXT = /\.(rs|py|js|html|json|toml|c|h)$/i;

function licenceFiles(dir, declared) {
  const found = [];
  const walk = (rel) => {
    for (const entry of readdirSync(path.join(dir, rel), { withFileTypes: true })) {
      const name = rel + entry.name;
      if (entry.isDirectory()) {
        if (!NOT_SHIPPED_DIRS.test(`${name}/`) && entry.name !== ".git") walk(`${name}/`);
      } else if ((LICENCE_FILE.test(entry.name) && !NOT_TEXT.test(entry.name)) || name === declared) {
        found.push({ name, text: readFileSync(path.join(dir, name), "utf8") });
      }
    }
  };
  walk("");
  return found.sort((a, b) => (a.name < b.name ? -1 : 1));
}

function crates(builds, manifest) {
  const ids = linked(builds, manifest);
  const meta = JSON.parse(cargo(["metadata", "--format-version", "1", "--locked", ...(manifest ? ["--manifest-path", manifest] : [])]));
  const known = new Map(meta.packages.map((p) => [`${p.name} ${p.version}`, p]));
  const list = [];
  for (const id of [...ids].sort()) {
    const p = known.get(id);
    if (!p) throw new Error(`cargo metadata does not know ${id}`);
    if (p.source === null) continue; // ours
    const skip = NOT_COMPILED[p.name];
    list.push({
      id,
      name: p.name,
      licence: p.license,
      authors: p.authors,
      url: p.repository ?? `https://crates.io/crates/${p.name}`,
      files: licenceFiles(path.dirname(p.manifest_path), p.license_file?.replaceAll("\\", "/")).filter((f) => !skip?.test(f.name)),
      bundled: BUNDLED[p.name],
    });
  }
  return list;
}

// --- The Rust standard library -----------------------------------------------

/** Parts of it for systems nothing here is built for. */
const OTHER_SYSTEMS = /^(fortanix-sgx-abi|hermit-abi|moto-rt|r-efi|r-efi-alloc|vex-sdk|wasi|wit-bindgen|unwinding|getopts)-\d/;

/** The crates in, and the account of, the toolchain's COPYRIGHT-library.html. */
export function standardLibrary(html, rustc) {
  const plain = (s) =>
    s.replace(/<[^>]*>/g, "").replace(/&#(\d+);/g, (_, n) => String.fromCodePoint(Number(n)))
      .replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, '"').replace(/&amp;/g, "&");
  const [own, others] = html.split(/<h2 id="out-of-tree-dependencies">/);
  if (!others) throw new Error("COPYRIGHT-library.html is not laid out as expected");
  const start = own.search(/<h2 id="longer-version">|<h2 id="in-tree-files">/);
  const account = plain(own.slice(start)).split("\n").map((l) => l.trim()).join("\n").replace(/\n{2,}/g, "\n").trim();
  const list = [];
  for (const block of others.split("<h3>").slice(1)) {
    const name = plain(block.slice(0, block.indexOf("</h3>"))).replace(/^\P{ASCII}+\s*/u, "").trim();
    if (OTHER_SYSTEMS.test(name)) continue;
    const field = (label) => plain(block.match(new RegExp(`<b>${label}:</b>(.*?)</p>`, "s"))?.[1] ?? "").trim();
    const files = [...block.matchAll(/<summary><code>(.*?)<\/code><\/summary>\s*<pre>(.*?)<\/pre>/gs)].map((m) => ({
      name: plain(m[1]),
      text: plain(m[2]).replace(/^\n/, ""),
    }));
    list.push({
      id: `${name.replace(/-(\d+\.)/, " $1")} (in the Rust standard library)`,
      name,
      licence: field("License"),
      authors: field("Authors").split(", ").filter(Boolean),
      url: field("URL"),
      files,
    });
  }
  return { list, account: `The Rust standard library, as in ${rustc}\n\n${account}` };
}

function toolchain() {
  const rustc = execFileSync("rustc", ["--version"], { cwd: root, encoding: "utf8" }).trim();
  const sysroot = execFileSync("rustc", ["--print", "sysroot"], { cwd: root, encoding: "utf8" }).trim();
  const file = path.join(sysroot, "share", "doc", "rust", "COPYRIGHT-library.html");
  if (!existsSync(file)) throw new Error(`no ${file}: use a rustup toolchain, 1.86 or newer`);
  const std = standardLibrary(readFileSync(file, "utf8"), rustc);
  std.list.unshift({
    id: "the Rust standard library",
    name: "std",
    licence: "MIT OR Apache-2.0",
    authors: ["The Rust Project Developers"],
    url: "https://github.com/rust-lang/rust",
    files: [],
    expected: true,
  });
  return std;
}

// --- The file -------------------------------------------------------------------

const holders = (crate) =>
  crate.authors.length
    ? crate.authors.map((a) => a.replace(/\s*<[^>]*>/, "")).join(", ")
    : `the ${crate.name} authors (${crate.url})`;

const standardText = (id, crate) => {
  const file = path.join(root, "scripts", "licences", `${id}.txt`);
  if (!existsSync(file)) return null;
  return readFileSync(file, "utf8").replace(/\r\n/g, "\n").replace("<copyright holders>", holders(crate));
};

const tidy = (text) => text.replace(/^\uFEFF/, "").replace(/\r\n?/g, "\n").replace(/[^\S\n]+$/gm, "").replace(/^\n+|\s+$/g, "");

/** The file's text, and what a person should know about it. */
export function render(list, account = "", allowed = null) {
  const groups = new Map();
  const report = { withoutFile: [], lookAt: [], problems: [] };
  const add = (who, text) => {
    const key = text.replace(/\s+/g, " ").trim();
    if (!groups.has(key)) groups.set(key, { text: tidy(text), crates: [] });
    const { crates } = groups.get(key);
    if (!crates.includes(who)) crates.push(who);
  };
  const index = [];
  for (const crate of list) {
    const { files, chosen, missing } = choose(crate.licence, crate.files);
    // The address is where the source is, which MPL-2.0 asks to be told.
    const by = missing.length && crate.authors.length ? `, by ${holders(crate)}` : "";
    index.push(`${crate.id}: ${crate.licence ?? `see ${crate.files[0]?.name}`}${by}, ${crate.url}`);
    for (const f of files) add(f.name.includes("/") ? `${crate.id} (${path.posix.dirname(f.name)})` : crate.id, f.text);
    if (missing.length || (!crate.licence && !files.length)) {
      const texts = missing.map((id) => [id, standardText(id, crate)]);
      for (const [, text] of texts) if (text) add(crate.id, text);
      const without = texts.filter(([, text]) => !text).map(([id]) => id);
      if (without.length || !crate.licence) {
        report.problems.push(`${crate.id}: no licence text (${without.join(", ") || "none declared"}); add scripts/licences/<licence>.txt`);
      } else if (!crate.expected) {
        const has = crate.files.map((f) => f.name).join(", ");
        report.withoutFile.push(`${crate.id}: ${missing.join(" and ")}${has ? ` (its files are ${has})` : ""}`);
      }
    }
    if (crate.bundled) add(crate.id, crate.bundled);
    if (allowed && chosen.some((id) => !allowed.has(id))) report.problems.push(`${crate.id}: ${crate.licence} is not allowed by deny.toml`);
    if (!crate.licence) report.lookAt.push(`${crate.id}: declares no licence, only ${crate.files[0]?.name}`);
    if (chosen.some((id) => LOOK_AT.test(id))) report.lookAt.push(`${crate.id}: ${crate.licence}, not simply permissive`);
    // A notice can put parts of a crate under another licence than it declares.
    for (const f of files) {
      const ids = [...licencesIn(f.text)].filter((id) => LOOK_AT.test(id) && !chosen.includes(id));
      if (ids.length && !READ.includes(`${crate.name} ${f.name}`)) {
        report.lookAt.push(`${crate.id}: ${f.name} also holds or names ${ids.join(" and ")}`);
      }
    }
    if (crate.bundled?.includes("no notice")) report.lookAt.push(`${crate.id}: ${crate.bundled.replace(/\n/g, " ")}`);
  }
  const rule = "=".repeat(78);
  const wrap = (names) => {
    const lines = [""];
    for (const name of names) {
      if (lines.at(-1) && lines.at(-1).length + name.length > 76) lines.push("");
      lines[lines.length - 1] += `${lines.at(-1) ? " " : ""}${name},`;
    }
    return lines.join("\n").replace(/,$/, "");
  };
  const sections = [...groups.values()].map((g) => `${rule}\n${wrap(g.crates)}\n${rule}\n\n${g.text}\n`);
  const text = [
    "Licences of the third-party Rust crates compiled into BioLang\n",
    wrapText(
      "BioLang is under the MIT licence (LICENSE). Its binaries also contain the code listed here, " +
      "each part under its own licence. Not every part is in every binary: the list covers all the " +
      "builds this file is shipped with. THIRD_PARTY_NOTICES.md has the code and tables that are in " +
      "BioLang's own source. Where a crate offers a choice of licences, one is given.",
    ),
    `\n${index.join("\n")}\n`,
    ...sections,
    ...(account ? [`${rule}\n${tidy(account)}\n`] : []),
  ].join("\n");
  return { text, report, texts: groups.size };
}
const wrapText = (s) => s.replace(/(.{1,78})(\s+|$)/g, "$1\n").trimEnd() + "\n";

function denyAllowed() {
  const deny = readFileSync(path.join(root, "deny.toml"), "utf8");
  return new Set([...deny.match(/^allow = \[(.*?)^\]/ms)[1].matchAll(/"([^"]+)"/g)].map((m) => m[1]));
}

/** Writes `out`; throws when a text is missing or a licence is not allowed. */
export function write(out, { only, manifest, log = console.error } = {}) {
  const names = manifest ? ["r"] : only ? only.split(",") : Object.keys(BUILDS).filter((b) => b !== "r");
  for (const name of names) if (!BUILDS[name]) throw new Error(`no build "${name}"; there are ${Object.keys(BUILDS).join(", ")}`);
  if (!manifest && names.includes("r")) throw new Error("the R package needs --manifest");
  const own = crates(names.map((n) => BUILDS[n]), manifest);
  const std = toolchain();
  const { text, report, texts } = render([...own, ...std.list], std.account, denyAllowed());
  const say = (title, lines) => lines.length && log(`${title} (${lines.length}):\n${lines.map((l) => `  ${l}`).join("\n")}`);
  say("No licence file for this licence in the crate, so its standard text with the authors is given", report.withoutFile);
  say("For a person to look at", report.lookAt);
  if (report.problems.length) throw new Error(`nothing written:\n  ${report.problems.join("\n  ")}`);
  mkdirSync(path.dirname(path.resolve(out)), { recursive: true });
  writeFileSync(out, text);
  log(`${out}: ${own.length} crates (${names.join(", ")}) and the Rust standard library, ${texts} texts, ${(Buffer.byteLength(text) / 1024).toFixed(0)} KB`);
  return report;
}

function main(args) {
  const option = (name) => (args.includes(name) ? args[args.indexOf(name) + 1] : undefined);
  const manifest = option("--manifest");
  write(option("--out") ?? path.join(root, "target", LICENCES), {
    only: option("--only"),
    manifest: manifest && path.resolve(manifest),
  });
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    console.error(`dependency-licences: ${error.message}`);
    process.exit(1);
  }
}
