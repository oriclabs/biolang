#!/usr/bin/env node
// Call every API-client builtin once against its live service and check that
// the answer has the fields that matter filled in.
//
// This is not part of the push CI and must not become part of it: a database
// being down is not a reason to block a merge. It runs on a schedule (see
// .github/workflows/api-health.yml) and by hand before a release:
//
//   node scripts/api-health/run.mjs --bl target/release/bl
//
// A case fails only if it fails twice, the second time after a pause, so a
// momentary upstream error is not reported. Exit status is 1 when any case
// failed. --summary <file> writes a Markdown report; --failures and
// --previous carry the failing cases from one run to the next.

import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const args = process.argv.slice(2);
const option = (name, fallback) => {
  const at = args.indexOf(name);
  return at >= 0 ? args[at + 1] : fallback;
};

const bl = path.resolve(option("--bl", "target/debug/bl"));
// The clients are the `apis` package (packages/apis), and it is this
// repository's copy that is checked, not one installed in a home folder.
const packages = path.resolve(option("--packages", path.join(here, "..", "..", "packages")));
const summaryPath = option("--summary", null);
// --failures <file>: this run's failing cases, one name a line, for the next
// run. --previous <file>: the last run's, so the report can say which failed
// on both (the workflow reports only those: one bad run is often an outage).
const failuresPath = option("--failures", null);
const previousPath = option("--previous", null);
const previous = new Set(
  previousPath && fs.existsSync(previousPath)
    ? fs.readFileSync(previousPath, "utf8").split(/\r?\n/).map((line) => line.trim()).filter(Boolean)
    : [],
);
const only = option("--only", null);
const retryPauseSeconds = Number(option("--retry-pause", "60"));
const gapMilliseconds = Number(option("--gap", "500"));
const timeoutSeconds = Number(option("--timeout", "120"));

const cases = JSON.parse(fs.readFileSync(path.join(here, "cases.json"), "utf8"))
  .filter((entry) => !only || only.split(",").includes(entry.name));

// A throwaway home: no response cache to mask a failure, and nothing written
// to the home of whoever runs this.
const work = fs.mkdtempSync(path.join(os.tmpdir(), "bl-api-health-"));
const home = path.join(work, "home");
fs.mkdirSync(home);

// With no check of its own a case must at least return something.
const DEFAULT_CHECK =
  'r != nil and to_string(r) != "" and to_string(r) != "[]" and to_string(r) != "{}"';

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

// A case with `expectError` passes only when the call fails and the error
// contains that text: a service's refusal must reach the user as an error,
// never as an empty result.
// No `import "apis"`: the cases call the clients as scripts written for 1.9
// do, so the package's import on first use is checked too. BIOLANG_PATH
// points at the repository's packages, so it is that copy that runs.
function script(entry) {
  const head = "";
  if (entry.expectError) {
    return `${head}let r = ${entry.call}\nprintln("api-health-unexpected-success")\n`;
  }
  const check = entry.check ?? DEFAULT_CHECK;
  const expects = (entry.expects ?? "the call returns data").replaceAll('"', "'");
  return `${head}let r = ${entry.call}\nassert ${check}, "expected: ${expects}"\nprintln("api-health-ok")\n`;
}

