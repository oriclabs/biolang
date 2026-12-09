#!/usr/bin/env node
/**
 * Generate the verified-equivalents page.
 *
 * The page shows the same computation in BioLang, JavaScript, Python and R.
 * The JavaScript pane is not written by hand: it is produced by the shipped
 * transpiler from the BioLang column, and is emitted only when running it
 * through the SDK returns the same decoded value that BioLang returns. A case
 * whose JavaScript needs structural builders, or whose result does not match,
 * simply gets no JavaScript tab rather than an unverified one.
 * Every trio on it comes from benchmarks/correctness/oneliners/cases.tsv, which
 * the correctness suite runs in all three languages and compares — so a tabbed
 * block here is one that CI has shown produces identical values, not a
 * translation somebody wrote out and hoped about.
 *
 * That constraint is the point. Writing Python and R equivalents for the ~1300
 * code blocks on the site by hand would mean 2600 unverified snippets sitting
 * beside BioLang examples that are checked on every commit. Generating from the
 * verified set instead means coverage grows with the correctness suite, one
 * line of cases.tsv at a time.
 *
 *   node scripts/generate-equivalents.mjs
 */
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { isDeepStrictEqual } from "node:util";
import { BioLang } from "../npm/index.js";
import { requireSiteRoot } from "./lib/site-root.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const CASES = path.join(ROOT, "benchmarks", "correctness", "oneliners", "cases.tsv");
const RESULTS = path.join(ROOT, "benchmarks", "correctness", "results", "oneliners.json");
const SITE = requireSiteRoot(ROOT);
const OUT = path.join(SITE, "docs", "examples", "equivalents.html");
const EVIDENCE_URL =
  "https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/oneliners.md";

const NL = "\n";

const escape = (s) =>
  String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");

function loadCases() {
  const lines = fs.readFileSync(CASES, "utf8").split(/\r?\n/);
  let header = null;
  const rows = [];
  for (const line of lines) {
    if (!line.trim() || line.trimStart().startsWith("#")) continue;
    const parts = line.split("\t");
    if (!header) { header = parts; continue; }
    const row = {};
    header.forEach((h, i) => { row[h] = parts[i] ?? ""; });
    if (row.name && row.biolang) rows.push(row);
  }
  return rows;
}

function loadResults() {
  if (!fs.existsSync(RESULTS)) return null;
  try {
    const parsed = JSON.parse(fs.readFileSync(RESULTS, "utf8"));
    const byName = new Map();
    for (const r of parsed.results ?? []) byName.set(r.name, r);
    return byName;
  } catch {
    return null;
  }
}


