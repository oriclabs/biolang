#!/usr/bin/env node
/**
 * Keep the BioLang Agent Skill (skills/biolang/) honest.
 *
 * An assistant copies what the skill shows, so a snippet that no longer runs,
 * or an output comment that no longer matches, teaches it the wrong thing with
 * full confidence. This runs every BioLang block in SKILL.md and reference/*.md
 * with `bl` and compares what it prints with what the text says it prints.
 *
 * The conventions, which the skill's own files follow:
 *
 *   ```biolang          runs with `bl run`, from a scratch folder that holds a
 *                       copy of examples/sample-data at the same relative path.
 *                       It must exit 0.
 *   ```text             directly after a biolang block: its whole stdout,
 *                       compared exactly (trailing spaces ignored).
 *   `code  # text`      otherwise, a trailing comment (two spaces, #, space) on
 *                       a line that prints gives that line's output; in order,
 *                       they must be the block's stdout, one comment per line.
 *                       A block that prints with neither fails: its output
 *                       would be unchecked.
 *   fn test_...         a block that defines tests must also pass `bl test`.
 *   # fragment          a biolang block whose first line starts with this is
 *                       not run; `bl check` must find no error in it other than
 *                       names it leaves undefined.
 *
 * It also checks what an Agent Skills host needs: SKILL.md starts with YAML
 * frontmatter whose `name` matches the folder and whose `description` is at
 * most 1024 characters, and every relative link between the files resolves.
 *
 * Usage: node scripts/check-skill.mjs [--verbose]
 * The CLI is target/debug/bl, or BIOLANG_CLI.
 */

