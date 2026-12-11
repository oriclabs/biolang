#!/usr/bin/env node
/**
 * Run the example packs' answers and report one line per problem.
 *
 * The Rosalind solutions are kept in a private repository, because Rosalind
 * asks that solutions not be published outside its site. They are still run in
 * public CI, so the results stay visible: the job that can read the private
 * repository copies each track into packs/<id>/examples/ and runs this. Its log
 * is public, so this prints a problem id and pass or fail, and for a failure the
 * error or assertion message alone. It never prints a source line, a source
 * excerpt from a diagnostic, or what a solution printed.
 *
 * A pack whose examples/ folder is absent is skipped with a note, so the same
 * steps run unchanged where the sources are not available (forks, and the
 * public jobs).
 *
 * Modes, any combination, run in this order:
 *   --check     `bl check` every example present
 *   --hermetic  `bl test` every asserted problem that needs no network: the
 *               gate. The same set as `verify-packs.mjs --hermetic-files`.
 *   --network   the network problems: `bl test` when asserted, `bl run` when
 *               not. CI points BIOLANG_NCBI_URL and BIOLANG_UNIPROT_URL at the
 *               recorded fixtures (scripts/api-fixtures.mjs) first.
 *   --live      the network problems with `bl run`, against the live services.
 *
 * Options:
 *   --jobs N        files run at once (default: CPU count, at most 4)
 *   --timeout MS    per file (default 1,200,000: the debug build is slow on
 *                   the few brute-force problems)
 *
 * BIOLANG_CLI points at a built binary other than target/debug/bl.
 *
 * Usage: node scripts/run-pack-answers.mjs --check --hermetic
 */

import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { exists, listPackIds, readPack, repositoryRoot } from "./lib/pack-manifest.mjs";

function option(name, fallback) {
  const index = process.argv.indexOf(name);
  return index >= 0 && process.argv[index + 1] ? Number(process.argv[index + 1]) : fallback;
}

const modes = ["--check", "--hermetic", "--network", "--live"].filter((mode) => process.argv.includes(mode));
if (modes.length === 0) {
  console.error("Name at least one of --check, --hermetic, --network, --live.");
  process.exit(2);
}
const jobs = Math.max(1, option("--jobs", Math.min(4, os.cpus().length)));
const timeout = option("--timeout", 1_200_000);

const cli = process.env.BIOLANG_CLI
  ? path.resolve(process.env.BIOLANG_CLI)
  : path.join(repositoryRoot, "target", "debug", process.platform === "win32" ? "bl.exe" : "bl");
if (!existsSync(cli)) {
  console.error(`No CLI at ${cli}. Run \`cargo build -p bl-cli\`, or set BIOLANG_CLI.`);
  process.exit(2);
}

const EVENT_PREFIX = '{"protocol":"biolang.events/v1"';

/** The first line of a diagnostic, never the excerpt under it. */
function errorLine(output) {
  const line = output.split(/\r?\n/).find((text) => /^\w*(Error|error)\b/.test(text.trim()));
  return line ? line.trim().slice(0, 200) : "";
}

function runCli(args) {
  return new Promise((resolve) => {
    execFile(
      cli,
      args,
      { cwd: repositoryRoot, timeout, maxBuffer: 64 * 1024 * 1024, encoding: "utf8" },
      (error, stdout, stderr) => {
        resolve({
          code: error ? (typeof error.code === "number" ? error.code : 1) : 0,
          timedOut: Boolean(error?.killed),
          stdout: stdout ?? "",
          stderr: stderr ?? "",
        });
      },
    );
  });
}