// A bare expression shows what to call but does not print anything, so the Run
// button would appear to do nothing, and a copied Python snippet without its
// import will not run at all. Wrap each expression in the language's print and
// prepend only the imports that expression actually needs, so every pane is
// something you can paste and run where it belongs.
function pythonSetup(expr) {
  const lines = [];
  if (/\bio\./.test(expr)) lines.push("import io");
  if (/statistics\./.test(expr)) lines.push("import statistics");
  if (/math\./.test(expr)) lines.push("import math");
  if (/SeqIO\./.test(expr)) lines.push("from Bio import SeqIO");
  if (/Seq\(/.test(expr)) lines.push("from Bio.Seq import Seq");
  const seqUtils = ["GC_skew", "gc_fraction", "nt_search"].filter((name) => expr.includes(`${name}(`));
  if (seqUtils.length) lines.push(`from Bio.SeqUtils import ${seqUtils.join(", ")}`);
  if (/\bmt\./.test(expr)) lines.push("from Bio.SeqUtils import MeltingTemp as mt");
  if (/\bmotifs\./.test(expr)) lines.push("from Bio import motifs");
  if (/PairwiseAligner\(/.test(expr)) lines.push("from Bio.Align import PairwiseAligner");
  if (/\bstats\./.test(expr)) lines.push("from scipy import stats");
  // Python has no Levenshtein in the standard library. The reference is a plain
  // DP table, and the pane has to carry it or the snippet is uncopyable — these
  // three cases previously used the expected number as the "reference", which
  // rendered as print(0) and compared BioLang against a typed-in constant
  // rather than against another implementation.
  if (/levenshtein\(/.test(expr)) {
    lines.push(
      "def levenshtein(a, b):",
      "    prev = list(range(len(b) + 1))",
      "    for i, ca in enumerate(a, 1):",
      "        cur = [i]",
      "        for j, cb in enumerate(b, 1):",
      "            cur.append(min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (ca != cb)))",
      "        prev = cur",
      "    return prev[-1]",
      "");
  }
  return lines;
}

// The JavaScript pane is generated, then proved. `transpileJavaScript` gives the
// readable direct-API form; anything that still needs structural builders is not
// something to put beside a two-line Python snippet, so those cases get no tab.
// The generated code is then executed through the SDK and its decoded result
// compared with BioLang's, which is the same check `check-js-equivalence.mjs`
// runs in CI. A pane only reaches the page if that comparison passes.
const JS_PREAMBLE = ['import { BioLang } from "biolang";', "const bl = await BioLang.create();", ""];

function readableJavaScript(source) {
  const generated = bl.transpileJavaScript(source);
  if (generated.includes("bio.program(")) return null;
  return generated
    .split(NL)
    .filter((line) => !line.startsWith("// Direct JavaScript API;"))
    .join(NL)
    .trim();
}

async function javascriptPane(expr) {
  let expected;
  try {
    expected = bl.evalValue(expr);
  } catch {
    return null;           // needs I/O or runtime state we cannot reproduce here
  }
  const checkable = readableJavaScript(expr);
  const display = readableJavaScript(`println(${expr})`);
  if (!checkable || !display) return null;
  let actual;
  try {
    const body = checkable.replace(/\n([A-Za-z_$][\w$]*);\s*$/, "\nreturn $1;");
    actual = await new Function("bl", `return (async () => {\n${body}\n})();`)(bl);
  } catch {
    return null;
  }
  if (!isDeepStrictEqual(actual, expected)) return null;
  // The transpiler ends a program by binding the final value and echoing the
  // binding, which is how a REPL reports a result. A documentation pane wants
  // the call itself, so drop the echo and the binding it exists to name.
  const lines = display.split(NL);
  const echoed = lines.at(-1).trim().replace(/;$/, "");
  const statements = /^[A-Za-z_$][\w$]*$/.test(echoed)
    ? lines.slice(0, -1).map((line) =>
        line.startsWith(`let ${echoed} = `) ? line.slice(`let ${echoed} = `.length) : line)
    : lines;
  return JS_PREAMBLE.concat(statements).join(NL);
}

// Biostrings' functions, as the R panes use them. pwalign:: calls name their
// package, so they need no library() line, but they are Bioconductor too.
const BIOSTRINGS = /DNAString|RNAString|reverseComplement|translate\(|complement\(|letterFrequency|matchPattern|countPattern|consensusString|oligonucleotideFrequency|PhredQuality|trinucleotideFrequency|subseq\(/;

function rSetup(expr) {
  const lines = [];
  if (BIOSTRINGS.test(expr)) lines.push("library(Biostrings)");
  if (/subsetByOverlaps|GRanges/.test(expr)) lines.push("library(GenomicRanges)");
  return lines;
}

// A tab says which library it uses. "BioPython" and "Bioconductor" only where
// the pane calls them; a pane in plain Python or R is labelled as such, so the
// page never claims a library comparison it does not make.
function paneLabel(lang, expr) {
  if (lang === "python") {
    if (/Seq\(|SeqIO\.|gc_fraction\(|GC_skew\(|nt_search\(|\bmt\.|\bmotifs\.|PairwiseAligner\(|^from Bio\b/m.test(expr)) return "BioPython";
    return /\bstats\./.test(expr) ? "SciPy" : "Python";
  }
  if (lang === "r") return BIOSTRINGS.test(expr) || /pwalign::|rtracklayer::|VariantAnnotation::|subsetByOverlaps|library\((Biostrings|GenomicRanges|rtracklayer|VariantAnnotation)\)/.test(expr) ? "Bioconductor" : "R";
  return lang === "biolang" ? "BioLang" : "JavaScript";
}

// A pane is shown only if the correctness suite ran exactly this code and the
// values matched. The suite's results record the code each verdict is for, so a
// row edited since the last run shows no Python or R until the suite is rerun.
function verified(row, verdict, lang) {
  if (!verdict || !verdict.code) return false;
  const code = verdict.code;
  if (code.biolang !== row.biolang) return false;
  if (lang === "python") {
    return code.python === row.python && ["PASS", "DIFFER"].includes(verdict.vs_python);
  }
  return code.r === (row.r || "").trim() && ["PASS", "DIFFER"].includes(verdict.vs_r);
}


function paneCode(lang, expr, fetch = "") {
  const body = expr.trim();
  // A pane that reads data/ files starts with the lines that download them,
  // recorded by the suite, which ran them before its own scripts.
  if (fetch && (lang === "python" || lang === "r")) return `${fetch}\n\n${paneCode(lang, expr)}`;
  if (lang === "biolang") return `println(${body})`;
  // The JavaScript pane arrives ready to render: it was generated and executed
  // before it got here, so there is nothing left to wrap.
  if (lang === "javascript") return body;
  if (lang === "python") return pythonSetup(body).concat([`print(${body})`]).join(NL);
  return rSetup(body).concat([`print(${body})`]).join(NL);
}

const CATEGORY_TITLES = {
  bio: "Sequences",
  stats: "Statistics",
  math: "Maths",
  string: "Strings",
  list: "Lists",
  kmer: "K-mers",
  files: "Files and intervals",
};

// Python and R panes a row has code for but cannot show, as "name: python".
const unverified = [];

function tabs(row, verdict, indent = "      ") {
  const shown = { python: false, r: false };
  const panes = [
    ["biolang", row.biolang],
    ["javascript", row.javascript],
    ["python", row.python],
    ["r", row.r],
  ].filter(([lang, code]) => {
    if (!code || !code.trim()) return false;
    if (lang !== "python" && lang !== "r") return true;
    shown[lang] = verified(row, verdict, lang);
    if (!shown[lang]) unverified.push(`${row.name}: ${lang}`);
    return shown[lang];
  });

  const differ = (row.expect || "").trim() === "differ";
  const checked = shown.python || shown.r;
  const note = !checked ? "" : differ ? "conventions differ - see note" : "verified identical";
  // The evidence file lives in this repository and the page lives in another,
  // so the link has to leave the site rather than climb out of it.
  const href = differ ? "#conventions" : EVIDENCE_URL;

  const body = panes.map(([lang, code]) =>
    `${indent}  <div class="code-tab-pane" data-lang="${escape(paneLabel(lang, code))}">
${indent}    <pre><code class="language-${lang}">${escape(paneCode(lang, code, verdict?.fetch?.[lang]))}</code></pre>
${indent}  </div>`).join("\n");

  const parts = [];
  if (checked) parts.push(`<code>${escape(JSON.stringify(verdict.biolang))}</code> in BioLang`);
  if (shown.python) {
    parts.push(`<code>${escape(JSON.stringify(verdict.python))}</code> in ${paneLabel("python", row.python)}`);
  }
  if (shown.r) parts.push(`<code>${escape(JSON.stringify(verdict.r))}</code> in ${paneLabel("r", row.r)}`);
  const values = parts.length
    ? `${indent}<p class="text-xs text-slate-500 mt-2">Returns ${parts.join(", ")}.</p>`
    : "";

  const attributes = note
    ? ` data-verified-note="${escape(note)}" data-verified-href="${escape(href)}"`
    : "";
  return `${indent}<div class="code-tabs"${attributes}>
${body}
${indent}</div>
${values}`;
}

// The builtin a case is about, for a heading: the first call that is not a
// wrapper such as str() or round().
function builtinOf(expr) {
  const names = [...expr.matchAll(/([a-z_][a-z0-9_]*)\(/g)].map((m) => m[1]);
  return names.find((name) => !["str", "round", "len"].includes(name)) ?? names[0] ?? expr;
}

// Any page on the site can show verified cases: it marks the place with
//   <!-- verified-equivalents: case_a case_b -->
//   <!-- /verified-equivalents -->
// and this fills the space between with the cases' tabs. A page asks for these
// by name, so a listed case that is missing, or whose Python or R did not
// match on the last run, stops the generator rather than quietly showing less.
const MARKED = /(<!-- verified-equivalents:([^>]*?)-->)[\s\S]*?(<!-- \/verified-equivalents -->)/g;

function htmlFiles(dir) {
  const out = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.name.startsWith(".") || ["node_modules", "dist", "books"].includes(entry.name)) continue;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...htmlFiles(full));
    else if (entry.name.endsWith(".html")) out.push(full);
  }
  return out;
}

// The language book asks for cases the same way, but mdBook also makes a PDF,
// so there a case is a labelled code block per language rather than tabs.
// Python and R appear only where the last run matched, as on the site.
function markdownBlock(row, verdict) {
  const shown = {
    python: Boolean(row.python?.trim()) && verified(row, verdict, "python"),
    r: Boolean(row.r?.trim()) && verified(row, verdict, "r"),
  };
  for (const lang of ["python", "r"]) {
    if ((row[lang] || "").trim() && !shown[lang]) unverified.push(`${row.name}: ${lang}`);
  }
  const fence = { biolang: "biolang", javascript: "javascript", python: "python", r: "r" };
  const panes = [["biolang", row.biolang], ["javascript", row.javascript], ["python", row.python], ["r", row.r]]
    .filter(([lang, code]) => code && code.trim() && (lang === "biolang" || lang === "javascript" || shown[lang]));
  const out = panes.map(([lang, code]) =>
    `*${paneLabel(lang, code)}*\n\n\`\`\`${fence[lang]}\n${paneCode(lang, code, verdict?.fetch?.[lang])}\n\`\`\``);
  const parts = [`\`${JSON.stringify(verdict.biolang)}\` in BioLang`];
  if (shown.python) parts.push(`\`${JSON.stringify(verdict.python)}\` in ${paneLabel("python", row.python)}`);
  if (shown.r) parts.push(`\`${JSON.stringify(verdict.r)}\` in ${paneLabel("r", row.r)}`);
  if (shown.python || shown.r) out.push(`Returns ${parts.join(", ")}.`);
  return out.join("\n\n");
}

function fillMarkedChapters(rows, results) {
  const byName = new Map(rows.map((row) => [row.name, row]));
  const problems = [];
  let pages = 0;
  const dir = path.join(ROOT, "books", "language", "src");
  for (const name of fs.readdirSync(dir).filter((file) => file.endsWith(".md"))) {
    const file = path.join(dir, name);
    const source = fs.readFileSync(file, "utf8");
    if (!source.includes("<!-- verified-equivalents:")) continue;
    const relative = `books/language/src/${name}`;
    const filled = source.replace(MARKED, (whole, open, list, close) => {
      let previous = null;
      const blocks = list.trim().split(/\s+/).map((caseName) => {
        const row = byName.get(caseName);
        if (!row) {
          problems.push(`${relative}: no case named ${caseName}`);
          return "";
        }
        const before = unverified.length;
        const block = markdownBlock(row, results?.get(caseName) ?? {});
        if (unverified.length > before) {
          problems.push(`${relative}: ${unverified.slice(before).join(", ")} did not match on the last run`);
        }
        const builtin = builtinOf(row.biolang);
        const heading = builtin === previous ? "" : `#### \`${builtin}\`\n\n`;
        previous = builtin;
        return heading + block;
      });
      return `${open}\n\n${blocks.join("\n\n")}\n\n${close}`;
    });
    const ending = source.includes("\r\n") ? "\r\n" : "\n";
    const normalised = filled.replace(/\r?\n/g, ending);
    if (normalised !== source) fs.writeFileSync(file, normalised, "utf8");
    pages += 1;
  }
  return { pages, problems };
}

function fillMarkedPages(rows, results) {
  const byName = new Map(rows.map((row) => [row.name, row]));
  const problems = [];
  let pages = 0;
  for (const file of htmlFiles(SITE)) {
    if (path.resolve(file) === path.resolve(OUT)) continue;
    const source = fs.readFileSync(file, "utf8");
    if (!source.includes("<!-- verified-equivalents:")) continue;
    const relative = path.relative(SITE, file).replace(/\\/g, "/");
    const filled = source.replace(MARKED, (whole, open, list, close) => {
      const indent = (source.slice(0, source.indexOf(whole)).match(/([ \t]*)$/) || ["", ""])[1];
      // Cases of one builtin in a row share its heading.
      let previous = null;
      const blocks = list.trim().split(/\s+/).map((name) => {
        const row = byName.get(name);
        if (!row) {
          problems.push(`${relative}: no case named ${name}`);
          return "";
        }
        const before = unverified.length;
        const block = tabs(row, results?.get(name) ?? null, indent);
        if (unverified.length > before) {
          problems.push(`${relative}: ${unverified.slice(before).join(", ")} did not match on the last run`);
        }
        const builtin = builtinOf(row.biolang);
        const heading = builtin === previous ? ""
          : `${indent}<h3 class="text-base font-semibold text-white mt-6 mb-2"><code>${escape(builtin)}</code></h3>\n`;
        previous = builtin;
        return heading + block;
      });
      return `${open}\n${blocks.join("\n")}\n${indent}${close}`;
    });
    // Keep the page's own line endings.
    const ending = source.includes("\r\n") ? "\r\n" : "\n";
    const normalised = filled.replace(/\r?\n/g, ending);
    if (normalised !== source) fs.writeFileSync(file, normalised, "utf8");
    pages += 1;
  }
  return { pages, problems };
}

// ── Tabs on the guides' own blocks ──────────────────────────────────────────
// benchmarks/correctness/blocks/*.txt pair a guide's BioLang block, copied
// exactly from the page, with Python and R; run_blocks.py runs all three and
// records the result. A block whose Python or R passed gets tabs in place, in
// markers so the next run can take them out again:
//   <!-- block-equivalents: id --> <div class="code-tabs">...</div> <!-- /block-equivalents -->
// The panes show the code as it ran, download lines and filled-in notes
// included. A block that cannot be found on its page, did not pass, or was
// edited since the last run stops the generator.
const BLOCKS_DIR = path.join(ROOT, "benchmarks", "correctness", "blocks");
const BLOCK_RESULTS = path.join(ROOT, "benchmarks", "correctness", "results", "blocks.json");
const BLOCK_EVIDENCE_URL =
  "https://github.com/oriclabs/biolang/blob/main/benchmarks/correctness/results/blocks.md";
const WRAPPED = /<!-- block-equivalents: ([^ ]+) -->[\s\S]*?(<pre><code class="language-biolang">[\s\S]*?<\/code><\/pre>)[\s\S]*?<!-- \/block-equivalents -->/g;
const PLAIN_BLOCK = /([ \t]*)<pre><code class="language-biolang">([\s\S]*?)<\/code><\/pre>/g;

// The same parse as run_blocks.py's load_entries.
function loadBlockEntries() {
  if (!fs.existsSync(BLOCKS_DIR)) return [];
  const entries = [];
  for (const name of fs.readdirSync(BLOCKS_DIR).filter((f) => f.endsWith(".txt")).sort()) {
    let page = null;
    let entry = null;
    let section = null;
    for (const raw of fs.readFileSync(path.join(BLOCKS_DIR, name), "utf8").split(/\r?\n/)) {
      if (raw.startsWith("@page ") && section === null) { page = raw.slice(6).trim(); continue; }
      if (raw.startsWith("=== ")) {
        entry = { id: raw.slice(4).trim(), page, biolang: [], python: [], r: [] };
        entries.push(entry);
        section = null;
        continue;
      }
      if (raw.startsWith("--- ") && entry) { section = raw.slice(4).trim(); continue; }
      if (raw.startsWith("@page ") && entry) { page = raw.slice(6).trim(); section = null; continue; }
      if (entry && section) entry[section].push(raw);
    }
  }
  const trim = (lines) => lines.join("\n").replace(/^\n+|\n+$/g, "");
  return entries.map((e) => ({ ...e, biolang: trim(e.biolang), python: trim(e.python), r: trim(e.r) }));
}

// The language book's chapters are Markdown, and mdBook also makes a PDF, so
// there the Python and R go in a closed <details> after the block rather
// than in tabs: one line in the chapter until a reader opens it.
// Exactly what the insertion below adds after a block, so taking it out gives
// the chapter back unchanged.
const MD_WRAPPED = /\n\n<!-- block-equivalents: [^ ]+ -->\n[\s\S]*?<!-- \/block-equivalents -->/g;
const MD_BLOCK = /^```biolang\n([\s\S]*?)\n```$/gm;

function markdownEquivalents(entry, result, shown) {
  const panes = shown.map((lang) => {
    const code = result.display[lang];
    return `*${paneLabel(lang, code)}*\n\n\`\`\`${lang}\n${code}\n\`\`\``;
  });
  const names = shown.map((lang) => paneLabel(lang, result.display[lang])).join(" and ");
  return `<!-- block-equivalents: ${entry.id} -->\n`
    + `<details>\n<summary>The same in ${names}, verified to print the same `
    + `(<a href="${BLOCK_EVIDENCE_URL}">results</a>)</summary>\n\n`
    + `${panes.join("\n\n")}\n\n</details>\n`
    + `<!-- /block-equivalents -->`;
}

const unescapeHtml = (s) => s
  .replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, "\"")
  .replace(/&#39;/g, "'").replace(/&#x27;/g, "'").replace(/&amp;/g, "&");

function fillBlockTabs() {
  const entries = loadBlockEntries();
  const problems = [];
  if (!entries.length) return { pages: 0, blocks: 0, problems };
  const recorded = fs.existsSync(BLOCK_RESULTS)
    ? new Map(JSON.parse(fs.readFileSync(BLOCK_RESULTS, "utf8")).blocks.map((b) => [b.id, b]))
    : new Map();
  const byPage = new Map();
  for (const entry of entries) {
    if (!byPage.has(entry.page)) byPage.set(entry.page, []);
    byPage.get(entry.page).push(entry);
  }
  let pages = 0;
  let blocks = 0;
  for (const [page, pageEntries] of byPage) {
    const book = page.endsWith(".md");
    const file = path.join(book ? ROOT : SITE, page);
    if (!fs.existsSync(file)) {
      problems.push(`${page}: no such page (asked for by ${pageEntries.map((e) => e.id).join(", ")})`);
      continue;
    }
    const source = fs.readFileSync(file, "utf8");
    const ending = source.includes("\r\n") ? "\r\n" : "\n";
    // Take out the tabs of the last run, leaving each block as the page wrote it.
    let text = book
      ? source.replace(/\r\n/g, "\n").replace(MD_WRAPPED, "")
      : source.replace(/\r\n/g, "\n").replace(WRAPPED, (whole, _id, pre) => pre);
    let onPage = 0;
    for (const entry of pageEntries) {
      const result = recorded.get(entry.id);
      const shown = ["python", "r"].filter((lang) => entry[lang] && result
        && result.code?.biolang === entry.biolang && result.code?.[lang] === entry[lang]
        && result[`vs_${lang}`] === "PASS");
      if (!result || result.code?.biolang !== entry.biolang
        || ["python", "r"].some((lang) => entry[lang] !== (result.code?.[lang] ?? ""))) {
        problems.push(`${page}: ${entry.id} was edited since the last run of run_blocks.py`);
        continue;
      }
      const failed = ["python", "r"].filter((lang) => entry[lang] && !shown.includes(lang));
      if (failed.length) {
        problems.push(`${page}: ${entry.id} did not match in ${failed.join(" and ")} on the last run`);
        continue;
      }
      let found = false;
      if (book) {
        text = text.replace(MD_BLOCK, (whole, body) => {
          if (found || body.trim() !== entry.biolang) return whole;
          found = true;
          return `${whole}\n\n${markdownEquivalents(entry, result, shown)}`;
        });
        if (!found) problems.push(`${page}: ${entry.id} is not on the page (was the block changed?)`);
        else onPage += 1;
        continue;
      }
      text = text.replace(PLAIN_BLOCK, (whole, indent, body) => {
        if (found || unescapeHtml(body).trim() !== entry.biolang) return whole;
        found = true;
        const panes = shown.map((lang) => {
          const code = result.display[lang];
          return `${indent}  <div class="code-tab-pane" data-lang="${escape(paneLabel(lang, code))}">\n`
            + `${indent}    <pre><code class="language-${lang}">${escape(code)}</code></pre>\n`
            + `${indent}  </div>`;
        });
        return `${indent}<!-- block-equivalents: ${entry.id} -->\n`
          + `${indent}<div class="code-tabs" data-verified-note="verified identical" `
          + `data-verified-href="${escape(BLOCK_EVIDENCE_URL)}">\n`
          + `${indent}  <div class="code-tab-pane" data-lang="BioLang">\n`
          + `${indent}    <pre><code class="language-biolang">${body}</code></pre>\n`
          + `${indent}  </div>\n`
          + `${panes.join("\n")}\n`
          + `${indent}</div>\n`
          + `${indent}<!-- /block-equivalents -->`;
      });
      if (!found) problems.push(`${page}: ${entry.id} is not on the page (was the block changed?)`);
      else onPage += 1;
    }
    blocks += onPage;
    if (onPage && !book && !text.includes("js/code-tabs.js")) {
      // Load the tab script beside copy-code.js, which every docs page has,
      // with the same relative path.
      const copyCode = /^([ \t]*)<script src="([^"]*)js\/copy-code\.js"><\/script>$/m;
      if (copyCode.test(text)) {
        text = text.replace(copyCode, (line, indent, base) =>
          `${line}\n${indent}<script src="${base}js/code-tabs.js"></script>`);
      } else {
        problems.push(`${page}: has tabbed blocks but does not load js/code-tabs.js`);
      }
    }
    const normalised = text.replace(/\n/g, ending);
    if (normalised !== source) fs.writeFileSync(file, normalised, "utf8");
    pages += 1;
  }
  return { pages, blocks, problems };
}

async function main() {
  const rows = loadCases();
  const results = loadResults();
  // File cases read data/<file> relative to SCRATCH, the instance's cwd (see
  // below), which holds a copy of the files the site serves.
  for (const row of rows) row.javascript = await javascriptPane(row.biolang);
  const withJavaScript = rows.filter((row) => row.javascript).length;
  const byCategory = new Map();
  for (const row of rows) {
    const key = row.category || "other";
    if (!byCategory.has(key)) byCategory.set(key, []);
    byCategory.get(key).push(row);
  }

  const sections = [];
  for (const [cat, items] of byCategory) {
    const title = CATEGORY_TITLES[cat] || cat;
    const blocks = items.map((row) => {
      const verdict = results?.get(row.name) ?? null;
      return `      <h3 class="text-base font-semibold text-white mt-8 mb-2">${escape(row.name)}</h3>\n`
        + tabs(row, verdict);
    }).join("\n");
    sections.push(`    <section class="mb-10">
      <h2 class="text-2xl font-bold text-white mb-2">${escape(title)}</h2>
${blocks}
    </section>`);
  }

  const differing = rows.filter((r) => (r.expect || "").trim() === "differ");
  const conventions = differing.length === 0 ? "" : `
    <section id="conventions" class="mb-10">
      <h2 class="text-2xl font-bold text-white mb-2">Where the conventions differ</h2>
      <p class="text-slate-400 mb-4">
        These are recorded rather than hidden. Neither answer is wrong; the
        languages round ties in different directions. The correctness suite
        fails if one of these ever starts agreeing, so the note cannot go stale.
      </p>
      <ul class="list-disc pl-6 text-slate-400 space-y-1">
${differing.map((r) => {
    const v = results?.get(r.name);
    const shown = v
      ? `BioLang <code>${escape(JSON.stringify(v.biolang))}</code>, `
        + `Python <code>${escape(JSON.stringify(v.python))}</code>`
        + (v.r != null ? `, R <code>${escape(JSON.stringify(v.r))}</code>` : "")
      : "";
    return `        <li><code>${escape(r.biolang)}</code> &mdash; ${shown}</li>`;
  }).join("\n")}
      </ul>
      <p class="text-slate-400 mt-4">
        BioLang rounds half away from zero. Python and R round half to even.
      </p>
    </section>`;

  const counted = rows.length;
  const html = `<!DOCTYPE html>
<html lang="en" class="dark">
<head>
  <meta charset="utf-8">
  <script>if(localStorage.getItem("theme")==="light")document.documentElement.classList.remove("dark")</script>
  <meta name="viewport" content="width=device-width, initial-scale=1.0">
  <title>Verified Equivalents &mdash; BioLang</title>
  <meta name="description" content="The same computation in BioLang, JavaScript, Python and R, with every case checked rather than asserted.">
  <link rel="icon" href="../../assets/favicon.svg">
  <link rel="stylesheet" href="../../assets/styles.css">
  <link id="hljs-theme" rel="stylesheet" href="../../assets/vendor/highlight/github-dark.min.css">
  <script src="../../assets/vendor/highlight/highlight.min.js"></script>
  <script src="../../js/biolang-highlight.js"></script>
</head>
<body class="bg-slate-950 text-slate-300">
  <!-- Generated by scripts/generate-equivalents.mjs from
       benchmarks/correctness/oneliners/cases.tsv. Do not edit by hand. -->
  <div data-component="header" data-base-path="../.."></div>
  <div class="flex max-w-[90rem] mx-auto">
    <div data-component="nav" data-base-path="../.." data-active="examples/equivalents"></div>
    <main class="flex-1 min-w-0 px-6 py-10 max-w-4xl">
      <h1 class="text-4xl font-bold text-white mb-3">Verified equivalents</h1>
      <p class="text-lg text-slate-400 mb-4">
        The same computation in BioLang, JavaScript, Python and R. Every case on
        this page is run and compared rather than eyeballed &mdash; floats to
        1e-9, integers and strings exactly &mdash; so these are checked
        translations rather than plausible ones.
      </p>
      <p class="text-slate-400 mb-8">
        ${counted} cases. The Python and R panes are written by hand, and a pane
        appears only if the correctness suite last ran exactly that code and got
        the same value BioLang did. A tab says <em>BioPython</em> or
        <em>Bioconductor</em> when it uses them, and plain <em>Python</em> or
        <em>R</em> when those libraries have no such function. The JavaScript
        panes are not written at all:
        the shipped transpiler generates each one from the BioLang beside it, and
        a pane only appears if running it through the
        <a href="../tools/javascript.html" class="text-violet-400 hover:text-violet-300">JavaScript SDK</a>
        returns the same decoded value BioLang returns &mdash; ${withJavaScript}
        of ${counted} do.
        Only the BioLang tab has a Run button, because only BioLang runs in this
        page; every tab can be copied. Add a case by adding one row to
        <code>benchmarks/correctness/oneliners/cases.tsv</code>, and it appears
        here once it passes.
      </p>
${sections.join("\n")}
${conventions}
    </main>
  </div>
  <div data-component="footer" data-base-path="../.."></div>
  <script src="../../js/main.js"></script>
  <script src="../../js/copy-code.js"></script>
  <script src="../../js/code-tabs.js"></script>
  <script src="../../js/playground.js"></script>
</body>
</html>
`;

  fs.mkdirSync(path.dirname(OUT), { recursive: true });
  fs.writeFileSync(OUT, html, "utf8");
  const marked = fillMarkedPages(rows, results);
  const chapters = fillMarkedChapters(rows, results);
  const tabbed = fillBlockTabs();
  marked.problems.push(...chapters.problems, ...tabbed.problems);
  if (unverified.length) {
    console.log(`equivalents: no Python or R pane for ${new Set(unverified).size} `
      + `(not run, or no match on the last run): ${[...new Set(unverified)].join("; ")}`);
  }
  if (marked.problems.length) {
    console.error("Pages ask for cases that cannot be shown:");
    for (const problem of marked.problems) console.error(`  ${problem}`);
    console.error("Run benchmarks/correctness/oneliners/run_oneliners.py with --json, or fix the case.");
    process.exitCode = 1;
  }
  console.log(`equivalents: filled ${marked.pages} other page(s) and ${chapters.pages} book chapter(s) `
    + "that ask for cases");
  console.log(`equivalents: ${tabbed.blocks} guide block(s) on ${tabbed.pages} page(s) given Python and R tabs`);
  const differCount = differing.length;
  console.log(`equivalents: ${counted} cases across ${byCategory.size} categories `
    + `(${differCount} recorded as convention differences, `
    + `${withJavaScript} with a verified JavaScript pane) -> `
    + `${path.relative(ROOT, OUT).replace(/\\/g, "/")}`);
}

// Cases that read files name them as data/<file>, the files the site serves
// from books/data. BioLang and the JavaScript panes both read them from a
// folder holding a copy, so neither reads whatever else is lying about. The
// instance resolves relative paths against the cwd it was created with, not
// the process's current folder, so the folder is given here.
const SCRATCH = fs.mkdtempSync(path.join(os.tmpdir(), "bl-equivalents-"));
fs.cpSync(path.join(SITE, "books", "data"), path.join(SCRATCH, "data"), { recursive: true });
const bl = await BioLang.create({ network: false, cwd: SCRATCH });
try {
  await main();
} finally {
  bl.dispose();
  fs.rmSync(SCRATCH, { recursive: true, force: true });
}