import { execFile } from "node:child_process";
import { cp, mkdtemp, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { existsSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const execFileAsync = promisify(execFile);
const repositoryRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const skillRoot = path.join(repositoryRoot, "skills", "biolang");
const cli = process.env.BIOLANG_CLI
  ?? path.join(repositoryRoot, "target", "debug", process.platform === "win32" ? "bl.exe" : "bl");
const verbose = process.argv.includes("--verbose");

const problems = [];
const problem = (where, message) => problems.push(`${where}: ${message}`);

// ---------------------------------------------------------------- the files

async function markdownFiles(directory) {
  const found = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    const absolute = path.join(directory, entry.name);
    if (entry.isDirectory()) found.push(...(await markdownFiles(absolute)));
    else if (entry.name.endsWith(".md")) found.push(absolute);
  }
  return found.sort();
}

const files = await markdownFiles(skillRoot);
const relativeName = (absolute) => path.relative(repositoryRoot, absolute).replaceAll("\\", "/");

// ------------------------------------------------------------- frontmatter

{
  const skillFile = path.join(skillRoot, "SKILL.md");
  const text = existsSync(skillFile) ? await readFile(skillFile, "utf8") : "";
  const match = text.match(/^---\r?\n([\s\S]*?)\r?\n---\r?\n/);
  if (!match) {
    problem("skills/biolang/SKILL.md", "does not start with --- YAML frontmatter ---");
  } else {
    // The frontmatter is plain `key: value` lines; a value may be quoted.
    const fields = {};
    for (const line of match[1].split(/\r?\n/)) {
      if (!line.trim() || line.trimStart().startsWith("#")) continue;
      const field = line.match(/^([a-z][a-z0-9_-]*):\s*(.*)$/);
      if (!field) {
        problem("SKILL.md frontmatter", `not a "key: value" line: ${line}`);
        continue;
      }
      let value = field[2].trim();
      if (/^".*"$/.test(value)) value = JSON.parse(value);
      else if (/^'.*'$/.test(value)) value = value.slice(1, -1).replaceAll("''", "'");
      else if (/: |\s#/.test(value)) problem("SKILL.md frontmatter", `${field[1]} needs quotes: it holds ": " or " #"`);
      fields[field[1]] = value;
    }
    const folder = path.basename(skillRoot);
    if (fields.name !== folder) problem("SKILL.md frontmatter", `name "${fields.name}" is not the folder name "${folder}"`);
    if (!/^[a-z0-9]+(-[a-z0-9]+)*$/.test(fields.name ?? "")) problem("SKILL.md frontmatter", "name must be lower case words joined by hyphens");
    if (!fields.description) problem("SKILL.md frontmatter", "no description");
    else if (fields.description.length > 1024) problem("SKILL.md frontmatter", `description is ${fields.description.length} characters; the limit is 1024`);
    const lines = text.split(/\r?\n/).length;
    if (lines > 500) problem("skills/biolang/SKILL.md", `${lines} lines; keep it under 500 and move detail to reference/`);
  }
}

// ------------------------------------------------------------------- links

/** The anchors GitHub gives a file's headings. */
async function anchors(file) {
  const text = (await readFile(file, "utf8")).replace(/```[\s\S]*?```/g, "");
  const seen = new Map();
  const found = new Set();
  for (const heading of text.matchAll(/^#{1,6}\s+(.+?)\s*$/gm)) {
    const slug = heading[1].toLowerCase().replace(/[^\p{L}\p{N} _-]/gu, "").replaceAll(" ", "-");
    const count = seen.get(slug) ?? 0;
    seen.set(slug, count + 1);
    found.add(count === 0 ? slug : `${slug}-${count}`);
  }
  return found;
}

for (const file of files) {
  const text = await readFile(file, "utf8");
  const outsideCode = text.replace(/```[\s\S]*?```/g, "").replace(/`[^`\n]*`/g, "");
  for (const link of outsideCode.matchAll(/\]\(([^)\s]+)\)/g)) {
    const target = link[1];
    if (/^[a-z]+:/i.test(target)) continue;
    const [pathPart, anchor] = target.split("#");
    const resolved = pathPart ? path.resolve(path.dirname(file), pathPart) : file;
    if (!existsSync(resolved)) problem(relativeName(file), `link to ${target} does not resolve`);
    else if (!resolved.startsWith(skillRoot)) problem(relativeName(file), `link to ${target} leaves the skill folder, which is installed on its own`);
    else if (anchor && !(await anchors(resolved)).has(anchor)) problem(relativeName(file), `link to ${target}: no such heading`);
  }
}

// ------------------------------------------------------------------ blocks

function blocks(text) {
  const lines = text.split(/\r?\n/);
  const found = [];
  for (let index = 0; index < lines.length; index++) {
    const open = lines[index].match(/^(\s*)```([A-Za-z0-9_-]*)\s*$/);
    if (!open) continue;
    const body = [];
    let close = index + 1;
    while (close < lines.length && !/^\s*```\s*$/.test(lines[close])) body.push(lines[close++]);
    found.push({ language: open[2], line: index + 1, end: close + 1, source: body.map((l) => l.slice(open[1].length)).join("\n") });
    index = close;
  }
  // A text block is the output of the biolang block before it when only blank
  // lines separate them.
  for (let i = 0; i + 1 < found.length; i++) {
    const [code, next] = [found[i], found[i + 1]];
    if (code.language !== "biolang" || next.language !== "text") continue;
    const between = lines.slice(code.end, next.line - 1);
    if (between.every((l) => !l.trim())) {
      code.output = next.source;
      next.isOutput = true;
    }
  }
  return found;
}

/** The trailing `  # comment` of a line, if it is outside a string. */
function trailingComment(line) {
  for (let at = line.lastIndexOf("  # "); at >= 0; at = line.lastIndexOf("  # ", at - 1)) {
    const before = line.slice(0, at);
    if ((before.match(/(?<!\\)"/g) ?? []).length % 2 === 0) {
      if (!before.trim() || before.trim().startsWith("#")) return null;
      return line.slice(at + 4);
    }
    if (at === 0) break;
  }
  return null;
}

const printsSomething = (line) => /(^|[^A-Za-z0-9_.])(println|print)\(/.test(line.replace(/#.*$/, ""));

const scratch = await mkdtemp(path.join(os.tmpdir(), "biolang-skill-"));
await cp(path.join(repositoryRoot, "examples", "sample-data"), path.join(scratch, "examples", "sample-data"), { recursive: true });
const env = { ...process.env, BIOLANG_NO_UPDATE_CHECK: "1", DO_NOT_TRACK: "1", NO_COLOR: "1" };

let ran = 0;
let fragments = 0;
let counter = 0;
const clean = (s) => s.replace(/\r\n/g, "\n").split("\n").map((l) => l.trimEnd()).join("\n").replace(/\n+$/, "");

for (const file of files) {
  const name = relativeName(file);
  for (const block of blocks(await readFile(file, "utf8"))) {
    if (block.language !== "biolang") continue;
    const where = `${name}:${block.line}`;
    const script = path.join(scratch, `block-${++counter}.bl`);
    await writeFile(script, block.source + "\n");

    if (/^#\s*fragment\b/.test(block.source.trimStart())) {
      fragments++;
      const result = await execFileAsync(cli, ["check", script], { cwd: scratch, env, timeout: 60_000 })
        .then(() => ({ ok: true, text: "" }), (error) => ({ ok: false, text: `${error.stdout}${error.stderr}` }));
      const errors = result.text.split(/\r?\n/).filter((l) => /^[A-Za-z]*Error:/.test(l));
      if (!result.ok && (errors.length === 0 || errors.some((l) => !l.startsWith("NameError:")))) {
        problem(where, `fragment does not parse:\n${result.text.trim()}`);
      }
      continue;
    }

    ran++;
    let stdout;
    try {
      ({ stdout } = await execFileAsync(cli, ["run", script], { cwd: scratch, env, timeout: 120_000, maxBuffer: 16 * 1024 * 1024 }));
    } catch (error) {
      problem(where, `bl run failed:\n${String(error.stderr || error.message).trim()}`);
      continue;
    }
    // A block that defines tests must also pass under `bl test`.
    if (/^fn test_/m.test(block.source)) {
      try {
        await execFileAsync(cli, ["test", script], { cwd: scratch, env, timeout: 120_000 });
      } catch (error) {
        problem(where, `bl test failed:\n${String(error.stdout || error.message).trim()}`);
      }
    }
    const actual = clean(stdout);
    if (block.output !== undefined) {
      if (actual !== clean(block.output)) problem(where, `prints\n${actual}\n--- but the text block says\n${clean(block.output)}`);
      continue;
    }
    const expected = block.source.split("\n")
      .filter((line) => printsSomething(line))
      .map(trailingComment);
    if (expected.some((comment) => comment === null)) {
      if (actual) problem(where, "a line that prints has no `  # output` comment and no text block follows");
      continue;
    }
    if (actual !== clean(expected.join("\n"))) {
      problem(where, `prints\n${actual}\n--- but the comments say\n${expected.join("\n")}`);
    }
  }
}

await rm(scratch, { recursive: true, force: true });

console.log(`${ran} BioLang blocks ran, ${fragments} fragments parsed, in ${files.length} files of skills/biolang`);
if (problems.length > 0) {
  console.error(`\n${problems.length} problem(s):\n`);
  for (const entry of problems) console.error(`${entry}\n`);
  process.exit(1);
}
if (verbose) console.log("all checks passed");