/** Run one problem one way; resolves to { ok, reason }. */
async function runProblem(kind, file) {
  if (kind === "check") {
    const result = await runCli(["check", file]);
    if (result.timedOut) return { ok: false, reason: "timed out" };
    return result.code === 0
      ? { ok: true }
      : { ok: false, reason: errorLine(`${result.stderr}\n${result.stdout}`) || `exit ${result.code}` };
  }
  if (kind === "run") {
    const result = await runCli(["run", file]);
    if (result.timedOut) return { ok: false, reason: "timed out" };
    return result.code === 0
      ? { ok: true }
      : { ok: false, reason: errorLine(`${result.stderr}\n${result.stdout}`) || `exit ${result.code}` };
  }
  // test: --events gives one JSON line per test, mixed in with whatever the
  // solution printed; only the event lines are read.
  const result = await runCli(["test", "--events", file]);
  if (result.timedOut) return { ok: false, reason: "timed out" };
  let passed = 0;
  const failed = [];
  for (const line of result.stdout.split(/\r?\n/)) {
    if (!line.startsWith(EVENT_PREFIX)) continue;
    let event;
    try {
      event = JSON.parse(line);
    } catch {
      continue;
    }
    if (event.event === "testPassed") passed += 1;
    if (event.event === "testFailed") {
      // A file that does not load reports as "(file)", its message the path
      // and then the diagnostic with its excerpt: keep the error line only.
      const message = String(event.message ?? "failed");
      failed.push(`${event.name}: ${(errorLine(message) || message.split(/\r?\n/)[0]).slice(0, 160)}`);
    }
  }
  if (result.code === 0 && failed.length === 0 && passed > 0) return { ok: true, passed };
  if (failed.length > 0) return { ok: false, reason: failed.join("; ") };
  if (result.code === 0) return { ok: false, reason: "no test ran" };
  return { ok: false, reason: errorLine(`${result.stderr}\n${result.stdout}`) || `exit ${result.code}` };
}

/** Run tasks with at most `jobs` at once, printing each line as it finishes. */
async function runAll(label, tasks) {
  const failures = [];
  let next = 0;
  async function worker() {
    while (next < tasks.length) {
      const task = tasks[next++];
      const outcome = await runProblem(task.kind, task.file);
      if (outcome.ok) {
        console.log(`  ${task.packId} ${task.id}: pass`);
      } else {
        console.log(`  ${task.packId} ${task.id}: FAIL${outcome.reason ? ` (${outcome.reason})` : ""}`);
        failures.push(task);
      }
    }
  }
  console.log(`\n${label}: ${tasks.length} problem(s)`);
  await Promise.all(Array.from({ length: Math.min(jobs, tasks.length) }, worker));
  console.log(`${label}: ${tasks.length - failures.length} passed, ${failures.length} failed`);
  return failures;
}

const problems = [];
for (const packId of await listPackIds()) {
  const pack = await readPack(packId).catch(() => null);
  if (!pack) continue;
  if (!(await exists(path.join(pack.directory, "examples")))) {
    console.log(`${packId}: sources not present (private), skipped`);
    continue;
  }
  for (const problem of pack.manifest.problem) {
    if (!problem.file) continue;
    problems.push({
      packId,
      id: problem.id,
      asserted: Boolean(problem.asserted),
      network: Boolean(problem.network),
      // Relative to the repository, so nothing absolute reaches a log.
      file: path.posix.join("packs", packId, problem.file),
    });
  }
}

if (problems.length === 0) {
  console.log("No pack sources present; nothing to run.");
  process.exit(0);
}

const failures = [];
if (modes.includes("--check")) {
  failures.push(...(await runAll("Parse (bl check)", problems.map((p) => ({ ...p, kind: "check" })))));
}
if (modes.includes("--hermetic")) {
  const hermetic = problems.filter((p) => p.asserted && !p.network);
  failures.push(...(await runAll("Assertions (bl test)", hermetic.map((p) => ({ ...p, kind: "test" })))));
}
if (modes.includes("--network")) {
  const network = problems.filter((p) => p.network);
  failures.push(
    ...(await runAll(
      "Network problems (bl test when asserted, bl run otherwise)",
      network.map((p) => ({ ...p, kind: p.asserted ? "test" : "run" })),
    )),
  );
}
if (modes.includes("--live")) {
  const network = problems.filter((p) => p.network);
  failures.push(...(await runAll("Network problems, live (bl run)", network.map((p) => ({ ...p, kind: "run" })))));
}

if (failures.length > 0) {
  console.error(`\n${failures.length} failure(s).`);
  process.exit(1);
}
console.log("\nAll passed.");