function attempt(entry) {
  const file = path.join(work, `${entry.name}.bl`);
  fs.writeFileSync(file, script(entry));
  const started = Date.now();
  const result = spawnSync(bl, ["--no-gpu", "run", file], {
    encoding: "utf8",
    timeout: timeoutSeconds * 1000,
    env: {
      ...process.env,
      HOME: home,
      USERPROFILE: home,
      NO_COLOR: "1",
      // Every answer must come from the service: no cache, and no falling
      // back to an expired answer when the service cannot be reached.
      BIOLANG_API_CACHE: "0",
      BIOLANG_API_STALE: "0",
      BIOLANG_PATH: packages,
    },
  });
  const seconds = (Date.now() - started) / 1000;
  const output = `${result.stdout ?? ""}${result.stderr ?? ""}`.replace(/\x1b\[[0-9;]*m/g, "");
  if (result.error?.code === "ETIMEDOUT") {
    return { ok: false, seconds, reason: `no answer within ${timeoutSeconds} s` };
  }
  if (result.error) {
    return { ok: false, seconds, reason: `could not start ${bl}: ${result.error.message}` };
  }
  if (entry.expectError) {
    if (result.status !== 0 && output.includes(entry.expectError)) {
      return { ok: true, seconds };
    }
    const said = output
      .split(/\r?\n/)
      .find((line) => /Error/.test(line))
      ?.trim()
      .slice(0, 300);
    return {
      ok: false,
      seconds,
      reason:
        result.status === 0
          ? `expected an error mentioning "${entry.expectError}", but the call succeeded`
          : `the error did not mention "${entry.expectError}": ${said ?? `exit status ${result.status}`}`,
    };
  }
  if (result.status === 0 && output.includes("api-health-ok")) {
    return { ok: true, seconds };
  }
  const reason = output
    .split(/\r?\n/)
    .find((line) => /Error|expected:/.test(line))
    ?.trim()
    .slice(0, 400);
  return { ok: false, seconds, reason: reason ?? `exit status ${result.status}` };
}

if (!fs.existsSync(bl) && !fs.existsSync(`${bl}.exe`)) {
  console.error(`No bl executable at ${bl}. Build it, or pass --bl <path>.`);
  process.exit(2);
}

const passed = [];
const skipped = [];
let pending = [];

for (const entry of cases) {
  if (entry.needsEnv && !process.env[entry.needsEnv]) {
    skipped.push({ entry, reason: `${entry.needsEnv} is not set` });
    console.log(`skip  ${entry.name} (${entry.needsEnv} is not set)`);
    continue;
  }
  const result = attempt(entry);
  if (result.ok) {
    passed.push({ entry, result });
    console.log(`ok    ${entry.name} (${result.seconds.toFixed(1)} s)`);
  } else {
    pending.push({ entry, first: result });
    console.log(`retry ${entry.name}: ${result.reason}`);
  }
  await sleep(gapMilliseconds);
}

const failed = [];
if (pending.length > 0) {
  console.log(`\n${pending.length} to try again in ${retryPauseSeconds} s`);
  await sleep(retryPauseSeconds * 1000);
  for (const { entry, first } of pending) {
    const result = attempt(entry);
    if (result.ok) {
      passed.push({ entry, result, recovered: first.reason });
      console.log(`ok    ${entry.name} on the second try`);
    } else {
      failed.push({ entry, result });
      console.log(`FAIL  ${entry.name}: ${result.reason}`);
    }
    await sleep(gapMilliseconds);
  }
}

const lines = [];
lines.push(
  failed.length === 0
    ? `All ${passed.length} API clients answered with the expected data.`
    : `${failed.length} of ${passed.length + failed.length} API clients failed.`,
);
if (failed.length > 0) {
  lines.push("", "| Client | Call | What went wrong |", "|---|---|---|");
  for (const { entry, result } of failed) {
    const cell = (text) => text.replaceAll("|", "\|");
    const again = previous.has(entry.name) ? " (also on the previous run)" : "";
    lines.push(`| \`${entry.name}\` | \`${cell(entry.call)}\` | ${cell(result.reason)}${again} |`);
  }
  lines.push(
    "",
    "Each failure was seen twice, a pause apart. An error naming a field or a query usually means the service changed its response; a failed expectation means the call succeeded but came back empty or wrong.",
  );
}
const recovered = passed.filter((item) => item.recovered);
if (recovered.length > 0) {
  lines.push("", `Passed on the second try: ${recovered.map((item) => `\`${item.entry.name}\``).join(", ")}.`);
}
if (skipped.length > 0) {
  lines.push("", `Skipped: ${skipped.map((item) => `\`${item.entry.name}\` (${item.reason})`).join(", ")}.`);
}
const summary = `${lines.join("\n")}\n`;
console.log(`\n${summary}`);
if (summaryPath) fs.writeFileSync(summaryPath, summary);
if (failuresPath) {
  fs.writeFileSync(failuresPath, failed.map(({ entry }) => `${entry.name}\n`).join(""));
}

fs.rmSync(work, { recursive: true, force: true });
process.exit(failed.length > 0 ? 1 : 0);
